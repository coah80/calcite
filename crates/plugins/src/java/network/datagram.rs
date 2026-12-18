use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use Value::{Int, Null};
use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

pub(in crate::java) const SOCKET: &str = "java/net/DatagramSocket";
pub(in crate::java) const PACKET: &str = "java/net/DatagramPacket";
const ERROR: &str = "java/net/SocketException";

pub(super) struct Bound {
    pub(super) owner: usize,
    socket: UdpSocket,
    deadline: Option<Instant>,
}

pub(crate) const OPTIONS: &[&str] = &[
    "SO_BROADCAST",
    "SO_REUSEADDR",
    "SO_RCVBUF",
    "SO_SNDBUF",
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
    "SO_REUSEPORT",
];

pub(crate) fn apply_option(socket: &Socket, name: &str, value: Value) -> std::io::Result<()> {
    let size = || match value {
        Value::Int(n) if n > 0 => Ok(n as usize),
        _ => Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "invalid socket buffer size",
        )),
    };
    match name {
        "SO_BROADCAST" => socket.set_broadcast(value.truth()),
        "SO_REUSEADDR" => socket.set_reuse_address(value.truth()),
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
        "SO_REUSEPORT" => socket.set_reuse_port(value.truth()),
        "SO_RCVBUF" => socket.set_recv_buffer_size(size()?),
        "SO_SNDBUF" => socket.set_send_buffer_size(size()?),
        _ => Err(std::io::Error::new(
            ErrorKind::Unsupported,
            "unsupported socket option",
        )),
    }
}

pub(crate) fn bind_socket<'a>(
    address: SocketAddr,
    options: impl Iterator<Item = (&'a str, Value)>,
) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    for (name, value) in options {
        if value != Value::Null {
            apply_option(&socket, name, value)?;
        }
    }
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    Ok(socket.into())
}

fn invalid(reason: &str) -> Fault {
    Fault::new("java/lang/IllegalArgumentException", reason)
}

fn port(value: Value) -> Result<u16> {
    value.int()?.try_into().map_err(|_| invalid("invalid port"))
}

