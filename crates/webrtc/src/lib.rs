pub mod sdp;
pub mod stun;
pub use dimpl::DtlsCertificate as Identity;
use std::io::Result;

pub fn identity() -> Result<Identity> {
    let (cert, key) = calcite_http::certificate::generate("webrtc")?;
    Ok(Identity {
        certificate: cert.der().to_vec(),
        private_key: key.secret_pkcs8_der().to_vec(),
    })
}

mod channel;
use channel::Channels;
pub use channel::{Channel, Event, Reliability};
use dimpl::{Config, Dtls, Output};
use sctp_proto::TransportConfig;
use sdp::Description;
use std::{
    collections::{HashMap, VecDeque},
    io::Error,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

pub struct Peer {
    pub local: Description,
    pub remote: Option<Description>,
    pub selected: Option<SocketAddr>,
    pub settings: [i32; 13],
    pub loopback_only: bool,
    identity: Identity,
    tie: u64,
    controlling: bool,
    nominated: Option<SocketAddr>,
    checks: HashMap<stun::Transaction, (SocketAddr, bool, Instant)>,
    next: Instant,
    consent: Instant,
    secure: Option<Secure>,
    output: VecDeque<(SocketAddr, Vec<u8>)>,
    events: VecDeque<Event>,
    closed: bool,
}

struct Secure {
    dtls: Dtls,
    verified: bool,
    deadline: Instant,
    channels: Option<Channels>,
}

impl Peer {
    pub fn new(address: SocketAddr, identity: Identity, max: u32) -> Result<Self> {
        let now = Instant::now();
        Ok(Self {
            local: Description::local(address, &identity, max)?,
            identity,
            remote: None,
            selected: None,
            settings: [0; 13],
            loopback_only: false,
            tie: getrandom::u64().map_err(Error::other)?,
            controlling: true,
            nominated: None,
            checks: HashMap::new(),
            next: now,
            consent: now,
            secure: None,
            output: VecDeque::new(),
            events: VecDeque::new(),
            closed: false,
        })
    }
    pub fn description(&self) -> String {
        self.local.render(self.tie >> 1)
    }
    pub fn active(&self) -> bool {
        self.local.setup == "active" || self.remote.as_ref().is_some_and(|r| r.setup == "passive")
    }
    pub fn remote_description(&mut self, sdp: &str, offer: bool) -> Result<()> {
        let remote = Description::parse(sdp)?;
        if !offer && remote.setup == "actpass" {
            return Err(Error::other("answer missing DTLS role"));
        }
        if self.remote.is_some() {
            return Err(Error::other("remote description already set"));
        }
        self.controlling = !offer;
        if offer {
            self.local.mid = remote.mid.clone();
            self.local.setup = if remote.setup == "active" {
                "passive"
            } else {
                "active"
            }
            .into();
        }
        self.remote = Some(remote);
        self.consent = Instant::now();
        Ok(())
    }
    fn select(&mut self, addr: SocketAddr, now: Instant) -> Result<()> {
        if self.selected.is_some() {
            return Ok(());
        }
        let config = Config::builder()
            .mtu(1400)
            .require_client_certificate(true)
            .build()
            .map_err(Error::other)?;
        let mut dtls = Dtls::new_12(config.into(), self.identity.clone(), now);
        dtls.set_active(self.active());
        self.secure = Some(Secure {
            dtls,
            verified: false,
            deadline: now,
            channels: None,
        });
        self.selected = Some(addr);
        self.consent = now;
        self.next = now + Duration::from_secs(5);
        self.events.push_back(Event::Ice(addr));
        Ok(())
    }
    pub fn input(&mut self, addr: SocketAddr, data: &[u8], now: Instant) -> Result<bool> {
        if self.closed || self.loopback_only && !addr.ip().is_loopback() {
            return Ok(false);
        }
        let Some(remote) = &mut self.remote else {
            return Ok(false);
        };
        if let Some(binding) = stun::Binding::parse(data) {
            if binding.request {
                if binding.username
                    != Some(format!("{}:{}", self.local.ufrag, remote.ufrag).as_str())
                    || !binding.authentic(&self.local.password)
                {
                    return Ok(false);
                }
                if binding.role.is_none()
                    && binding.priority.is_none()
                    && !binding.nominate
                    && self.selected == Some(addr)
                {
                    self.output
                        .push_back((addr, stun::response(binding.id, addr, &self.local.password)));
                    return Ok(true);
                }
                let Some((role, tie)) = binding.role else {
                    return Ok(false);
                };
                if binding.priority.is_none() {
                    return Ok(false);
                }
                if role == self.controlling {
                    if (self.tie >= tie) == self.controlling {
                        self.output
                            .push_back((addr, stun::conflict(binding.id, &self.local.password)));
                        return Ok(true);
                    }
                    self.controlling = !role;
                    self.nominated = None;
                    self.checks.clear();
                }
                self.output
                    .push_back((addr, stun::response(binding.id, addr, &self.local.password)));
                if !remote.candidates.contains(&addr) && remote.candidates.len() < 32 {
                    remote.candidates.push(addr);
                }
                if !self.controlling && binding.nominate {
                    self.select(addr, now)?;
                }
            } else {
                let Some(&(target, nominate, _)) = self.checks.get(&binding.id) else {
                    return Ok(false);
                };
                if target != addr || !binding.authentic(&remote.password) {
                    return Ok(false);
                }
                if binding.conflict && self.selected.is_none() {
                    self.controlling = !self.controlling;
                    self.nominated = None;
                    self.checks.clear();
                    self.next = now;
                    return Ok(true);
                }
                if binding.mapped.is_none() {
                    return Ok(false);
                }
                self.checks.remove(&binding.id);
                if self.selected == Some(addr) {
                    self.consent = now;
                } else if self.controlling && self.selected.is_none() {
                    if nominate {
                        self.select(addr, now)?;
                    } else if self.nominated.is_none() {
                        self.nominated = Some(addr);
                        self.next = now;
                    }
                }
            }
            return Ok(true);
        }
        if self.selected == Some(addr)
            && matches!(data.first(), Some(20..=63))
            && let Some(secure) = &mut self.secure
        {
            secure.dtls.handle_packet(data).map_err(Error::other)?;
            self.advance(now)?;
            return Ok(true);
        }
        Ok(false)
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        let Some(remote) = &self.remote else {
            return Ok(());
        };
        if now.saturating_duration_since(self.consent) > Duration::from_secs(30) {
            return Err(Error::other("ICE consent expired"));
        }
        if now >= self.next {
            self.checks.retain(|_, (_, _, sent)| {
                now.saturating_duration_since(*sent) < Duration::from_secs(4)
            });
            let target = self.selected.or(self.nominated);
            let addresses = target
                .as_ref()
                .map(std::slice::from_ref)
                .unwrap_or(&remote.candidates);
            for &addr in addresses {
                if self.loopback_only && !addr.ip().is_loopback()
                    || self.local.candidates[0].is_ipv4() != addr.is_ipv4()
                {
                    continue;
                }
                let id = stun::transaction()?;
                let nominate = self.selected.is_none() && self.nominated.is_some();
                let user = format!("{}:{}", remote.ufrag, self.local.ufrag);
                let packet = if self.selected.is_some() {
                    stun::consent(id, &user, &remote.password)
                } else {
                    stun::check(
                        id,
                        &user,
                        &remote.password,
                        self.controlling,
                        self.tie,
                        nominate,
                    )
                };
                self.output.push_back((addr, packet));
                self.checks.insert(id, (addr, nominate, now));
            }
            self.next = now
                + if self.selected.is_some() {
                    Duration::from_secs(5)
                } else {
                    Duration::from_millis(300)
                };
        }
        self.advance(now)
    }
    fn advance(&mut self, now: Instant) -> Result<()> {
        let active = self.active();
        let (Some(secure), Some(remote), Some(addr)) =
            (&mut self.secure, &self.remote, self.selected)
        else {
            return Ok(());
        };
        if secure.deadline <= now {
            secure.dtls.handle_timeout(now).map_err(Error::other)?;
        }
        let mut buffer = [0u8; 16384 + 512];
        loop {
            match secure.dtls.poll_output(&mut buffer) {
                Output::Packet(bytes) => self.output.push_back((addr, bytes.to_vec())),
                Output::PeerCert(cert) => {
                    if sdp::fingerprint(cert) != remote.fingerprint {
                        return Err(Error::other("DTLS fingerprint mismatch"));
                    }
                    secure.verified = true;
                }
                Output::Connected => {
                    if !secure.verified {
                        return Err(Error::other("DTLS peer did not present a certificate"));
                    }
                    let max = if remote.max == 0 {
                        16 << 20
                    } else {
                        remote.max.min(16 << 20)
                    };
                    let mut transport = TransportConfig::default()
                        .with_local_port(self.local.port)
                        .with_remote_port(remote.port)
                        .with_max_receive_message_size(self.local.max)
                        .with_max_send_message_size(max)
                        .with_max_receive_buffer_size(
                            (self.settings[0].max(0) as u32)
                                .max(self.local.max)
                                .max(1 << 20),
                        );
                    let s = self.settings;
                    if s[7] > 0 {
                        transport = transport.with_rto_min_ms(s[7] as u64);
                    }
                    if s[8] > 0 {
                        transport = transport.with_rto_max_ms(s[8] as u64);
                    }
                    if s[9] > 0 {
                        transport = transport.with_rto_initial_ms(s[9] as u64);
                    }
                    if s[10] > 0 {
                        transport = transport.with_max_data_retransmits(Some(s[10] as usize));
                    }
                    secure.channels = Some(Channels::new(active, addr, now, transport)?);
                }
                Output::ApplicationData(bytes) => {
                    if let Some(channels) = &mut secure.channels {
                        channels.input(now, addr, bytes);
                    }
                }
                Output::Timeout(deadline) => {
                    secure.deadline = deadline;
                    let Some(channels) = &mut secure.channels else {
                        break;
                    };
                    channels.poll(now)?;
                    self.events.append(&mut channels.events);
                    let Some(packet) = channels.packets.pop_front() else {
                        break;
                    };
                    secure
                        .dtls
                        .send_application_data(&packet)
                        .map_err(Error::other)?;
                }
                Output::CloseNotify => {
                    self.closed = true;
                    self.events.push_back(Event::Disconnected);
                }
                Output::BufferTooSmall { .. } => return Err(Error::other("oversize DTLS record")),
                _ => {}
            }
        }
        Ok(())
    }
    pub fn flush(&mut self, socket: &UdpSocket) -> Result<()> {
        self.flush_with(|addr, bytes| socket.send_to(bytes, addr))
    }
    pub fn flush_with(
        &mut self,
        mut send: impl FnMut(SocketAddr, &[u8]) -> Result<usize>,
    ) -> Result<()> {
        while let Some((addr, bytes)) = self.output.front() {
            match send(*addr, bytes) {
                Ok(_) => {
                    self.output.pop_front();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    pub fn event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }
    fn channels(&mut self) -> Result<&mut Channels> {
        self.secure
            .as_mut()
            .and_then(|s| s.channels.as_mut())
            .ok_or_else(|| Error::other("SCTP not connected"))
    }
    pub fn open(&mut self, id: u16, channel: Channel) -> Result<()> {
        self.channels()?.open(id, channel)
    }
    pub fn send(&mut self, id: u16, text: bool, bytes: &[u8]) -> Result<()> {
        self.channels()?.send(id, text, bytes)
    }
    pub fn buffered(&mut self, id: u16) -> Result<usize> {
        self.channels()?
            .stream(id)?
            .buffered_amount()
            .map_err(Error::other)
    }
    pub fn threshold(&mut self, id: u16, bytes: usize) -> Result<()> {
        self.channels()?
            .stream(id)?
            .set_buffered_amount_low_threshold(bytes)
            .map_err(Error::other)
    }
    pub fn close_stream(&mut self, id: u16) -> Result<()> {
        self.channels()?.stream(id)?.close().map_err(Error::other)
    }
    pub fn rtt(&mut self) -> Option<Duration> {
        self.channels().ok()?.rtt()
    }
    pub fn stats(&mut self) -> Option<sctp_proto::AssociationStats> {
        self.channels().ok()?.stats()
    }
    pub fn close(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        if let Ok(channels) = self.channels() {
            channels.shutdown();
        }
        self.advance(Instant::now())?;
        if let Some(secure) = &mut self.secure {
            secure.dtls.close().map_err(Error::other)?;
            self.advance(Instant::now())?;
        }
        self.closed = true;
        Ok(())
    }
}
