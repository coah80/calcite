mod authenticator;
mod configuration;
mod handshake;
mod filter;
pub use filter::PacketRequest;
mod login;
mod play;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use calcite_protocol::crypto::Cipher;
use calcite_protocol::legacy::{self, LegacyPing};
use calcite_protocol::{Component, Compressor, Decompressor, MAX_UNCOMPRESSED, frame_into, frame_too_large, split_frame};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until, timeout};

use crate::log;
use crate::messages::{Command, ConnectionId, EXCEEDED_RATE, Event, Link, SharedPacket, internal_exception};
use crate::network::NetworkState;
use crate::outbox::Outbox;
use login::LoginState;


const RATE_PERIOD: std::time::Duration = std::time::Duration::from_secs(1);
const CLOSE_FLUSH: std::time::Duration = std::time::Duration::from_secs(2);
const KEPT_CAPACITY: usize = 16 * 1024;
const MAX_OUT_BUFFER: usize = 16 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Close,
}

fn closed_by_client() -> Component {
    Component::translatable("multiplayer.disconnect.generic", Vec::new())
}

enum Phase {
    Handshake,
    Status { requested: bool, query:Option<Box<calcite_plugins::PingQuery>> },
    Login(LoginState),
    Configuration,
    Play,
}

struct PendingEncryption {
    keys: calcite_protocol::session_keys::SessionKeys,
    ivs: calcite_protocol::session_keys::StreamIvs,
    profile: Option<crate::messages::Profile>,
}

struct Compression {
    threshold: usize,
    compressor: Compressor,
    decompressor: Decompressor,
}

struct Connection<'a> {
    id: ConnectionId,
    address: SocketAddr,
    state: &'a NetworkState,
    phase: Phase,
    out: Vec<u8>,
    out_offset: usize,
    filtering_bytes: usize,
    scratch: Vec<u8>,
    pending_packets: Vec<Vec<u8>>,
    compression: Option<Compression>,
    compression_threshold: Option<usize>,
    commands: Option<Outbox>,
    joined: bool,
    link: Arc<Link>,
    closed_by: Option<Component>,
    requested_name: Option<String>,
    exchange: Option<crate::session_keys::Exchange>,
    pending: Option<PendingEncryption>,
    status: Option<tokio::sync::oneshot::Receiver<Option<Vec<u8>>>>,
    cipher: Option<Cipher>,
}

struct OpenConnection<'a>(&'a AtomicUsize);

impl Drop for OpenConnection<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub async fn run<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    link: Arc<Link>,
    outbox: Outbox,
    address: SocketAddr,
    id: ConnectionId,
    state: Arc<NetworkState>,
) {
    let _open = OpenConnection(&state.open);
    let mut connection = Connection {
        id,
        address,
        state: &state,
        phase: Phase::Handshake,
        out: Vec::new(),
        out_offset: 0,
        filtering_bytes: 0,
        scratch: Vec::new(),
        pending_packets: Vec::new(),
        compression: None,
        compression_threshold: state.compression_threshold,
        commands: Some(outbox.clone()),
        joined: false,
        link,
        closed_by: None,
        requested_name: None,
        exchange: None,
        pending: None,
        status: None,
        cipher: None,
    };
    let reason = connection.serve(stream, &outbox).await;
    outbox.close();
    if connection.joined {
        connection.link.close(reason.clone());
        let _ = state.events.send(Event::Closed { id, reason });
    }
    if connection.link.channel.initialized(){
        let _=state.events.send(Event::ChannelClosed(connection.link.channel.clone()));
    }
}