impl Execution<'_> {
    fn datagram_address(&self, host: Value, number: Value) -> Result<SocketAddr> {
        let ip = if host == Null {
            IpAddr::from([0; 4])
        } else {
            self.text(self.field(host, "ip"))?
                .parse()
                .map_err(|_| invalid("invalid address"))?
        };
        Ok(SocketAddr::new(ip, port(number)?))
    }

    fn packet_buffer(
        &mut self,
        packet: Value,
        data: Value,
        offset: i32,
        length: i32,
    ) -> Result<()> {
        if offset < 0 || length < 0 || offset as usize + length as usize > self.bytes(data)?.len() {
            return Err(invalid("invalid datagram slice"));
        }
        self.put(packet, "data", data)?;
        self.put(packet, "offset", Int(offset))?;
        self.put(packet, "length", Int(length))?;
        self.put(packet, "capacity", Int(length))
    }

    fn packet_peer(&mut self, packet: Value, address: Value) -> Result<()> {
        self.inet_address(address)?;
        self.put(packet, "host", self.field(address, "host"))?;
        self.put(packet, "port", self.field(address, "port"))
    }

    fn java_packet(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let host = self.field(this, "host");
        let number = self.field(this, "port");
        let result = match m.name {
            "<init>" | "setData" => {
                let data = first()?;
                let (offset, length, peer) = match args {
                    [_] => (0, self.bytes(data)?.len() as i32, &[][..]),
                    [_, Int(start), Int(len), rest @ ..] => (*start, *len, rest),
                    [_, Int(len), rest @ ..] => (0, *len, rest),
                    _ => return Err(Fault::missing(&m)),
                };
                self.packet_buffer(this, data, offset, length)?;
                match peer {
                    [address] => self.packet_peer(this, *address)?,
                    [address, number] => {
                        port(*number)?;
                        self.put(this, "host", *address)?;
                        self.put(this, "port", *number)?;
                    }
                    [] if m.name == "<init>" => self.put(this, "port", Int(-1))?,
                    [] => (),
                    _ => return Err(Fault::missing(&m)),
                }
                Null
            }
            "getData" => self.field(this, "data"),
            "getOffset" => self.field(this, "offset"),
            "getLength" => self.field(this, "length"),
            "getAddress" => host,
            "getPort" => number,
            "getSocketAddress" => self.socket_address(self.datagram_address(host, number)?)?,
            "setLength" => {
                self.packet_buffer(
                    this,
                    self.field(this, "data"),
                    self.field(this, "offset").int()?,
                    first()?.int()?,
                )?;
                Null
            }
            "setAddress" => {
                self.put(this, "host", first()?)?;
                Null
            }
            "setPort" => {
                port(first()?)?;
                self.put(this, "port", first()?)?;
                Null
            }
            "setSocketAddress" => {
                self.packet_peer(this, first()?)?;
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn bind_java_udp(&mut self, this: Value, address: SocketAddr) -> Result<()> {
        let id = this.index()?;
        if self.vm.network.datagrams.contains_key(&id) {
            return Err(Fault::new(ERROR, "already bound"));
        }
        if self.vm.network.datagrams.len() >= 256 {
            return Err(Fault::new(ERROR, "datagram socket limit reached"));
        }
        let options = OPTIONS.iter().map(|&key| (key, self.field(this, key)));
        let socket = bind_socket(address, options)
            .map_err(|e| Fault::new("java/net/BindException", e.to_string()))?;
        let local = self.socket_address(socket.local_addr()?)?;
        self.put(this, "local", local)?;
        self.vm.network.datagrams.insert(
            id,
            Bound {
                owner: self.principal,
                socket,
                deadline: None,
            },
        );
        Ok(())
    }

    fn transfer_datagram(&mut self, this: Value, packet: Value, sending: bool) -> Result<()> {
        let data = self.field(packet, "data");
        let start = self.field(packet, "offset").int()? as usize;
        let length = self
            .field(packet, if sending { "length" } else { "capacity" })
            .int()? as usize;
        let range = start..start + length;
        let id = this.index()?;
        if !self.vm.network.datagrams.contains_key(&id) {
            self.bind_java_udp(this, ([0; 4], 0).into())?;
        }
        if sending {
            let host = self.field(packet, "host");
            if host == Null {
                return Err(invalid("packet has no destination"));
            }
            let target = self.datagram_address(host, self.field(packet, "port"))?;
            if !self.vm.network.policy.open && !target.ip().is_loopback() {
                return Err(Fault::new(
                    ERROR,
                    "raw UDP connections are restricted by plugins/network.yml",
                ));
            }
            let bytes = self
                .bytes(data)?
                .get(range)
                .ok_or_else(|| invalid("invalid datagram slice"))?;
            self.vm.network.datagrams[&id]
                .socket
                .send_to(bytes, target)?;
            return self.charge(length);
        }
        let timeout = self.field(this, "timeout").int().unwrap_or(0);
        let bound = self
            .vm
            .network
            .datagrams
            .get_mut(&id)
            .ok_or_else(|| Fault::new(ERROR, "socket closed"))?;
        let Data::Bytes(buffer) = &mut self.vm.heap.object_mut(data)?.data else {
            return Err(invalid("expected byte array"));
        };
        let slice = buffer
            .get_mut(range)
            .ok_or_else(|| invalid("invalid datagram slice"))?;
        match bound.socket.recv_from(slice) {
            Ok((count, address)) => {
                bound.deadline = None;
                self.charge(count)?;
                let peer = self.socket_address(address)?;
                self.packet_peer(packet, peer)?;
                self.put(packet, "length", Int(count as i32))
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if timeout > 0 {
                    let now = Instant::now();
                    if now
                        >= *bound
                            .deadline
                            .get_or_insert(now + Duration::from_millis(timeout as u64))
                    {
                        bound.deadline = None;
                        return Err(Fault::new(
                            "java/net/SocketTimeoutException",
                            "receive timed out",
                        ));
                    }
                }
                Err(self.pause_worker(1, true))
            }
            Err(e) => {
                bound.deadline = None;
                Err(Fault::new(ERROR, e.to_string()))
            }
        }
    }

    pub(in crate::java) fn java_datagram(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        if m.class == PACKET {
            return self.java_packet(m, this, args);
        }
        let first = || arg(args, 0);
        let id = this.index()?;
        let local = self.field(this, "local");
        let closed = self.field(this, "closed").truth();
        let result = match m.name {
            "close" => {
                self.vm.network.datagrams.remove(&id);
                self.put(this, "closed", true.into())?;
                Null
            }
            "isClosed" => closed.into(),
            "isBound" => (local != Null).into(),
            "getLocalPort" => {
                if closed {
                    Int(-1)
                } else if local == Null {
                    Int(0)
                } else {
                    self.field(local, "port")
                }
            }
            "getLocalSocketAddress" => {
                if closed {
                    Null
                } else {
                    local
                }
            }
            "getLocalAddress" => {
                if closed {
                    Null
                } else {
                    self.field(local, "host")
                }
            }
            _ if closed => return Err(Fault::new(ERROR, "socket closed")),
            "<init>" | "bind" => {
                let address = match *args {
                    [Null] if m.name == "<init>" => return Ok(Some(Null)),
                    [] | [Null] => ([0; 4], 0).into(),
                    [number @ Int(_)] => self.datagram_address(Null, number)?,
                    [number, host] => self.datagram_address(host, number)?,
                    [address] => self.inet_address(address)?,
                    _ => return Err(Fault::missing(&m)),
                };
                self.bind_java_udp(this, address)?;
                Null
            }
            "send" | "receive" => {
                self.transfer_datagram(this, first()?, m.name == "send")?;
                Null
            }
            "setSoTimeout" => {
                if first()?.int()? < 0 {
                    return Err(invalid("negative timeout"));
                }
                self.put(this, "timeout", first()?)?;
                Null
            }
            "getSoTimeout" => Int(self.field(this, "timeout").int().unwrap_or(0)),
            "setReuseAddress" | "setBroadcast" | "setReceiveBufferSize" | "setSendBufferSize" => {
                let key = match m.name {
                    "setReuseAddress" => "SO_REUSEADDR",
                    "setBroadcast" => "SO_BROADCAST",
                    "setReceiveBufferSize" => "SO_RCVBUF",
                    _ => "SO_SNDBUF",
                };
                if let Some(bound) = self.vm.network.datagrams.get(&id) {
                    apply_option(&SockRef::from(&bound.socket), key, first()?)?;
                }
                self.put(this, key, first()?)?;
                Null
            }
            "setTrafficClass" => {
                let tos =
                    u8::try_from(first()?.int()?).map_err(|_| invalid("invalid traffic class"))?;
                let bound = self
                    .vm
                    .network
                    .datagrams
                    .get(&id)
                    .ok_or_else(|| Fault::new(ERROR, "socket not bound"))?;
                let socket = SockRef::from(&bound.socket);
                if socket.local_addr()?.is_ipv4() {
                    socket.set_tos_v4(tos.into())?;
                } else {
                    #[cfg(any(target_os = "android", target_os = "dragonfly", target_os = "freebsd",
                        target_os = "fuchsia", target_os = "linux", target_os = "macos",
                        target_os = "netbsd", target_os = "openbsd", target_os = "cygwin"))]
                    socket.set_tclass_v6(tos.into())?;
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::test_plugins;

    #[test]
    fn udp_slices_timeouts_and_lifecycle() -> Result<()> {
        let mut plugins = test_plugins();
        let mut vm = Execution::new(&mut plugins, None, 0);
        let socket = vm.new_object(SOCKET)?;
        vm.bind_java_udp(socket, ([127, 0, 0, 1], 0).into())?;
        let address = vm.inet_address(vm.field(socket, "local"))?;
        let client = UdpSocket::bind(SocketAddr::from(([127, 0, 0, 1], 0)))?;
        client.set_read_timeout(Some(Duration::from_secs(1)))?;
        let packet = vm.new_object(PACKET)?;
        let array = vm.allocate("[B", Data::Bytes(vec![7; 6]))?;
        assert!(vm.packet_buffer(packet, array, 2, 5).is_err());
        vm.packet_buffer(packet, array, 2, 3)?;
        for bytes in [&[1][..], &[2, 3, 4, 5]] {
            client.send_to(bytes, address)?;
            vm.transfer_datagram(socket, packet, false)?;
            assert_eq!(
                vm.field(packet, "port"),
                Int(client.local_addr()?.port().into())
            );
            vm.transfer_datagram(socket, packet, true)?;
            let mut reply = [0; 6];
            let (n, source) = client.recv_from(&mut reply)?;
            assert_eq!(source, address);
            assert_eq!(&reply[..n], &bytes[..bytes.len().min(3)]);
        }
        assert_eq!(vm.bytes(array)?, &[7, 7, 2, 3, 4, 7]);
        vm.put(socket, "timeout", Int(1))?;
        vm.vm
            .network
            .datagrams
            .get_mut(&socket.index()?)
            .unwrap()
            .deadline = Some(Instant::now());
        assert_eq!(
            vm.transfer_datagram(socket, packet, false)
                .unwrap_err()
                .class,
            "java/net/SocketTimeoutException"
        );
        vm.java_datagram(Member::new(SOCKET, "close", "()V"), socket, &[])?;
        assert_eq!(
            vm.java_datagram(Member::new(SOCKET, "isClosed", "()Z"), socket, &[])?,
            Some(Int(1))
        );
        let second = vm.new_object(SOCKET)?;
        vm.bind_java_udp(second, address)?;
        vm.vm.network.remove(0);
        UdpSocket::bind(address)?;
        Ok(())
    }
}
