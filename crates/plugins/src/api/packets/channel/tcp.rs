use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};

use super::{Data, Execution, Fault, PROMISE, Result, Value, closed, datagram};
use crate::{Plugins, Server};

pub(super) const NIO: &str = "io/netty/channel/socket/nio/NioSocketChannel";
pub(super) const INPUT_SHUTDOWN: &str = "io/netty/channel/socket/ChannelInputShutdownEvent";
pub(super) const SOCKET: &str = "io/netty/channel/socket/SocketChannel";
pub(super) const CONFIG: &str = "io/netty/channel/socket/SocketChannelConfig";
pub(super) const OPTIONS: &[&str] = &[
    "IP_TOS",
    "TCP_NODELAY",
    "SO_KEEPALIVE",
    "SO_RCVBUF",
    "SO_SNDBUF",
    "SO_REUSEADDR",
    "CONNECT_TIMEOUT_MILLIS",
    "ALLOW_HALF_CLOSURE",
];

struct WriteRequest {
    bytes: Vec<u8>,
    offset: usize,
    promise: Value,
}

enum Stream {
    Tcp(TcpStream),
    Local(DuplexStream),
}

impl Stream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(socket) => socket.read(bytes),
            Self::Local(stream) => {
                let mut buf = ReadBuf::new(bytes);
                match Pin::new(stream).poll_read(&mut Context::from_waker(Waker::noop()), &mut buf)
                {
                    Poll::Ready(result) => result.map(|()| buf.filled().len()),
                    Poll::Pending => Err(ErrorKind::WouldBlock.into()),
                }
            }
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(socket) => socket.write(bytes),
            Self::Local(stream) => {
                match Pin::new(stream).poll_write(&mut Context::from_waker(Waker::noop()), bytes) {
                    Poll::Ready(result) => result,
                    Poll::Pending => Err(ErrorKind::WouldBlock.into()),
                }
            }
        }
    }

    fn shutdown(&mut self, how: Shutdown) -> io::Result<()> {
        match self {
            Self::Tcp(socket) => socket.shutdown(how),
            Self::Local(_) if how == Shutdown::Read => Ok(()),
            Self::Local(stream) => {
                match Pin::new(stream).poll_shutdown(&mut Context::from_waker(Waker::noop())) {
                    Poll::Ready(result) => result,
                    Poll::Pending => Err(ErrorKind::WouldBlock.into()),
                }
            }
        }
    }
}

pub(super) struct Connection {
    stream: Stream,
    connecting: Option<(Value, Option<Instant>)>,
    queue: VecDeque<WriteRequest>,
    flushed: usize,
    pending: usize,
    input_closed: bool,
    output_closed: bool,
}

fn configure(socket: &Socket, name: &str, value: Value) -> io::Result<()> {
    match name {
        "IP_TOS" => socket.set_tos_v4(value.int().unwrap_or_default() as u32),
        "TCP_NODELAY" => socket.set_tcp_nodelay(value.truth()),
        "SO_KEEPALIVE" => socket.set_keepalive(value.truth()),
        "ALLOW_HALF_CLOSURE" | "CONNECT_TIMEOUT_MILLIS" => Ok(()),
        _ => datagram::apply_option(socket, name, value),
    }
}

