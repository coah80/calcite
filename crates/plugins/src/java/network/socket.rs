use socket2::{Domain, Protocol, Socket, Type};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

pub(in crate::java) const SOCKET: &str = "java/net/Socket";
pub(in crate::java) const FACTORY: &str = "com/sun/jndi/dns/DnsContextFactory";
pub(in crate::java) const CONTEXT: &str = "javax/naming/directory/InitialDirContext";
const ERROR: &str = "java/net/SocketException";
const SERVER_WAIT: Duration = Duration::from_secs(5);

impl Execution<'_> {
    pub(crate) fn check_tcp_destination(&self, addr: SocketAddr) -> Result<()> {
        if self.vm.network.policy.open {
            return Ok(());
        }
        let settings = self.server()?.settings();
        if addr.ip().is_loopback()
            && settings.port == i32::from(addr.port())
            && (settings.host.is_empty()
                || settings.host.eq_ignore_ascii_case("localhost")
                || settings
                    .host
                    .parse::<IpAddr>()
                    .is_ok_and(|host| host.is_unspecified() || host == addr.ip()))
        {
            return Ok(());
        }
        Err(Fault::new(
            ERROR,
            "raw TCP connections are restricted by plugins/network.yml",
        ))
    }

    fn dns_context(&mut self, context: Value, environment: Value) -> Result<()> {
        let environment = self.copy_object(environment, "java/util/Hashtable")?;
        for &(key, value) in self.pairs(environment)? {
            match self.text(key)? {
                "java.naming.factory.initial"
                    if self.text(value)? != "com.sun.jndi.dns.DnsContextFactory" =>
                {
                    return Err(Fault::new(
                        "javax/naming/NoInitialContextException",
                        self.text(value)?,
                    ));
                }
                "java.naming.provider.url" if !self.text(value)?.starts_with("dns:") => {
                    return Err(Fault::new(
                        "javax/naming/ConfigurationException",
                        self.text(value)?,
                    ));
                }
                _ => {}
            }
        }
        self.put(context, "environment", environment)
    }
}

use super::tls::{self, TLS_SOCKET};
use std::io::{self, ErrorKind, Read, Write};
use std::time::Instant;

pub(super) struct Client {
    pub(super) owner: usize,
    socket: Arc<Socket>,
    pub(super) tls: Option<rustls::ClientConnection>,
    pub(super) tls_host: Option<String>,
    pub(super) tls_protocols: Vec<String>,
    pub(super) tls_ciphers: Vec<String>,
    pub(super) tls_alpn: Vec<Vec<u8>>,
    pub(super) verifier: Option<Arc<rustls_platform_verifier::Verifier>>,
    deadline: Option<Instant>,
    written: usize,
    pending_input: std::collections::VecDeque<u8>,
}

fn closed() -> Fault {
    Fault::new(ERROR, "socket closed")
}

impl Client {
    fn new(owner: usize, socket: Arc<Socket>) -> Self {
        Self {
            owner,
            socket,
            tls: None,
            tls_host: None,
            tls_protocols: Vec::new(),
            tls_ciphers: Vec::new(),
            tls_alpn: Vec::new(),
            verifier: None,
            deadline: None,
            written: 0,
            pending_input: Default::default(),
        }
    }

    pub(super) fn ensure_tls(&mut self) -> Result<()> {
        if self.tls.is_none()
            && let Some(host) = &self.tls_host
        {
            self.tls = Some(tls::session(
                &self.tls_protocols,
                &self.tls_ciphers,
                &self.tls_alpn,
                host,
                self.verifier.clone(),
            )?);
        }
        Ok(())
    }

    fn handshake(&mut self) -> io::Result<()> {
        if let Some(tls) = &mut self.tls {
            while tls.is_handshaking() || tls.wants_write() {
                tls.complete_io(&mut self.socket.as_ref())?;
            }
        }
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut socket = self.socket.as_ref();
        while self.written < bytes.len() {
            let rest = &bytes[self.written..];
            let n = match &mut self.tls {
                Some(tls) => rustls::Stream::new(tls, &mut socket).write(rest)?,
                None => socket.write(rest)?,
            };
            if n == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            self.written += n;
        }
        if let Some(tls) = &mut self.tls {
            rustls::Stream::new(tls, &mut socket).flush()?;
        }
        self.written = 0;
        Ok(())
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if !self.pending_input.is_empty() {
            return self.pending_input.read(bytes);
        }
        let mut socket = self.socket.as_ref();
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls, &mut socket).read(bytes),
            None => socket.read(bytes),
        }
    }
}