impl Connection<'_> {
    pub(super) fn sync_backlog(&self) {
        if let Some(outbox) = &self.commands {
            let pending: usize = self.pending_packets.iter().map(Vec::len).sum();
            outbox.set_buffered((self.out.len() - self.out_offset) + pending + self.filtering_bytes);
        }
    }

    async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        stream: S,
        outbox: &Outbox,
    ) -> Component {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let mut taken = Vec::new();
        let mut buffer = Vec::with_capacity(1024);
        let mut first_read = true;
        let mut deadline = Instant::now() + crate::clock::real(self.state.read_timeout);
        let mut second = interval(crate::clock::real(RATE_PERIOD));
        second.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let unread = buffer.len();
            let flow = tokio::select! {
                read = reader.read_buf(&mut buffer), if !self.link.channel.reads_suspended() => {
                    match read {
                        Ok(0) => return closed_by_client(),
                        Err(_) => return internal_exception(crate::log::connection_reset()),
                        Ok(_) => {}
                    }
                    if let Some(cipher) = &mut self.cipher {
                        cipher.decrypt(&mut buffer[unread..]);
                    }
                    deadline = Instant::now() + crate::clock::real(self.state.read_timeout);
                    if first_read {
                        first_read = false;
                        if let Some(answer) = self.legacy_reply(&buffer) {
                            if let Some(reply) = answer {
                                let _ = writer.write_all(&reply).await;
                            }
                            return closed_by_client();
                        }
                    }
                    self.receive_frames(&mut buffer,deadline).await
                }
                () = outbox.ready(), if self.out.len() - self.out_offset < MAX_OUT_BUFFER => {
                    let suspended=self.link.channel.reads_suspended();
                    outbox.swap(&mut taken);
                    let mut flow = Flow::Continue;
                    for command in taken.drain(..) {
                        if flow == Flow::Continue {
                            flow = self.command(command).await;
                            if flow==Flow::Continue&&self.pending_packets.len()>=128{flow=self.flush_packets().await;}
                        }
                    }
                    self.sync_backlog();
                    if suspended && !self.link.channel.reads_suspended() && flow==Flow::Continue {
                        self.receive_frames(&mut buffer,deadline).await
                    } else { flow }
                }
                write = writer.write(&self.out[self.out_offset..]), if self.out_offset < self.out.len() => {
                    match write {
                        Ok(0) | Err(_) => return internal_exception(crate::log::connection_reset()),
                        Ok(n) => {
                            self.out_offset += n;
                            if self.out_offset == self.out.len() {
                                self.out.clear();
                                self.out_offset = 0;
                                self.out.shrink_to(KEPT_CAPACITY);
                                self.scratch.shrink_to(KEPT_CAPACITY);
                            } else if self.out_offset >= 65_536 && self.out_offset * 2 >= self.out.len() {
                                self.out.drain(..self.out_offset);
                                self.out_offset = 0;
                            }
                            self.sync_backlog();
                        }
                    }
                    Flow::Continue
                }
                () = sleep_until(deadline) => return Component::translatable("disconnect.timeout", Vec::new()),
                _ = second.tick(), if !self.joined => {
                    if self.link.over_rate_limit(self.state.rate_limit) {
                        self.disconnect(&Component::translatable(EXCEEDED_RATE, Vec::new()))
                    } else {
                        Flow::Continue
                    }
                }
            };
            if self.flush_status(deadline).await==Flow::Close||self.link.channel.closed(){return closed_by_client();}
            self.sync_backlog();
            if flow == Flow::Close {
                if self.out_offset < self.out.len() {
                    let _ = timeout(CLOSE_FLUSH, writer.write_all(&self.out[self.out_offset..])).await;
                }
                return self.closed_by.take().unwrap_or_else(closed_by_client);
            }
        }
    }

    fn legacy_reply(&self, buffer: &[u8]) -> Option<Option<Vec<u8>>> {
        if !self.state.live.replies_to_status() || !self.state.legacy_status {
            return None;
        }
        let ping = legacy::detect(buffer)?;
        let host = match &ping {
            LegacyPing::Since1_4(Some(host)) => Some(host.as_str()),
            _ => None,
        };
        if !self.state.accepts_connection(host).ok()? {
            return Some(None);
        }
        let replies = self.state.replies.current();
        Some(Some(match ping {
            LegacyPing::Before1_3 => replies.legacy_before_1_3.clone(),
            LegacyPing::Since1_4(_) => replies.legacy_since_1_4.clone(),
        }))
    }

    async fn receive_frames(&mut self, buffer: &mut Vec<u8>,deadline:Instant) -> Flow {
        let mut consumed = 0;
        let mut flow = Flow::Continue;
        while flow == Flow::Continue && !self.link.channel.reads_suspended() {
            match split_frame(&buffer[consumed..]) {
                Err(error) => flow = self.fail(error.java_message()),
                Ok(None) => break,
                Ok(Some((header, length))) => {
                    let start = consumed + header;
                    consumed = start + length;
                    flow = self.receive(&buffer[start..consumed]).await;
                    if flow==Flow::Continue&&(self.status.is_some()||!self.pending_packets.is_empty()){
                        flow=self.flush_status(deadline).await;
                    }
                }
            }
        }
        buffer.drain(..consumed);
        buffer.shrink_to(KEPT_CAPACITY);
        flow
    }

    async fn receive(&mut self, body: &[u8]) -> Flow {
        let mut decompressed = Vec::new();
        let packet = match &mut self.compression {
            None => body,
            Some(compression) => {
                let decoded =
                    compression
                        .decompressor
                        .decode(body, compression.threshold, &mut decompressed);
                if let Err(error) = decoded {
                    return self.fail(&error.java_message());
                }
                &decompressed
            }
        };
        if packet.is_empty() {
            return Flow::Continue;
        }
        if self.reads_filtered(){
            let Some(packets)=self.filter(vec![packet.to_vec()],true).await else{return Flow::Close;};
            if matches!(self.phase,Phase::Login(LoginState::Hello))
                && let Some(action)=self.link.channel.take_login(){
                return self.plugin_login(action);
            }
            for packet in packets{
                if self.receive_filtered(&packet)==Flow::Close{return Flow::Close;}
            }
            return Flow::Continue;
        }
        self.receive_filtered(packet)
    }

    fn receive_filtered(&mut self,packet:&[u8])->Flow{
        let flow = match self.phase {
            Phase::Handshake => self.receive_handshake(packet),
            Phase::Status { .. } => self.receive_status(packet),
            Phase::Login(state) => self.receive_login(packet, state),
            Phase::Configuration => self.receive_configuration(packet),
            Phase::Play => self.receive_play(packet),
        };
        if flow == Flow::Continue {
            self.link.count_received();
        }
        flow
    }

    async fn command(&mut self, command: Command) -> Flow {
        match command {
            Command::Filtered{inbound,packet}=>{
                if !self.pending_packets.is_empty()&&self.flush_packets().await==Flow::Close{return Flow::Close;}
                if inbound{return self.receive_filtered(&packet);}
                if let Err(error)=self.send_filtered(&packet){return self.fail(&error);}
            }
            Command::Send(packet) => {
                if let Err(error) = self.try_send(&packet) {
                    return self.fail(&error);
                }
            }
            Command::SendOr(packet, fallback) => {
                if let Err(error) = self.try_send(&packet) {
                    log::warn_from(&log::network_thread(self.id), &crate::messages::undelivered(fallback.name, &error));
                    if let Err(error) = self.try_send(&fallback.packet) {
                        return self.fail(&error);
                    }
                }
            }
            Command::Skip(name, fallback) => {
                let exception = format!("io.netty.handler.codec.EncoderException: Failed to encode packet '{name}'");
                let thread = log::network_thread(self.id);
                log::error_from(&thread, &format!("Error sending packet {name}
{exception}"));
                if let Some(packet) = fallback {
                    log::warn_from(&thread, &crate::messages::undelivered(name, &format!("net.minecraft.network.SkipPacketEncoderException: {exception}")));
                    if let Err(error) = self.try_send(&packet) {
                        return self.fail(&error);
                    }
                }
            }
            Command::SendChunk(pending) => {
                let packet = match pending.resolve().await {
                    Ok(packet) => packet,
                    Err(error) => return self.fail(&error),
                };
                if let Err(error) = self.send_shared(&packet) {
                    return self.fail(&error);
                }
            }
            Command::SendShared(packet) => {
                if let Err(error) = self.send_shared(&packet) {
                    return self.fail(&error);
                }
            }
            Command::ApplyEncryption(profile) => return self.apply_encryption(profile),
            Command::FinishLogin(packet, threshold) => {
                self.compression_threshold = threshold;
                self.send(&packet);
                self.phase = Phase::Login(LoginState::Switching);
            }
            Command::Disconnect(reason) => return self.disconnect(&reason),
            Command::Reserved(packets) => {
                for packet in packets.await.unwrap_or_default() {
                    if let Err(error) = self.try_send(&packet) {
                        return self.fail(&error);
                    }
                }
            }
        }
        Flow::Continue
    }

    fn enable_compression(&mut self) {
        if let Some(threshold) = self.compression_threshold {
            self.compression = Some(Compression {
                threshold,
                compressor: Compressor::default(),
                decompressor: Decompressor::default(),
            });
        }
    }

    fn send(&mut self, packet: &[u8]) {
        self.try_send(packet).expect("the server's own packets fit a frame");
    }

    fn try_send(&mut self, packet: &[u8]) -> Result<(), String> {
        if self.link.channel.intercepts(false){
            if packet.len()>MAX_UNCOMPRESSED{return Err(frame_too_large(packet.len()));}
            self.pending_packets.push(packet.to_vec());
            return Ok(());
        }
        self.send_filtered(packet)
    }

    fn send_filtered(&mut self,packet:&[u8])->Result<(),String>{
        let Some(compression) = &mut self.compression else {
            return self.push(packet);
        };
        let mut body = std::mem::take(&mut self.scratch);
        body.clear();
        let pushed = match compression.compressor.encode(packet, compression.threshold, &mut body) {
            Ok(()) => self.push(&body),
            Err(error) => Err(error.java_message()),
        };
        self.scratch = body;
        pushed
    }

    fn send_shared(&mut self, packet: &SharedPacket) -> Result<(), String> {
        if self.link.channel.intercepts(false){return self.try_send(packet.bytes());}
        let Some(compression) = &mut self.compression else {
            return self.push(packet.bytes());
        };
        let threshold = compression.threshold;
        let length = packet.bytes().len();
        if length < threshold || length > MAX_UNCOMPRESSED {
            return self.try_send(packet.bytes());
        }
        let scratch = &mut self.scratch;
        let encoded = packet.encoded(threshold, |bytes| {
            scratch.clear();
            compression
                .compressor
                .encode(bytes, threshold, scratch)
                .expect("the length was checked against the limit");
            scratch.as_slice().into()
        });
        match encoded {
            Some(body) => self.push(body),
            None => self.try_send(packet.bytes()),
        }
    }

    fn push(&mut self, body: &[u8]) -> Result<(), String> {
        let start = self.out.len();
        frame_into(&mut self.out, body).map_err(|_| frame_too_large(body.len()))?;
        if let Some(cipher) = &mut self.cipher {
            cipher.encrypt(&mut self.out[start..]);
        }
        Ok(())
    }

    fn notify(&self, event: Event) -> Flow {
        match self.state.events.send(event) {
            Ok(()) => Flow::Continue,
            Err(_) => Flow::Close,
        }
    }

    fn disconnect(&mut self, reason: &Component) -> Flow {
        self.closed_by = Some(reason.clone());
        match self.phase {
            Phase::Login(
                LoginState::Hello
                | LoginState::Key
                | LoginState::Authenticating
                | LoginState::ApplyingEncryption
                | LoginState::Verifying,
            ) => self.send(
                &calcite_protocol::login::login_disconnect(reason)
                    .expect("disconnect reasons fit a packet"),
            ),
            Phase::Configuration => self.send(&calcite_protocol::configuration::disconnect(reason)),
            Phase::Play => self.send(&calcite_protocol::play::disconnect(reason)),
            Phase::Handshake | Phase::Status { .. } | Phase::Login(LoginState::Switching) => {}
        }
        Flow::Close
    }

    fn fail(&mut self, message: &str) -> Flow {
        self.disconnect(&internal_exception(message))
    }
}