fn in_progress(error: &io::Error) -> bool {
    if error.kind() == ErrorKind::WouldBlock {
        return true;
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if error.raw_os_error() == Some(115) {
        return true;
    }
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    if error.raw_os_error() == Some(36) {
        return true;
    }
    false
}

impl Connection {
    fn open(
        remote: SocketAddr,
        local: Option<SocketAddr>,
        options: &[(&str, Value)],
        promise: Value,
    ) -> io::Result<Self> {
        let socket = Socket::new(
            Domain::for_address(remote),
            Type::STREAM,
            Some(Protocol::TCP),
        )?;
        socket.set_nonblocking(true)?;
        socket.set_tcp_nodelay(true)?;
        let mut millis = 30000;
        for &(name, value) in options {
            if name == "CONNECT_TIMEOUT_MILLIS" {
                millis = value.int().unwrap_or(millis);
            }
            configure(&socket, name, value)?;
        }
        if let Some(addr) = local {
            socket.bind(&addr.into())?;
        }
        if let Err(e) = socket.connect(&remote.into())
            && !in_progress(&e)
        {
            return Err(e);
        }
        let deadline = (millis > 0).then(|| Instant::now() + Duration::from_millis(millis as u64));
        Ok(Self::new(
            Stream::Tcp(socket.into()),
            Some((promise, deadline)),
        ))
    }

    pub(super) fn local(stream: DuplexStream) -> Self {
        Self::new(Stream::Local(stream), None)
    }

    fn new(stream: Stream, connecting: Option<(Value, Option<Instant>)>) -> Self {
        Self {
            stream,
            connecting,
            queue: VecDeque::new(),
            flushed: 0,
            pending: 0,
            input_closed: false,
            output_closed: false,
        }
    }

    fn connected(&self) -> io::Result<bool> {
        let Stream::Tcp(socket) = &self.stream else {
            return Ok(true);
        };
        if let Some(err) = socket.take_error()? {
            return Err(err);
        }
        match socket.peer_addr() {
            Ok(_) => Ok(true),
            Err(err) if err.kind() == ErrorKind::NotConnected => {
                if self
                    .connecting
                    .is_some_and(|(_, deadline)| deadline.is_some_and(|d| Instant::now() >= d))
                {
                    Err(ErrorKind::TimedOut.into())
                } else {
                    Ok(false)
                }
            }
            Err(err) => Err(err),
        }
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = Value> + '_ {
        self.connecting
            .map(|(promise, _)| promise)
            .into_iter()
            .chain(self.queue.iter().map(|w| w.promise))
    }

    pub(super) fn state(&self, name: &str) -> bool {
        match name {
            "isOpen" => true,
            "isWritable" => !self.output_closed && self.pending < 65536,
            "isInputShutdown" => self.input_closed,
            "isOutputShutdown" => self.output_closed,
            "isShutdown" => self.input_closed && self.output_closed,
            _ => self.connecting.is_none(),
        }
    }

    fn drain(&mut self) -> io::Result<Option<Value>> {
        while self.flushed > 0 {
            let Some(write) = self.queue.front_mut() else {
                break;
            };
            if write.offset == write.bytes.len() {
                self.flushed -= 1;
                return Ok(self.queue.pop_front().map(|w| w.promise));
            }
            match self.stream.write(&write.bytes[write.offset..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    write.offset += n;
                    self.pending -= n;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}

impl Plugins {
    pub(super) fn poll_streams(&mut self, server: &mut dyn Server) {
        let ids = self
            .bindings
            .channels
            .active
            .iter()
            .filter_map(|(&id, channel)| {
                let t = channel.transport.as_ref()?;
                t.stream.as_ref().map(|_| (id, t.owner))
            })
            .collect::<Vec<_>>();
        for (id, owner) in ids {
            if !self.bindings.channels.active.contains_key(&id) {
                continue;
            }
            let result = self.attempt_once(Some(server), owner, "stream channel", |exec| {
                exec.poll_stream(id)
            });
            if result.is_none() && self.bindings.channels.active.contains_key(&id) {
                self.attempt_once(Some(server), owner, "stream close", |exec| {
                    exec.close_transport(id)
                });
            }
        }
    }
}

impl Execution<'_> {
    pub(super) fn stream_connection(&mut self, id: u128) -> Option<&mut Connection> {
        self.vm
            .bindings
            .channels
            .active
            .get_mut(&id)?
            .transport
            .as_mut()?
            .stream
            .as_mut()
    }

    pub(super) fn tcp_setting(&mut self, config: Value, name: &str) -> Result<Value> {
        let id = self.id(self.field(config, "channel"))?;
        if let Some(Connection {
            stream: Stream::Tcp(socket),
            ..
        }) = self.stream_connection(id)
        {
            let socket = SockRef::from(&*socket);
            match name {
                "IP_TOS" => return Ok(Value::Int(socket.tos_v4()? as i32)),
                "SO_KEEPALIVE" => return Ok(socket.keepalive()?.into()),
                "TCP_NODELAY" => return Ok(socket.tcp_nodelay()?.into()),
                "SO_SNDBUF" => return Ok(Value::Int(socket.send_buffer_size()? as i32)),
                "SO_RCVBUF" => return Ok(Value::Int(socket.recv_buffer_size()? as i32)),
                "SO_REUSEADDR" => return Ok(socket.reuse_address()?.into()),
                _ => {}
            }
        }
        let default = match name {
            "TCP_NODELAY" => 1,
            "CONNECT_TIMEOUT_MILLIS" => 30000,
            _ => 0,
        };
        Ok(Value::Int(
            self.field(config, name).int().unwrap_or(default),
        ))
    }

    pub(super) fn tcp_option(&mut self, config: Value, name: &str, value: Value) -> Result<()> {
        if name == "CONNECT_TIMEOUT_MILLIS" && value.int()? < 0 {
            return Err(Fault::new(
                "java/lang/IllegalArgumentException",
                "negative connection timeout",
            ));
        }
        let id = self.id(self.field(config, "channel"))?;
        if let Some(Connection {
            stream: Stream::Tcp(socket),
            ..
        }) = self.stream_connection(id)
        {
            configure(&SockRef::from(&*socket), name, value)?;
        }
        self.put(config, name, value)
    }

    pub(super) fn connect_tcp(
        &mut self,
        bootstrap: Value,
        remote: Value,
        local: Value,
    ) -> Result<Value> {
        let registered = self.register_server(bootstrap)?;
        let socket = self.field(registered, "channel");
        let id = self.id(socket)?;
        let promise = self.allocate(PROMISE, Data::Id(id))?;
        self.put(promise, "channel", socket)?;
        let result = (|| {
            if !self.is_instance(socket, NIO)? {
                return Err(Fault::new(
                    "java/nio/channels/UnsupportedAddressTypeException",
                    "expected TCP socket channel",
                ));
            }
            let address = self.inet_address(remote)?;
            self.check_tcp_destination(address)?;
            let local = if local == Value::Null {
                None
            } else {
                Some(self.inet_address(local)?)
            };
            let config = self.field(socket, "config");
            let options = OPTIONS
                .iter()
                .filter_map(|&name| {
                    let value = self.field(config, name);
                    (value != Value::Null).then_some((name, value))
                })
                .collect::<Vec<_>>();
            Connection::open(address, local, &options, promise)
                .map_err(|e| Fault::new("java/net/ConnectException", e.to_string()))
        })();
        match result {
            Ok(connection) => {
                self.vm
                    .bindings
                    .channels
                    .active
                    .get_mut(&id)
                    .and_then(|c| c.transport.as_mut())
                    .ok_or_else(closed)?
                    .stream = Some(connection);
                self.finish_connect(id)?;
            }
            Err(fault) => {
                let cause = self.exception_object(fault)?;
                self.complete_future(promise, cause)?;
                self.close_transport(id)?;
            }
        }
        Ok(promise)
    }

    fn finish_connect(&mut self, id: u128) -> Result<bool> {
        let Some(tcp) = self.stream_connection(id) else {
            return Ok(false);
        };
        let Some((promise, _)) = tcp.connecting else {
            return Ok(true);
        };
        match tcp.connected() {
            Ok(false) => Ok(false),
            Err(err) => {
                let class = if err.kind() == ErrorKind::TimedOut {
                    "io/netty/channel/ConnectTimeoutException"
                } else {
                    "java/net/ConnectException"
                };
                let cause = self.exception_object(Fault::new(class, err.to_string()))?;
                self.complete_future(promise, cause)?;
                self.close_transport(id)?;
                Ok(false)
            }
            Ok(true) => {
                tcp.connecting = None;
                let Stream::Tcp(socket) = &tcp.stream else {
                    return Err(closed());
                };
                let local = socket.local_addr()?;
                let remote = socket.peer_addr()?;
                let socket = self.vm.bindings.channels.channel(id)?.socket;
                let local = self.socket_address(local)?;
                let remote = self.socket_address(remote)?;
                self.put(socket, "localAddress", local)?;
                self.put(socket, "remoteAddress", remote)?;
                self.complete_future(promise, Value::Null)?;
                if self.stream_connection(id).is_some() {
                    self.transport_event(id, "channelActive")?;
                }
                Ok(self.stream_connection(id).is_some())
            }
        }
    }

    pub(super) fn queue_stream_write(
        &mut self,
        id: u128,
        packet: Value,
        promise: Value,
    ) -> Result<()> {
        let bytes = self.packet_contents(packet)?.to_vec();
        self.release_packet(packet)?;
        let tcp = self.stream_connection(id).ok_or_else(closed)?;
        if tcp.output_closed {
            return Err(closed());
        }
        if bytes.len() + tcp.pending > crate::archive::MAX_ENTRY {
            return Err(Fault::new("java/io/IOException", "stream write queue full"));
        }
        tcp.pending += bytes.len();
        tcp.queue.push_back(WriteRequest {
            bytes,
            offset: 0,
            promise,
        });
        Ok(())
    }

    pub(super) fn flush_stream(&mut self, id: u128, all: bool) -> Result<()> {
        if all && let Some(tcp) = self.stream_connection(id) {
            tcp.flushed = tcp.queue.len();
        }
        while let Some(tcp) = self.stream_connection(id) {
            if tcp.connecting.is_some() {
                break;
            }
            match tcp.drain() {
                Ok(Some(promise)) if promise != Value::Null => {
                    self.complete_future(promise, Value::Null)?;
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(err) => {
                    let cause = self.exception_object(err.into())?;
                    self.fail_stream(id, cause)?;
                    self.close_transport(id)?;
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) fn fail_stream(&mut self, id: u128, cause: Value) -> Result<()> {
        let Some(mut tcp) = self
            .vm
            .bindings
            .channels
            .active
            .get_mut(&id)
            .and_then(|c| c.transport.as_mut())
            .and_then(|t| t.stream.take())
        else {
            return Ok(());
        };
        let _ = tcp.stream.shutdown(Shutdown::Both);
        let cause = if cause == Value::Null {
            self.exception_object(closed())?
        } else {
            cause
        };
        for promise in tcp.roots().filter(|&v| v != Value::Null) {
            self.complete_future(promise, cause)?;
        }
        Ok(())
    }

    pub(super) fn shutdown_stream(&mut self, id: u128, method: &str) -> Result<Value> {
        let socket = self.vm.bindings.channels.channel(id)?.socket;
        let future = self.allocate(PROMISE, Data::Id(id))?;
        self.put(future, "channel", socket)?;
        let tcp = self.stream_connection(id).ok_or_else(closed)?;
        let how = match method {
            "shutdownInput" => Shutdown::Read,
            "shutdownOutput" => Shutdown::Write,
            _ => Shutdown::Both,
        };
        let cause = match tcp.stream.shutdown(how) {
            Ok(()) => {
                tcp.input_closed |= how != Shutdown::Write;
                tcp.output_closed |= how != Shutdown::Read;
                Value::Null
            }
            Err(e) => self.exception_object(e.into())?,
        };
        self.complete_future(future, cause)?;
        Ok(future)
    }

    fn poll_stream(&mut self, id: u128) -> Result<()> {
        if !self.finish_connect(id)? {
            return Ok(());
        }
        self.flush_stream(id, false)?;
        let Some(channel) = self.vm.bindings.channels.active.get(&id) else {
            return Ok(());
        };
        let (socket, pipeline) = (channel.socket, channel.pipeline);
        let config = self.field(socket, "config");
        let mut bytes = [0; 16384];
        let mut received = false;
        let mut eof = false;
        for _ in 0..16 {
            if self.vm.tick_budget_exhausted() {
                break;
            }
            if self.field(config, "AUTO_READ") == Value::Int(0)
                && !self.field(socket, "readPending").truth()
            {
                break;
            }
            let Some(tcp) = self.stream_connection(id) else {
                return Ok(());
            };
            if tcp.input_closed {
                break;
            }
            match tcp.stream.read(&mut bytes) {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(n) => {
                    received = true;
                    self.put(socket, "readPending", false.into())?;
                    self.allow_packet_work(n);
                    let packet = self.byte_buf(bytes[..n].to_vec())?;
                    self.forward_message(pipeline, true, packet)?;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => {
                    let cause = self.exception_object(e.into())?;
                    self.fail_stream(id, cause)?;
                    eof = true;
                    break;
                }
            }
        }
        if received && self.vm.bindings.channels.active.contains_key(&id) {
            self.transport_event(id, "channelReadComplete")?;
        }
        if eof && self.vm.bindings.channels.active.contains_key(&id) {
            if self.field(config, "ALLOW_HALF_CLOSURE").truth()
                && let Some(tcp) = self.stream_connection(id)
            {
                tcp.input_closed = true;
                let event = self.named(INPUT_SHUTDOWN, "INSTANCE")?;
                self.in_channel_loop(pipeline, |exec| exec.pipeline_user_event(pipeline, event))?;
            } else {
                self.close_transport(id)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    #[test]
    fn local_stream_resumes_partial_writes_and_drains_before_eof() -> io::Result<()> {
        let (client, server) = tokio::io::duplex(3);
        let mut client = Connection::local(client);
        let mut server = Stream::Local(server);
        client.queue.push_back(WriteRequest {
            bytes: vec![1, 2, 3, 4, 5],
            offset: 0,
            promise: Value::Int(1),
        });
        client.pending = 5;
        let mut data = [0; 5];
        assert_eq!(client.drain()?, None);
        assert_eq!(
            server.read(&mut data).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        client.flushed = 1;
        assert_eq!(client.drain()?, None);
        assert_eq!(client.pending, 2);
        assert_eq!(server.read(&mut data)?, 3);
        assert_eq!(client.drain()?, Some(Value::Int(1)));
        assert_eq!(client.pending, 0);
        client.stream.shutdown(Shutdown::Write)?;
        assert_eq!(server.read(&mut data[3..])?, 2);
        assert_eq!(data, [1, 2, 3, 4, 5]);
        assert_eq!(server.read(&mut data)?, 0);
        assert_eq!(server.write(&[6])?, 1);
        assert_eq!(client.stream.read(&mut data)?, 1);
        assert_eq!(data[0], 6);
        Ok(())
    }

    #[test]
    fn nonblocking_write_respects_flush_boundary_and_shutdown() -> io::Result<()> {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut client = Connection::open(
            server.local_addr()?,
            None,
            &[("TCP_NODELAY", true.into()), ("SO_KEEPALIVE", true.into())],
            Value::Int(1),
        )?;
        let (mut peer, _) = server.accept()?;
        assert!(client.connected()?);
        client.connecting = None;
        let Stream::Tcp(socket) = &client.stream else {
            panic!("expected TCP")
        };
        assert!(socket.nodelay()?);
        assert!(SockRef::from(socket).keepalive()?);
        for n in 1..=2 {
            client.queue.push_back(WriteRequest {
                bytes: vec![n as u8; 8],
                offset: 0,
                promise: Value::Int(n),
            });
            client.pending += 8;
        }
        client.flushed = 1;
        assert_eq!(client.drain()?, Some(Value::Int(1)));
        assert_eq!(client.drain()?, None);
        assert_eq!(client.pending, 8);
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut data = [0; 8];
        peer.read_exact(&mut data)?;
        assert_eq!(data, [1; 8]);
        peer.shutdown(Shutdown::Write)?;
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match client.stream.read(&mut data) {
                Ok(0) => break,
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                    std::thread::yield_now()
                }
                result => panic!("expected EOF, got {result:?}"),
            }
        }
        client.flushed = 1;
        assert_eq!(client.drain()?, Some(Value::Int(2)));
        peer.read_exact(&mut data)?;
        assert_eq!(data, [2; 8]);
        assert_eq!(client.pending, 0);
        Ok(())
    }
}
