use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};
use Value::{Int, Null};
use mio::{Events, Interest, Poll, Token};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

const PROVIDER: &str = "java/nio/channels/spi/SelectorProvider";
const SERVER_SOCKET: &str = "java/net/ServerSocket";
const SERVER: &str = "java/nio/channels/ServerSocketChannel";
const STREAM: &str = "java/nio/channels/SocketChannel";
const SELECTOR: &str = "java/nio/channels/Selector";
const ABSTRACT_SELECTOR: &str = "java/nio/channels/spi/AbstractSelector";
const KEY: &str = "java/nio/channels/SelectionKey";
const READ: i32 = 1;
const WRITE: i32 = 4;
const ACCEPT: i32 = 16;

pub(in crate::java) fn native(class: &str) -> bool {
    matches!(
        class,
        PROVIDER
            | SERVER_SOCKET
            | SERVER
            | STREAM
            | SELECTOR
            | ABSTRACT_SELECTOR
            | KEY
            | "java/nio/channels/SelectableChannel"
            | "java/nio/channels/NetworkChannel"
    )
}

pub(in crate::java) fn handles(class: &str) -> bool {
    matches!(
        class,
        PROVIDER | SERVER_SOCKET | SERVER | STREAM | SELECTOR | ABSTRACT_SELECTOR | KEY
    )
}

pub(super) struct Listener {
    pub(super) owner: usize,
    pub(super) socket: TcpListener,
}

#[derive(Default)]
pub(super) struct Channels {
    pub(super) listeners: HashMap<usize, Listener>,
    pub(super) streams: HashMap<usize, (usize, TcpStream)>,
    selectors: HashMap<usize, (usize, Option<Instant>)>,
}

impl Channels {
    pub(super) fn roots(&self, roots: &mut Vec<Value>) {
        roots.extend(
            self.listeners
                .keys()
                .chain(self.streams.keys())
                .chain(self.selectors.keys())
                .copied()
                .map(Value::Ref),
        );
    }

    pub(super) fn check_owner(&self, handle: Value, owner: usize) -> Result<()> {
        if let Value::Ref(id) = handle {
            let actual = self
                .listeners
                .get(&id)
                .map(|l| l.owner)
                .or_else(|| self.streams.get(&id).map(|p| p.0))
                .or_else(|| self.selectors.get(&id).map(|p| p.0));
            if actual.is_some_and(|id| id != owner) {
                return Err(closed());
            }
        }
        Ok(())
    }

    pub(super) fn remove(&mut self, owner: usize) {
        self.listeners.retain(|_, l| l.owner != owner);
        self.streams.retain(|_, (id, _)| *id != owner);
        self.selectors.retain(|_, (id, _)| *id != owner);
    }
}

fn closed() -> Fault {
    Fault::new("java/nio/channels/ClosedChannelException", "channel closed")
}
fn unbound() -> Fault {
    Fault::new("java/nio/channels/NotYetBoundException", "unbound channel")
}