impl Execution<'_> {
    pub(super) fn client(&mut self, this: Value) -> Result<&mut Client> {
        self.vm
            .network
            .clients
            .get_mut(&this.index()?)
            .filter(|c| c.owner == self.principal)
            .ok_or_else(closed)
    }

    pub(super) fn install_client(&mut self, this: Value, socket: Arc<Socket>) -> Result<()> {
        if self.vm.network.clients.len() >= 256 {
            return Err(Fault::new(ERROR, "socket limit reached"));
        }
        self.vm
            .network
            .clients
            .insert(this.index()?, Client::new(self.principal, socket));
        Ok(())
    }

    fn init_client(&mut self, this: Value) -> Result<()> {
        let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
        socket.set_only_v6(false)?;
        self.install_client(this, Arc::new(socket))
    }

    fn peer_name(&self, target: Value) -> Result<&str> {
        let name = self.field(target, "hostname");
        self.text(if name == Value::Null {
            self.field(self.field(target, "host"), "ip")
        } else {
            name
        })
    }

    fn connect_tcp_socket(&mut self, this: Value, target: Value, millis: i32) -> Result<()> {
        use Value::Null;
        if millis < 0 {
            return Err(Fault::new(super::ILLEGAL, "negative timeout"));
        }
        if self.field(this, "remote") != Null {
            return Err(Fault::new(ERROR, "already connected"));
        }
        if self.field(target, "host") == Null {
            return Err(Fault::new(
                "java/net/UnknownHostException",
                self.text(self.field(target, "hostname"))?,
            ));
        }
        let addr = self.inet_address(target)?;
        let name = self.peer_name(target)?.to_owned();
        let plugin = self
            .vm
            .plugins
            .get(self.principal)
            .map_or("", |p| p.policy_name.as_str());
        let policy = &self.vm.network.policy;
        let secure = self.field(this, "protocol") != Null;
        if !policy.open {
            let trusted = self.field(self.field(target, "host"), "resolved").truth()
                || name == addr.ip().to_string();
            if trusted && policy.permits_tls(plugin, &name, addr.port()) {
                self.put(this, "tlsOnly", true.into())?;
            } else if secure || self.check_tcp_destination(addr).is_err() {
                return Err(Fault::new(
                    ERROR,
                    "connection restricted by plugins/network.yml",
                ));
            }
        }
        let address = match addr.ip() {
            IpAddr::V4(ip) => SocketAddr::new(ip.to_ipv6_mapped().into(), addr.port()),
            _ => addr,
        };
        let timeout = if millis == 0 {
            super::TIMEOUT
        } else {
            Duration::from_millis(millis as u64).min(super::TIMEOUT)
        };
        let socket = self.client(this)?.socket.clone();
        socket
            .connect_timeout(&address.into(), timeout)
            .map_err(|e| Fault::new("java/net/ConnectException", e.to_string()))?;
        socket.set_nonblocking(true)?;
        self.put(this, "remote", target)?;
        if secure {
            self.init_tls(this, &name)?;
        }
        Ok(())
    }

    fn init_tls_defaults(&mut self, this: Value) -> Result<()> {
        let protocol = self.field(this, "protocol");
        if protocol == Value::Null {
            return Ok(());
        }
        let protocols = tls::default_protocols(self.text(protocol)?);
        let ciphers = tls::supported_ciphers();
        let client = self.client(this)?;
        client.tls_protocols = protocols;
        client.tls_ciphers = ciphers;
        Ok(())
    }

    fn init_tls(&mut self, this: Value, name: &str) -> Result<()> {
        self.init_tls_defaults(this)?;
        tls::validate_server_name(name)?;
        self.client(this)?.tls_host = Some(name.to_owned());
        Ok(())
    }

    pub(super) fn create_client(&mut self, protocol: Value, args: &[Value]) -> Result<Value> {
        use Value::Null;
        let secure = protocol != Null;
        let this = self.new_object(if secure { TLS_SOCKET } else { SOCKET })?;
        self.put(this, "protocol", protocol)?;
        let result = (|| {
            match args {
                [base, host, port, auto] if secure && self.vm.heap.class(*base)? == SOCKET => {
                    let target = self.field(*base, "remote");
                    if target == Null {
                        return Err(Fault::new(ERROR, "socket not connected"));
                    }
                    let name = self.text(*host)?.to_owned();
                    if !self.vm.network.policy.open
                        && (!self.field(*base, "tlsOnly").truth()
                            || !self.peer_name(target)?.eq_ignore_ascii_case(&name)
                            || self.field(target, "port") != *port)
                    {
                        return Err(Fault::new(
                            ERROR,
                            "TLS peer restricted by plugins/network.yml",
                        ));
                    }
                    let socket = self.client(*base)?.socket.clone();
                    self.install_client(this, socket)?;
                    self.put(this, "remote", target)?;
                    if auto.truth() {
                        self.put(this, "closeBase", *base)?;
                    }
                    self.init_tls(this, &name)?;
                }
                [] => {
                    self.init_client(this)?;
                    self.init_tls_defaults(this)?;
                }
                [host, port] | [host, port, _, _] => {
                    let target = self.new_object("java/net/InetSocketAddress")?;
                    let address = if self.vm.heap.class(*host)? == "java/lang/String" {
                        self.lookup_addresses(*host, false)?[0]
                    } else {
                        *host
                    };
                    let port = u16::try_from(port.int()?)
                        .map_err(|_| Fault::new(super::ILLEGAL, "invalid port"))?;
                    self.resolved_socket(target, address, port)?;
                    self.init_client(this)?;
                    self.init_tls_defaults(this)?;
                    if let [_, _, local, port] = args {
                        let port = u16::try_from(port.int()?)
                            .map_err(|_| Fault::new(super::ILLEGAL, "invalid local port"))?;
                        let ip = if *local == Null {
                            IpAddr::from([0u16; 8])
                        } else {
                            self.text(self.field(*local, "ip"))?
                                .parse()
                                .map_err(|_| Fault::new(ERROR, "invalid local address"))?
                        };
                        let ip = match ip {
                            IpAddr::V4(v4) => v4.to_ipv6_mapped().into(),
                            _ => ip,
                        };
                        self.client(this)?
                            .socket
                            .bind(&SocketAddr::new(ip, port).into())?;
                    }
                    self.connect_tcp_socket(this, target, 0)?;
                }
                _ => return Err(Fault::new(ERROR, "unsupported socket arguments")),
            }
            Ok(this)
        })();
        if result.is_err() {
            self.close_client(this)?;
        }
        result
    }

    pub(super) fn close_client(&mut self, this: Value) -> Result<()> {
        let id = this.index()?;
        if self
            .vm
            .network
            .clients
            .get(&id)
            .is_some_and(|client| client.owner != self.principal)
        {
            return Err(closed());
        }
        if let Some(mut client) = self.vm.network.clients.remove(&id) {
            let channel = self.field(this, "channel");
            if channel != Value::Null {
                self.vm.network.channels.streams.remove(&channel.index()?);
                self.put(channel, "closed", true.into())?;
            }
            if let Some(tls) = &mut client.tls {
                tls.send_close_notify();
                let _ = tls.write_tls(&mut client.socket.as_ref());
            }
            let base = self.field(this, "closeBase");
            if base != Value::Null {
                self.vm.network.clients.remove(&base.index()?);
            }
        }
        Ok(())
    }

    fn client_io<T>(
        &mut self,
        this: Value,
        handshake: bool,
        mut op: impl FnMut(&mut Client) -> io::Result<T>,
    ) -> Result<T> {
        let timeout = self.field(this, "timeout").int().unwrap_or(0);
        let mut duration = if timeout > 0 {
            Some(Duration::from_millis(timeout as u64))
        } else {
            handshake.then_some(super::TIMEOUT)
        };
        let server = self.active_worker().is_none();
        if server {
            duration = duration.map(|limit| limit.min(SERVER_WAIT));
        }
        let result = loop {
            let client = self.client(this)?;
            let result = op(client);
            if !result
                .as_ref()
                .is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
            {
                break result;
            }
            if let Some(duration) = duration {
                let now = Instant::now();
                if now >= *client.deadline.get_or_insert(now + duration) {
                    client.deadline = None;
                    return Err(Fault::new(
                        "java/net/SocketTimeoutException",
                        "socket timed out",
                    ));
                }
            }
            if !server || duration.is_none() {
                return Err(self.pause_worker(1, true));
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        self.client(this)?.deadline = None;
        result.map_err(|e| {
            Fault::new(
                if handshake {
                    "javax/net/ssl/SSLHandshakeException"
                } else {
                    ERROR
                },
                e.to_string(),
            )
        })
    }

    pub(super) fn handshake(&mut self, this: Value) -> Result<()> {
        if self.field(this, "remote") == Value::Null {
            return Err(Fault::new(ERROR, "socket not connected"));
        }
        let client = self.client(this)?;
        client.ensure_tls()?;
        if client
            .tls
            .as_ref()
            .is_none_or(|session| !session.is_handshaking() && !session.wants_write())
        {
            return Ok(());
        }
        self.client_io(this, true, Client::handshake)?;
        self.handshake_completed(this)
    }

    pub(in crate::java) fn socket_write(&mut self, this: Value, bytes: &[u8]) -> Result<()> {
        self.charge(bytes.len())?;
        self.handshake(this)?;
        self.client_io(this, false, |client| client.write(bytes))
    }

    pub(in crate::java) fn socket_stream(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        match m.name {
            "close" => {
                self.close_client(this)?;
                return Ok(Some(Null));
            }
            "flush" => {
                self.handshake(this)?;
                return Ok(Some(Null));
            }
            "read" | "available" => {}
            _ => return Ok(None),
        }
        self.handshake(this)?;
        if m.name == "available" {
            let buffered = self.client(this)?.pending_input.len();
            if buffered > 0 {
                return Ok(Some(Int(buffered as i32)));
            }
            let client = self.client(this)?;
            let n = if let Some(tls) = &mut client.tls {
                tls.process_new_packets()
                    .map_err(|e| Fault::new(ERROR, e.to_string()))?
                    .plaintext_bytes_to_read()
            } else {
                let stream = std::net::TcpStream::from(client.socket.try_clone()?);
                match stream.peek(&mut [0; 8192]) {
                    Ok(n) => n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => 0,
                    Err(e) => return Err(e.into()),
                }
            };
            return Ok(Some(Int(n as i32)));
        }
        let array = args.first().copied().unwrap_or(Null);
        let start = args.get(1).map_or(Ok(0), |v| v.int())? as usize;
        let len = if args.is_empty() {
            1
        } else {
            let capacity = self.bytes(array)?.len();
            let count = args.get(2).map_or(Ok(capacity as i32), |v| v.int())? as usize;
            if start.saturating_add(count) > capacity {
                return Err(crate::java::io::index_error());
            }
            count
        };
        if len == 0 {
            return Ok(Some(Int(0)));
        }
        let ahead = self.field(this, "readAhead").int().unwrap_or(0) as usize;
        let mut bytes = vec![0; len.max(ahead).min(65536)];
        let count = self.client_io(this, false, |client| client.read(&mut bytes))?;
        let count = if count > len {
            self.client(this)?.pending_input.extend(&bytes[len..count]);
            len
        } else {
            count
        };
        self.charge(count)?;
        if count == 0 {
            return Ok(Some(Int(-1)));
        }
        if args.is_empty() {
            return Ok(Some(Int(bytes[0].into())));
        }
        self.write_slice(array, start, &bytes[..count])?;
        Ok(Some(Int(count as i32)))
    }
    pub(in crate::java) fn socket_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        match (m.class, m.name) {
            (CONTEXT, "<init>") => {
                self.dns_context(this, first()?)?;
                return Ok(Some(Null));
            }
            (CONTEXT, "getEnvironment") => {
                return self
                    .copy_object(self.field(this, "environment"), "java/util/Hashtable")
                    .map(Some);
            }
            (CONTEXT, "close") => {
                self.put(this, "environment", Null)?;
                return Ok(Some(Null));
            }
            (FACTORY, "getInitialContext") => {
                let context = self.new_object(CONTEXT)?;
                self.dns_context(context, first()?)?;
                return Ok(Some(context));
            }
            (SOCKET, "<init>") if matches!(m.descriptor, "()V" | "(Ljava/net/Proxy;)V") => {
                if !args.is_empty() && self.text(first()?)? != "DIRECT" {
                    return Err(Fault::new(ERROR, "unsupported socket proxy"));
                }
                self.init_client(this)?;
                return Ok(Some(Null));
            }
            (SOCKET, "close") => {
                self.close_client(this)?;
                return Ok(Some(Null));
            }
            (SOCKET, "isClosed") => {
                return Ok(Some(
                    (!self.vm.network.clients.contains_key(&this.index()?)).into(),
                ));
            }
            (SOCKET, "getChannel") => return Ok(Some(self.field(this, "channel"))),
            (SOCKET, "isInputShutdown" | "isOutputShutdown") => {
                return Ok(Some(
                    self.field(
                        this,
                        if m.name == "isInputShutdown" {
                            "inputShutdown"
                        } else {
                            "outputShutdown"
                        },
                    )
                    .truth()
                    .into(),
                ));
            }
            (SOCKET, "isConnected") => {
                return Ok(Some((self.field(this, "remote") != Null).into()));
            }
            (SOCKET, "getRemoteSocketAddress") => return Ok(Some(self.field(this, "remote"))),
            (SOCKET, "getInetAddress") => {
                return Ok(Some(self.field(self.field(this, "remote"), "host")));
            }
            (SOCKET, "getPort") => return Ok(Some(self.field(self.field(this, "remote"), "port"))),
            (SOCKET, _) => {}
            _ => return Ok(None),
        }
        let socket = self.client(this)?.socket.clone();
        let result = match m.name {
            "shutdownInput" | "shutdownOutput" => {
                let input = m.name == "shutdownInput";
                socket.shutdown(if input {
                    std::net::Shutdown::Read
                } else {
                    std::net::Shutdown::Write
                })?;
                self.put(
                    this,
                    if input {
                        "inputShutdown"
                    } else {
                        "outputShutdown"
                    },
                    true.into(),
                )?;
                Null
            }
            "setOOBInline" => {
                socket.set_out_of_band_inline(first()?.truth())?;
                Null
            }
            "getOOBInline" => socket.out_of_band_inline()?.into(),
            "setSendBufferSize" | "setReceiveBufferSize" => {
                let key = if m.name == "setSendBufferSize" {
                    "SO_SNDBUF"
                } else {
                    "SO_RCVBUF"
                };
                super::datagram::apply_option(&socket, key, first()?)?;
                Null
            }
            "getSendBufferSize" => Value::Int(socket.send_buffer_size()? as i32),
            "getReceiveBufferSize" => Value::Int(socket.recv_buffer_size()? as i32),
            "setTcpNoDelay" => {
                socket.set_tcp_nodelay(first()?.truth())?;
                Null
            }
            "getTcpNoDelay" => socket.tcp_nodelay()?.into(),
            "setReuseAddress" => {
                socket.set_reuse_address(first()?.truth())?;
                Null
            }
            "getReuseAddress" => socket.reuse_address()?.into(),
            "setSoLinger" => {
                let linger = if first()?.truth() {
                    let seconds = arg(args, 1)?.int()?;
                    if seconds < 0 {
                        return Err(Fault::new(super::ILLEGAL, "negative linger"));
                    }
                    Some(Duration::from_secs(seconds.min(65535) as u64))
                } else {
                    None
                };
                socket.set_linger(linger)?;
                Null
            }
            "getSoLinger" => Value::Int(socket.linger()?.map_or(-1, |time| time.as_secs() as i32)),
            "setKeepAlive" => {
                socket.set_keepalive(first()?.truth())?;
                Null
            }
            "getKeepAlive" => socket.keepalive()?.into(),
            "setSoTimeout" => {
                if first()?.int()? < 0 {
                    return Err(Fault::new(super::ILLEGAL, "negative timeout"));
                }
                self.put(this, "timeout", first()?)?;
                Null
            }
            "getSoTimeout" => Value::Int(self.field(this, "timeout").int().unwrap_or(0)),
            "connect" => {
                self.connect_tcp_socket(this, first()?, args.get(1).map_or(Ok(0), |v| v.int())?)?;
                Null
            }
            "getInputStream" | "getOutputStream" => {
                if self.field(this, "remote") == Null {
                    return Err(Fault::new(ERROR, "socket not connected"));
                }
                if self.field(this, "tlsOnly").truth()
                    && self.client(this)?.tls_host.is_none()
                    && self.client(this)?.tls.is_none()
                {
                    return Err(Fault::new(ERROR, "TLS required by plugins/network.yml"));
                }
                let stream = self.new_object(if m.name == "getInputStream" {
                    "java/io/InputStream"
                } else {
                    "java/io/OutputStream"
                })?;
                self.put(stream, "tcpSocket", this)?;
                stream
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::{Data, test_plugins};
    use Value::{Int, Null};
    use rustls::{ProtocolVersion, ServerConfig, ServerConnection, StreamOwned};
    use std::net::TcpListener;

    fn factory(exec: &mut Execution<'_>, name: &str) -> Result<Value> {
        let context = "javax/net/ssl/SSLContext";
        let protocol = exec.string(name)?;
        let value = exec
            .tls_configuration(
                Member::new(
                    context,
                    "getInstance",
                    "(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;",
                ),
                Null,
                &[protocol],
            )?
            .unwrap();
        exec.tls_configuration(Member::new(context,"init","([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V"),value,&[Null;3])?;
        Ok(exec
            .tls_configuration(
                Member::new(
                    context,
                    "getSocketFactory",
                    "()Ljavax/net/ssl/SSLSocketFactory;",
                ),
                value,
                &[],
            )?
            .unwrap())
    }

    #[test]
    fn restricted_tls_rejects_get_only_and_wrong_ports() -> Result<()> {
        let mut plugins = test_plugins();
        let mut vm = Execution::new(&mut plugins, None, 0);
        vm.vm.network.policy =
            super::super::Policy::parse("'': ['GET https://localhost', 'https://localhost:444']")?;
        for name in ["SSL", "TLS", "TLSv1.2", "TLSv1.3"] {
            let factory = factory(&mut vm, name)?;
            let host = vm.string("localhost")?;
            for port in [443, 445] {
                let error = vm
                    .tls_configuration(
                        Member::new(
                            "javax/net/SocketFactory",
                            "createSocket",
                            "(Ljava/lang/String;I)Ljava/net/Socket;",
                        ),
                        factory,
                        &[host, Int(port)],
                    )
                    .unwrap_err();
                assert_eq!(error.class, ERROR);
                assert!(error.message.contains("network.yml"));
            }
        }
        assert_eq!(
            factory(&mut vm, "SSLv3").unwrap_err().class,
            "java/security/NoSuchAlgorithmException"
        );
        assert!(vm.vm.network.clients.is_empty());
        Ok(())
    }

    #[test]
    fn layered_client_negotiates_tls_and_transfers_slices() -> Result<()> {
        let (cert, key) = calcite_http::certificate::generate("localhost").unwrap();
        let verifier = Arc::new(rustls_platform_verifier::Verifier::new_with_extra_roots(
            [cert.der().clone()], calcite_http::provider(),
        ).unwrap());
        let mut server_config = ServerConfig::builder_with_provider(calcite_http::provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], key.into())
            .unwrap();
        server_config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let config = Arc::new(server_config);
        for (version, expected, expected_proto, expected_cipher) in [
            (
                "TLSv1.2",
                ProtocolVersion::TLSv1_2,
                "TLSv1.2",
                "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256",
            ),
            (
                "TLSv1.3",
                ProtocolVersion::TLSv1_3,
                "TLSv1.3",
                "TLS_AES_128_GCM_SHA256",
            ),
        ] {
            let listener = TcpListener::bind(("localhost", 0))?;
            let port = listener.local_addr()?.port();
            let mut plugins = test_plugins();
            let mut vm = Execution::new(&mut plugins, None, 0);
            vm.vm.network.policy =
                super::super::Policy::parse(&format!("'': ['https://localhost:{port}']"))?;
            let host = vm.string("localhost")?;
            let port = Int(port.into());
            let base = vm.create_client(Null, &[host, port])?;
            let input = Member::new(SOCKET, "getInputStream", "()Ljava/io/InputStream;");
            assert_eq!(vm.socket_api(input, base, &[]).unwrap_err().class, ERROR);
            let factory = factory(&mut vm, version)?;
            let socket = vm
                .tls_configuration(
                    Member::new(
                        "javax/net/ssl/SSLSocketFactory",
                        "createSocket",
                        "(Ljava/net/Socket;Ljava/lang/String;IZ)Ljava/net/Socket;",
                    ),
                    factory,
                    &[base, host, port, Int(1)],
                )?
                .unwrap();
            let enabled = vm
                .tls_configuration(
                    Member::new(TLS_SOCKET, "getEnabledProtocols", "()[Ljava/lang/String;"),
                    socket,
                    &[],
                )?
                .unwrap();
            let proto_strs: Vec<String> = vm
                .vm
                .heap
                .values(enabled)?
                .iter()
                .map(|&v| vm.text(v).unwrap().to_owned())
                .collect();
            assert_eq!(proto_strs, vec![expected_proto.to_owned()]);
            let supported_ciphers = vm
                .tls_configuration(
                    Member::new(
                        TLS_SOCKET,
                        "getSupportedCipherSuites",
                        "()[Ljava/lang/String;",
                    ),
                    socket,
                    &[],
                )?
                .unwrap();
            assert!(
                vm.vm
                    .heap
                    .values(supported_ciphers)?
                    .iter()
                    .any(|&v| vm.text(v).unwrap() == expected_cipher)
            );
            let cipher_arg = vm.string(expected_cipher)?;
            let cipher_arr = vm.allocate("[Ljava/lang/String;", Data::Values(vec![cipher_arg]))?;
            vm.tls_configuration(
                Member::new(TLS_SOCKET, "setEnabledCipherSuites", "([Ljava/lang/String;)V"),
                socket,
                &[cipher_arr],
            )?;
            let params = vm
                .tls_configuration(
                    Member::new(
                        TLS_SOCKET,
                        "getSSLParameters",
                        "()Ljavax/net/ssl/SSLParameters;",
                    ),
                    socket,
                    &[],
                )?
                .unwrap();
            let alpn_item = vm.string("http/1.1")?;
            let alpn_arr = vm.allocate("[Ljava/lang/String;", Data::Values(vec![alpn_item]))?;
            vm.tls_configuration(
                Member::new(
                    "javax/net/ssl/SSLParameters",
                    "setApplicationProtocols",
                    "([Ljava/lang/String;)V",
                ),
                params,
                &[alpn_arr],
            )?;
            vm.tls_configuration(
                Member::new(
                    TLS_SOCKET,
                    "setSSLParameters",
                    "(Ljavax/net/ssl/SSLParameters;)V",
                ),
                socket,
                &[params],
            )?;
            let client = vm.client(socket)?;
            client.tls = None;
            client.verifier = Some(verifier.clone());
            let server = ServerConnection::new(config.clone()).unwrap();
            let worker = std::thread::spawn(move || {
                let (tcp, _) = listener.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut stream = StreamOwned::new(server, tcp);
                let mut bytes = [0; 4];
                stream.read_exact(&mut bytes).unwrap();
                assert_eq!(&bytes, b"ping");
                assert_eq!(stream.conn.server_name(), Some("localhost"));
                assert_eq!(stream.conn.protocol_version(), Some(expected));
                stream.write_all(b"pong").unwrap();
                stream.flush().unwrap();
                assert_eq!(stream.read(&mut bytes).unwrap(), 0);
            });
            let output = vm
                .socket_api(
                    Member::new(SOCKET, "getOutputStream", "()Ljava/io/OutputStream;"),
                    socket,
                    &[],
                )?
                .unwrap();
            let input = vm.socket_api(input, socket, &[])?.unwrap();
            let start = Instant::now();
            vm.client(socket)?.ensure_tls()?;
            while let Err(error) = vm.client(socket)?.handshake() {
                assert_eq!(error.kind(), ErrorKind::WouldBlock);
                assert!(start.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(1));
            }
            let alpn_selected = vm
                .tls_configuration(
                    Member::new(TLS_SOCKET, "getApplicationProtocol", "()Ljava/lang/String;"),
                    socket,
                    &[],
                )?
                .unwrap();
            assert_eq!(vm.text(alpn_selected)?, "http/1.1");
            let ssl_session = vm
                .tls_configuration(
                    Member::new(TLS_SOCKET, "getSession", "()Ljavax/net/ssl/SSLSession;"),
                    socket,
                    &[],
                )?
                .unwrap();
            let sess_proto = vm
                .tls_configuration(
                    Member::new(
                        "javax/net/ssl/SSLSession",
                        "getProtocol",
                        "()Ljava/lang/String;",
                    ),
                    ssl_session,
                    &[],
                )?
                .unwrap();
            assert_eq!(vm.text(sess_proto)?, expected_proto);
            let sess_cipher = vm
                .tls_configuration(
                    Member::new(
                        "javax/net/ssl/SSLSession",
                        "getCipherSuite",
                        "()Ljava/lang/String;",
                    ),
                    ssl_session,
                    &[],
                )?
                .unwrap();
            assert_eq!(vm.text(sess_cipher)?, expected_cipher);
            let certs = vm
                .tls_configuration(
                    Member::new(
                        "javax/net/ssl/SSLSession",
                        "getPeerCertificates",
                        "()[Ljava/security/cert/Certificate;",
                    ),
                    ssl_session,
                    &[],
                )?
                .unwrap();
            let peer_cert = vm.vm.heap.values(certs)?[0];
            let sans = vm
                .tls_configuration(
                    Member::new(
                        "java/security/cert/X509Certificate",
                        "getSubjectAlternativeNames",
                        "()Ljava/util/Collection;",
                    ),
                    peer_cert,
                    &[],
                )?
                .unwrap();
            let san_rows = vm.vm.heap.values(sans)?.to_vec();
            let first_row = vm.vm.heap.values(san_rows[0])?.to_vec();
            assert_eq!(vm.field(first_row[0], "value").int()?, 2);
            assert_eq!(vm.text(first_row[1])?, "localhost");
            let principal = vm
                .tls_configuration(
                    Member::new(
                        "java/security/cert/X509Certificate",
                        "getSubjectX500Principal",
                        "()Ljavax/security/auth/x500/X500Principal;",
                    ),
                    peer_cert,
                    &[],
                )?
                .unwrap();
            let dn = vm
                .tls_configuration(
                    Member::new(
                        "javax/security/auth/x500/X500Principal",
                        "getName",
                        "()Ljava/lang/String;",
                    ),
                    principal,
                    &[],
                )?
                .unwrap();
            assert!(!vm.text(dn)?.is_empty());
            let pub_key = vm
                .tls_configuration(
                    Member::new(
                        "java/security/cert/X509Certificate",
                        "getPublicKey",
                        "()Ljava/security/PublicKey;",
                    ),
                    peer_cert,
                    &[],
                )?
                .unwrap();
            let encoded = vm
                .signature(
                    Member::new("java/security/PublicKey", "getEncoded", "()[B"),
                    pub_key,
                    &[],
                )?
                .unwrap();
            assert!(!vm.bytes(encoded)?.is_empty());
            vm.tls_configuration(
                Member::new(
                    "java/security/cert/X509Certificate",
                    "verify",
                    "(Ljava/security/PublicKey;)V",
                ),
                peer_cert,
                &[pub_key],
            )?;
            vm.stream_write(output, b"ping")?;
            let mut encrypted = std::net::TcpStream::from(vm.client(socket)?.socket.try_clone()?);
            let session = vm.client(socket)?.tls.as_mut().unwrap();
            while session
                .process_new_packets()
                .unwrap()
                .plaintext_bytes_to_read()
                < 4
            {
                match session.read_tls(&mut encrypted) {
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    result => assert!(result? > 0),
                }
                assert!(start.elapsed() < Duration::from_secs(3));
            }
            let array = vm.allocate("[B", Data::Bytes(vec![0; 6]))?;
            assert_eq!(
                vm.io(
                    Member::new("java/io/InputStream", "read", "([BII)I"),
                    input,
                    &[array, Int(1), Int(4)]
                )?,
                Some(Int(4))
            );
            assert_eq!(vm.bytes(array)?, b"\0pong\0");
            vm.io(
                Member::new("java/io/InputStream", "close", "()V"),
                input,
                &[],
            )?;
            assert!(vm.vm.network.clients.is_empty());
            worker.join().unwrap();
        }
        Ok(())
    }
}