impl Execution<'_> {
    pub(super) fn listen_tcp(&mut self, this: Value, target: Value, backlog: i32) -> Result<()> {
        let id = this.index()?;
        let address = if target == Null {
            SocketAddr::from(([0; 4], 0))
        } else {
            self.inet_address(target)?
        };
        if !self.vm.network.policy.open && !address.ip().is_loopback() {
            return Err(Fault::new(
                "java/net/BindException",
                "only loopback listeners allowed under plugins/network.yml",
            ));
        }
        let listeners = &self.vm.network.channels.listeners;
        if listeners.contains_key(&id) {
            return Err(Fault::new(
                "java/nio/channels/AlreadyBoundException",
                "already bound",
            ));
        }
        if listeners.len() >= 64 {
            return Err(Fault::new(
                "java/net/BindException",
                "listener limit reached",
            ));
        }
        let socket = Socket::new(
            Domain::for_address(address),
            Type::STREAM,
            Some(Protocol::TCP),
        )?;
        socket.set_reuse_address(self.field(this, "SO_REUSEADDR") != Int(0))?;
        let size = self.field(this, "SO_RCVBUF");
        if size != Null {
            super::datagram::apply_option(&socket, "SO_RCVBUF", size)?;
        }
        socket.set_nonblocking(true)?;
        socket
            .bind(&address.into())
            .map_err(|e| Fault::new("java/net/BindException", e.to_string()))?;
        socket.listen(if backlog <= 0 { 50 } else { backlog.min(1024) })?;
        let socket = TcpListener::from(socket);
        let local = self.socket_address(socket.local_addr()?)?;
        self.put(this, "local", local)?;
        self.vm.network.channels.listeners.insert(
            id,
            Listener {
                owner: self.principal,
                socket,
            },
        );
        Ok(())
    }

    fn accept_tcp(&mut self, this: Value) -> Result<Value> {
        let channels = &self.vm.network.channels;
        if self.field(this, "closed").truth() { return Err(closed()); }
        let listener = channels.listeners.get(&this.index()?).ok_or_else(unbound)?;
        if listener.owner != self.principal {
            return Err(closed());
        }
        if channels.streams.len() >= 512 {
            return Err(Fault::new(super::IO, "too many TCP channels"));
        }
        let (stream, addr) = match listener.socket.accept() {
            Ok(pair) => pair,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if self.field(this, "blocking").truth() {
                    return Err(self.pause_worker(1, true));
                }
                return Ok(Null);
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_nonblocking(true)?;
        let channel = self.new_object(STREAM)?;
        let remote = self.socket_address(addr)?;
        let local = self.socket_address(stream.local_addr()?)?;
        self.put(channel, "remote", remote)?;
        self.put(channel, "local", local)?;
        self.put(channel, "blocking", true.into())?;
        self.vm
            .network
            .channels
            .streams
            .insert(channel.index()?, (self.principal, stream));
        Ok(channel)
    }

    fn channel_transfer(&mut self, this: Value, buffer: Value, write: bool) -> Result<Value> {
        if !write && self.field(buffer, "readonly").truth() {
            return Err(Fault::new(
                "java/nio/ReadOnlyBufferException",
                "read-only buffer",
            ));
        }
        let pos = self.field(buffer, "position").int()?;
        let offset = self.field(buffer, "offset").int().unwrap_or(0);
        let array = self.field(buffer, "array");
        let mut stream = &self
            .vm
            .network
            .channels
            .streams
            .get(&this.index()?)
            .filter(|(owner, _)| *owner == self.principal)
            .ok_or_else(|| {
                Fault::new(
                    "java/nio/channels/NotYetConnectedException",
                    "not connected",
                )
            })?
            .1;
        let bytes = self.buffer_segment(buffer)?;
        if bytes.is_empty() {
            return Ok(Int(0));
        }
        let mut input = vec![0; if write { 0 } else { bytes.len().min(65536) }];
        let result = if write {
            stream.write(bytes)
        } else {
            stream.read(&mut input)
        };
        let count = match result {
            Ok(0) if !write => return Ok(Int(-1)),
            Ok(n) => n,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if self.field(this, "blocking").truth() {
                    return Err(self.pause_worker(1, true));
                }
                return Ok(Int(0));
            }
            Err(error) => return Err(error.into()),
        };
        self.charge(count)?;
        if !write {
            self.write_slice(array, (offset + pos) as usize, &input[..count])?;
        }
        self.put(buffer, "position", Int(pos + count as i32))?;
        Ok(Int(count as i32))
    }

    fn select_channels(&mut self, selector: Value, timeout: Option<i64>) -> Result<Value> {
        self.select_ready(selector, timeout, Null)
    }

    fn select_ready(
        &mut self,
        selector: Value,
        timeout: Option<i64>,
        consumer: Value,
    ) -> Result<Value> {
        if timeout.is_some_and(|ms| ms < 0) {
            return Err(Fault::new(super::ILLEGAL, "negative timeout"));
        }
        self.put(selector, "selecting", Null)?;
        let keys = self.field(selector, "keys");
        let selected = self.field(selector, "selected");
        let mut poll = Poll::new()?;
        let mut listeners = Vec::new();
        let mut streams = Vec::new();
        let mut removed = Vec::new();
        for &key in self.vm.heap.values(keys)?.iter() {
            let channel = self.field(key, "channel");
            let id = channel.index()?;
            if self.field(key, "cancelled").truth() || self.field(channel, "closed").truth() {
                removed.push(key);
                continue;
            }
            let ops = self.field(key, "interest").int()?;
            if ops == 0 {
                continue;
            }
            let token = Token(key.index()?);
            if let Some(listener) = self.vm.network.channels.listeners.get(&id) {
                let mut source = mio::net::TcpListener::from_std(listener.socket.try_clone()?);
                poll.registry()
                    .register(&mut source, token, Interest::READABLE)?;
                listeners.push(source);
            } else if let Some((_, stream)) = self.vm.network.channels.streams.get(&id) {
                let mut source = mio::net::TcpStream::from_std(stream.try_clone()?);
                let interest = match ops {
                    READ => Interest::READABLE,
                    WRITE => Interest::WRITABLE,
                    _ => Interest::READABLE | Interest::WRITABLE,
                };
                poll.registry().register(&mut source, token, interest)?;
                streams.push(source);
            }
        }
        for set in [keys, selected] {
            self.vm
                .heap
                .values_mut(set)?
                .retain(|v| !removed.contains(v));
        }
        let mut events = Events::with_capacity((listeners.len() + streams.len()).max(1));
        poll.poll(&mut events, Some(Duration::ZERO))?;
        let mut count = 0;
        for event in &events {
            let key = Value::Ref(event.token().0);
            let mut ready = 0;
            if event.is_readable() || event.is_read_closed() || event.is_error() {
                ready |= READ | ACCEPT;
            }
            if event.is_writable() || event.is_write_closed() || event.is_error() {
                ready |= WRITE;
            }
            ready &= self.field(key, "interest").int()?;
            if ready == 0 {
                continue;
            }
            if consumer != Null {
                self.put(key, "ready", Int(ready))?;
                self.virtual_call(consumer, "accept", "(Ljava/lang/Object;)V", &[key])?;
                count += 1;
                continue;
            }
            let previous = if self.add_element(selected, key, true)? {
                0
            } else {
                self.field(key, "ready").int()?
            };
            self.put(key, "ready", Int(previous | ready))?;
            if previous | ready != previous {
                count += 1;
            }
        }
        let wake = self.field(selector, "wake").truth();
        let interrupted = self.active_worker().is_some() && {
            let thread = self.current_thread()?;
            self.field(thread, "interrupted").truth()
        };
        let (_, deadline) = self
            .vm
            .network
            .channels
            .selectors
            .get_mut(&selector.index()?)
            .ok_or_else(closed)?;
        if count == 0
            && !wake
            && !interrupted
            && let Some(millis) = timeout
        {
            let now = Instant::now();
            if millis == 0
                || now < *deadline.get_or_insert(now + Duration::from_millis(millis as u64))
            {
                let remaining = deadline.filter(|_| millis != 0).map(|at| at.saturating_duration_since(now));
                if let Some(task) = self.active_worker() {
                    let thread = self.current_thread()?;
                    self.put(selector, "selecting", thread)?;
                    self.put(task, "parked", true.into())?;
                    if let Some(left) = remaining {
                        let wake = crate::java::monotonic_nanos().saturating_add(i64::try_from(left.as_nanos()).unwrap_or(i64::MAX));
                        self.put(task, "wakeAt", Value::Long(wake))?;
                    }
                }
                return Err(self.pause_worker(1, true));
            }
        }
        *deadline = None;
        if wake {
            self.put(selector, "wake", false.into())?;
        }
        Ok(Int(count))
    }

    pub(in crate::java) fn nio_socket(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let class = match self.vm.heap.class(this).unwrap_or(m.class) {
            ABSTRACT_SELECTOR => SELECTOR,
            other => other,
        }.to_owned();
        self.vm.network.channels.check_owner(this, self.principal)?;
        if class == SERVER_SOCKET {
            if m.name == "<init>" {
                let channel = self.new_object(SERVER)?;
                self.put(channel, "blocking", true.into())?;
                self.put(this, "channel", channel)?;
                self.put(this, "standalone", true.into())?;
                if let Some(&port) = args.first() {
                    let address = self.new_object("java/net/InetSocketAddress")?;
                    let host = args.get(2).copied().unwrap_or(Null);
                    self.address_api(Member::new("java/net/InetSocketAddress", "<init>", "(Ljava/net/InetAddress;I)V"),
                        address, &[host, port])?;
                    self.listen_tcp(channel, address, args.get(1).map_or(Ok(0), |v| v.int())?)?;
                }
                return Ok(Some(Null));
            }
            let channel = self.field(this, "channel");
            if channel == Null {
                return Ok(None);
            }
            self.vm
                .network
                .channels
                .check_owner(channel, self.principal)?;
            let local = self.field(channel, "local");
            if matches!(m.name, "bind" | "accept") {
                if self.field(channel, "closed").truth() {
                    return Err(Fault::new("java/net/SocketException", "socket closed"));
                }
                if (m.name == "bind") == (local != Null) {
                    let reason = if local == Null { "socket not bound" } else { "socket already bound" };
                    return Err(Fault::new("java/net/SocketException", reason));
                }
            }
            return Ok(Some(match m.name {
                "bind" => {
                    self.listen_tcp(channel, first()?, args.get(1).map_or(Ok(0), |v| v.int())?)?;
                    Null
                }
                "isBound" => (local != Null).into(),
                "isClosed" => self.field(channel, "closed").truth().into(),
                "getChannel" => if self.field(this,"standalone").truth(){Null}else{channel},
                "accept"=>{
                    let stream=self.accept_tcp(channel)?;
                    if stream==Null{return Err(Fault::new("java/net/SocketTimeoutException","accept timed out"));}
                    return self.nio_socket(Member::new(STREAM,"socket","()Ljava/net/Socket;"),stream,&[]);
                }
                "getLocalSocketAddress" => local,
                "getLocalPort" => {
                    if local == Null {
                        Int(-1)
                    } else {
                        self.field(local, "port")
                    }
                }
                "getInetAddress" => self.field(local, "host"),
                "close" => {
                    return self.nio_socket(Member::new(SERVER, "close", "()V"), channel, &[]);
                }
                "setReceiveBufferSize" | "setReuseAddress" => {
                    if self.field(channel, "closed").truth() {
                        return Err(closed());
                    }
                    let key = if m.name == "setReceiveBufferSize" {
                        "SO_RCVBUF"
                    } else {
                        "SO_REUSEADDR"
                    };
                    let v = first()?;
                    if key == "SO_RCVBUF" && v.int()? <= 0 {
                        return Err(Fault::new(super::ILLEGAL, "invalid buffer size"));
                    }
                    if let Some(listener) =
                        self.vm.network.channels.listeners.get(&channel.index()?)
                    {
                        super::datagram::apply_option(
                            &socket2::SockRef::from(&listener.socket),
                            key,
                            v,
                        )?;
                    }
                    self.put(channel, key, v)?;
                    Null
                }
                _ => return Ok(None),
            }));
        }
        if class == KEY {
            self.vm
                .network
                .channels
                .check_owner(self.field(this, "selector"), self.principal)?;
        }
        let closed_flag = self.field(this, "closed").truth();
        let value = match (class.as_str(), m.name) {
            (PROVIDER | SELECTOR | SERVER | STREAM, "provider") => self.named(PROVIDER, "mio")?,
            (PROVIDER, "openSelector") | (SELECTOR, "open") => {
                let selector = self.new_object(ABSTRACT_SELECTOR)?;
                for name in ["keys", "selected"] {
                    let set = self.set(Vec::new())?;
                    self.put(selector, name, set)?;
                }
                if self.vm.network.channels.selectors.len() >= 128 {
                    return Err(Fault::new(super::IO, "selector limit reached"));
                }
                self.vm
                    .network
                    .channels
                    .selectors
                    .insert(selector.index()?, (self.principal, None));
                selector
            }
            (PROVIDER, "openServerSocketChannel" | "openSocketChannel")
            | (SERVER | STREAM, "open")
                if args.is_empty() =>
            {
                let ty = match m.name {
                    "openServerSocketChannel" => SERVER,
                    "openSocketChannel" => STREAM,
                    _ => m.class,
                };
                let value = self.new_object(ty)?;
                self.put(value, "blocking", true.into())?;
                value
            }
            (_, "isOpen") => (!closed_flag).into(),
            (_, "close") => {
                let socket = self.field(this, "socket");
                if socket != Null {
                    self.close_client(socket)?;
                }
                let id = this.index()?;
                let channels = &mut self.vm.network.channels;
                channels.listeners.remove(&id);
                channels.streams.remove(&id);
                channels.selectors.remove(&id);
                self.put(this, "closed", true.into())?;
                Null
            }
            (SELECTOR, "wakeup") if closed_flag => this,
            _ if closed_flag => return Err(closed()),
            (SERVER, "bind") => {
                self.listen_tcp(this, first()?, args.get(1).map_or(Ok(0), |v| v.int())?)?;
                this
            }
            (SERVER, "accept") => self.accept_tcp(this)?,
            (SERVER, "socket") => {
                let existing = self.field(this, "socketView");
                if existing != Null {
                    return Ok(Some(existing));
                }
                let socket = self.new_object(SERVER_SOCKET)?;
                self.put(socket, "channel", this)?;
                self.put(this, "socketView", socket)?;
                socket
            }
            (STREAM, "socket") => {
                let existing = self.field(this, "socket");
                if existing != Null {
                    return Ok(Some(existing));
                }
                let (_, stream) = self
                    .vm
                    .network
                    .channels
                    .streams
                    .get(&this.index()?)
                    .ok_or_else(closed)?;
                let socket = Socket::from(stream.try_clone()?);
                let value = self.new_object(super::socket::SOCKET)?;
                self.install_client(value, std::sync::Arc::new(socket))?;
                self.put(value, "remote", self.field(this, "remote"))?;
                self.put(value, "channel", this)?;
                self.put(this, "socket", value)?;
                value
            }
            (STREAM, "read" | "write") if m.descriptor.starts_with("([") => {
                let buffers = self.vm.heap.values(first()?)?;
                let (start, len) = if args.len() == 3 {
                    (args[1].int()? as usize, args[2].int()? as usize)
                } else {
                    (0, buffers.len())
                };
                let buffers = buffers
                    .get(start..start.saturating_add(len))
                    .ok_or_else(crate::java::binary::bounds)?
                    .to_vec();
                let write = m.name == "write";
                let mut total = 0i64;
                for buffer in buffers {
                    self.charge(1)?;
                    let remaining = self.buffer_segment(buffer)?.len();
                    if remaining == 0 {
                        continue;
                    }
                    let count = self.channel_transfer(this, buffer, write)?.int()?;
                    if count <= 0 {
                        if total == 0 {
                            total = i64::from(count);
                        }
                        break;
                    }
                    total += i64::from(count);
                    if (count as usize) < remaining || self.field(this, "blocking").truth() {
                        break;
                    }
                }
                Value::Long(total)
            }
            (STREAM, "read" | "write") if args.len() == 1 => {
                self.channel_transfer(this, first()?, m.name == "write")?
            }
            (STREAM, "getRemoteAddress") => self.field(this, "remote"),
            (STREAM, "isConnected") => (self.field(this, "remote") != Null).into(),
            (SERVER | STREAM, "getLocalAddress") => self.field(this, "local"),
            (SERVER | STREAM, "configureBlocking") => {
                self.put(this, "blocking", first()?)?;
                this
            }
            (SERVER | STREAM, "isBlocking") => self.field(this, "blocking"),
            (SERVER | STREAM, "validOps") => Int(if class == SERVER {
                ACCEPT
            } else {
                READ | WRITE | 8
            }),
            (SERVER | STREAM, "register" | "keyFor") => {
                let selector = first()?;
                self.vm
                    .network
                    .channels
                    .check_owner(selector, self.principal)?;
                let keys = self.field(selector, "keys");
                if self.field(selector, "closed").truth() {
                    return Err(closed());
                }
                let existing = self
                    .vm
                    .heap
                    .values(keys)?
                    .iter()
                    .copied()
                    .find(|&k| self.field(k, "channel") == this);
                if m.name == "keyFor" {
                    return Ok(Some(existing.unwrap_or(Null)));
                }
                if self.field(this, "blocking").truth() {
                    return Err(Fault::new(
                        "java/nio/channels/IllegalBlockingModeException",
                        "blocking channel",
                    ));
                }
                let ops = arg(args, 1)?;
                let valid = if class == SERVER {
                    ACCEPT
                } else {
                    READ | WRITE | 8
                };
                if ops.int()? & !valid != 0 {
                    return Err(Fault::new(super::ILLEGAL, "invalid interest ops"));
                }
                let key = match existing {
                    Some(key) => key,
                    None => {
                        let key = self.new_object(KEY)?;
                        self.put(key, "selector", selector)?;
                        self.put(key, "channel", this)?;
                        self.put(key, "ready", Int(0))?;
                        self.add_element(keys, key, true)?;
                        key
                    }
                };
                self.put(key, "interest", ops)?;
                self.put(key, "attachment", args.get(2).copied().unwrap_or(Null))?;
                key
            }
            (SELECTOR, "keys") => self.field(this, "keys"),
            (SELECTOR, "selectedKeys") => self.field(this, "selected"),
            (SELECTOR, "wakeup") => {
                self.put(this, "wake", true.into())?;
                let thread = self.field(this, "selecting");
                if thread != Null {
                    self.wake_parked(thread)?;
                }
                this
            }
            (SELECTOR, "select" | "selectNow")
                if m.descriptor.starts_with("(Ljava/util/function/Consumer;") =>
            {
                let consumer = first()?;
                if consumer == Null {
                    return Err(Fault::null());
                }
                let timeout = if m.name == "selectNow" {
                    None
                } else {
                    Some(args.get(1).map_or(Ok(0), |v| v.long())?)
                };
                self.select_ready(this, timeout, consumer)?
            }
            (SELECTOR, "selectNow") => self.select_channels(this, None)?,
            (SELECTOR, "select") => {
                self.select_channels(this, Some(args.first().map_or(Ok(0), |v| v.long())?))?
            }
            (KEY, "channel" | "selector" | "attachment") => self.field(this, m.name),
            (KEY, "attach") => {
                let old = self.field(this, "attachment");
                self.put(this, "attachment", first()?)?;
                old
            }
            (KEY, "cancel") => {
                self.put(this, "cancelled", true.into())?;
                Null
            }
            (KEY, "isValid") => (!self.field(this, "cancelled").truth()
                && !self.field(self.field(this, "channel"), "closed").truth()
                && !self.field(self.field(this, "selector"), "closed").truth())
            .into(),
            (KEY, "readyOps") => self.field(this, "ready"),
            (KEY, "interestOps") if args.is_empty() => self.field(this, "interest"),
            (KEY, "interestOps") => {
                self.put(this, "interest", first()?)?;
                this
            }
            (KEY, "isAcceptable" | "isReadable" | "isWritable" | "isConnectable") => {
                let op = match m.name {
                    "isAcceptable" => ACCEPT,
                    "isReadable" => READ,
                    "isWritable" => WRITE,
                    _ => 8,
                };
                (self.field(this, "ready").int()? & op != 0).into()
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
