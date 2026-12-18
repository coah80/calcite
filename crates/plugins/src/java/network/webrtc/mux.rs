use super::*;
use calcite_webrtc::stun::{self, Binding, Transaction};
use std::{
    net::ToSocketAddrs,
    time::{Duration, Instant},
};

pub(super) struct Monitor {
    pub(super) owner: usize,
    pub(super) socket: Arc<UdpSocket>,
    server: SocketAddr,
    mapped: Option<SocketAddr>,
    sampled: Option<Instant>,
    next: Instant,
    transaction: Option<Transaction>,
    retry: u32,
    state: i32,
    success: i64,
    failure: i64,
    revision: i64,
}

impl Monitor {
    pub(super) fn poll(&mut self, now: Instant) {
        if now < self.next {
            return;
        }
        if self.retry >= 5 {
            self.failure += 1;
            self.state = 2;
            self.retry = 0;
            self.transaction = None;
            self.next = now + Duration::from_secs(5);
            return;
        }
        if self.transaction.is_none() {
            self.transaction = stun::transaction().ok();
        }
        if let Some(id) = self.transaction {
            let _ = self.socket.send_to(&stun::discovery(id), self.server);
        }
        self.next = now + Duration::from_millis(500 << self.retry);
        self.retry += 1;
    }

    pub(super) fn input(&mut self, from: SocketAddr, packet: &[u8], now: Instant) -> bool {
        if from != self.server {
            return false;
        }
        let Some(binding) = Binding::parse(packet) else {
            return false;
        };
        if binding.request || Some(binding.id) != self.transaction {
            return false;
        }
        let Some(address) = binding.mapped else {
            return false;
        };
        if self.mapped != Some(address) {
            self.revision += 1;
        }
        self.mapped = Some(address);
        self.success += 1;
        self.state = 1;
        self.sampled = Some(now);
        self.retry = 0;
        self.transaction = None;
        self.next = now + Duration::from_secs(15);
        true
    }
}

impl Runtime {
    fn shared_udp(&self, owner: usize, local: SocketAddr) -> Option<Arc<UdpSocket>> {
        if local.port() == 0 {
            return None;
        }
        self.peers
            .values()
            .map(|p| (p.owner, &p.socket))
            .chain(self.monitors.values().map(|p| (p.owner, &p.socket)))
            .chain(self.listeners.values().map(|p| (p.owner, &p.socket)))
            .find(|(o, s)| *o == owner && s.local_addr().ok() == Some(local))
            .map(|(_, s)| s.clone())
    }

    pub(super) fn udp(
        &self,
        owner: usize,
        address: SocketAddr,
        share: bool,
    ) -> std::io::Result<Arc<UdpSocket>> {
        if share && let Some(socket) = self.shared_udp(owner, address) {
            return Ok(socket);
        }
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Arc::new(socket))
    }
}

impl Execution<'_> {
    fn mux_socket(&self, args: &[Value]) -> Result<Arc<UdpSocket>> {
        let open = self.vm.network.policy.open;
        let default = if open { "0.0.0.0" } else { "127.0.0.1" };
        let ip = self
            .text(arg(args, 0)?)
            .unwrap_or(default)
            .parse::<IpAddr>()
            .map_err(|_| Fault::invalid("ICE bind address"))?;
        if !open && !ip.is_loopback() {
            return Err(Fault::invalid("ICE bind denied by network policy"));
        }
        let port =
            u16::try_from(arg(args, 1)?.int()?).map_err(|_| Fault::invalid("ICE bind port"))?;
        Ok(self
            .vm
            .network
            .rtc
            .udp(self.principal, SocketAddr::new(ip, port), true)?)
    }

    pub(super) fn stun_monitor(&mut self, name: &str, args: &[Value]) -> Result<Value> {
        let owner = self.principal;
        if matches!(name, "openNative" | "openForListenerNative") {
            let (socket, index) = if name == "openNative" {
                (self.mux_socket(args)?, 2)
            } else {
                let Some(listener) = self
                    .vm
                    .network
                    .rtc
                    .listeners
                    .get(&arg(args, 0)?.int()?)
                    .filter(|l| l.owner == owner)
                else {
                    return Ok(Int(-1));
                };
                (listener.socket.clone(), 1)
            };
            let host = self.text(arg(args, index)?)?;
            let port = u16::try_from(arg(args, index + 1)?.int()?)
                .map_err(|_| Fault::invalid("STUN port"))?;
            let open = self.vm.network.policy.open;
            if !open
                && host != "localhost"
                && !host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
            {
                return Ok(Int(-1));
            }
            let local = socket.local_addr()?;
            let Some(server) = (host, port)
                .to_socket_addrs()?
                .find(|a| a.is_ipv4() == local.is_ipv4() && (open || a.ip().is_loopback()))
            else {
                return Ok(Int(-1));
            };
            let runtime = &mut self.vm.network.rtc;
            let id = runtime.next_id();
            runtime.monitors.insert(
                id,
                Monitor {
                    owner,
                    socket,
                    server,
                    mapped: None,
                    sampled: None,
                    next: Instant::now(),
                    transaction: None,
                    retry: 0,
                    state: 0,
                    success: 0,
                    failure: 0,
                    revision: 0,
                },
            );
            return Ok(Int(id));
        }
        let id = arg(args, 0)?.int()?;
        let Some(m) = self
            .vm
            .network
            .rtc
            .monitors
            .get(&id)
            .filter(|m| m.owner == owner)
        else {
            return Ok(Null);
        };
        if name == "closeNative" {
            self.vm.network.rtc.monitors.remove(&id);
            return Ok(Null);
        }
        if arg(args, 1)?.int()? != 0 {
            return Ok(Null);
        }
        let server = m.server;
        let mapped = m.mapped;
        let mut fields = [
            Null,
            Int(server.port().into()),
            Null,
            Int(mapped.map_or(0, |s| s.port().into())),
            Int(m.state),
            Long(m.success),
            Long(m.failure),
            Long(m.revision),
            Long(m.sampled.map_or(-1, |i| i.elapsed().as_millis() as i64)),
            arg(args, 2)?,
        ];
        fields[0] = self.string(server.ip().to_string())?;
        if let Some(mapped) = mapped {
            fields[2] = self.string(mapped.ip().to_string())?;
        }
        self.rtc_object(
            "StunBinding",
            "(Ljava/lang/String;ILjava/lang/String;IIJJJJJ)V",
            &fields,
        )
    }
}

struct Admission {
    context: Vec<u8>,
    keys: HashMap<String, Vec<u8>>,
}

impl Admission {
    fn valid(&self, binding: &Binding, local: &str) -> bool {
        use hmac::{Hmac, KeyInit, Mac};
        let Some(kid) = local.strip_prefix("NXS1").and_then(|rest| rest.get(..4)) else {
            return false;
        };
        let Some(key) = self.keys.get(kid) else {
            return false;
        };
        let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(key) else {
            return false;
        };
        mac.update(&self.context);
        mac.update(local.as_bytes());
        let bytes = mac.finalize().into_bytes();
        binding.authentic(&calcite_java_core::base64::encode(&bytes[..24]))
    }
}

struct Request {
    source: SocketAddr,
    local: String,
    remote: String,
    deadline: Instant,
    packet: Vec<u8>,
    dispatched: bool,
}

pub(super) struct Listener {
    pub(super) owner: usize,
    pub(super) socket: Arc<UdpSocket>,
    pub(super) java: Value,
    requests: HashMap<i64, Request>,
    capacity: usize,
    timeout: Duration,
    admission: Option<Admission>,
    counts: [i64; 7],
}

impl Listener {
    pub(super) fn input(&mut self, from: SocketAddr, packet: &[u8], now: Instant) {
        let Some(binding) = Binding::parse(packet)
            .filter(|b| b.request && b.role.is_some() && b.priority.is_some())
        else {
            return;
        };
        let Some((local, remote)) = binding.username.and_then(|u| u.split_once(':')) else {
            return;
        };
        self.counts[0] += 1;
        if local.len() > 256
            || remote.len() > 256
            || local.len() < 4
            || remote.len() < 4
            || self
                .admission
                .as_ref()
                .is_some_and(|a| !a.valid(&binding, local))
        {
            self.counts[1] += 1;
            return;
        }
        if self
            .requests
            .values()
            .any(|r| r.source == from && r.local == local && r.remote == remote)
        {
            self.counts[6] += 1;
            return;
        }
        if self.requests.len() >= self.capacity {
            self.counts[1] += 1;
            return;
        }
        self.counts[5] += 1;
        self.requests.insert(
            self.counts[5],
            Request {
                source: from,
                local: local.into(),
                remote: remote.into(),
                deadline: now + self.timeout,
                packet: packet.to_vec(),
                dispatched: false,
            },
        );
    }

    pub(super) fn waiting(&self, request: i64) -> bool {
        self.requests.contains_key(&request)
    }

    pub(super) fn pending(&mut self, now: Instant) -> Vec<i64> {
        self.requests.retain(|_, r| r.deadline > now);
        self.requests
            .iter()
            .filter_map(|(&id, r)| (!r.dispatched).then_some(id))
            .collect()
    }
}

impl Execution<'_> {
    pub(super) fn mux_dispatch(&mut self, id: i32, request: i64) -> Result<()> {
        let Some(l) = self.vm.network.rtc.listeners.get_mut(&id) else {
            return Ok(());
        };
        let Some(r) = l.requests.get_mut(&request) else {
            return Ok(());
        };
        r.dispatched = true;
        let (java, local, remote, from) = (l.java, r.local.clone(), r.remote.clone(), r.source);
        let args = [
            Long(request),
            self.string(local)?,
            self.string(remote)?,
            self.string(from.ip().to_string())?,
            Int(from.port().into()),
        ];
        if !self
            .virtual_call(
                java,
                "dispatch",
                "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;I)Z",
                &args,
            )?
            .truth()
            && let Some(l) = self.vm.network.rtc.listeners.get_mut(&id)
        {
            l.requests.remove(&request);
            l.counts[1] += 1;
        }
        Ok(())
    }
}

impl Execution<'_> {
    pub(super) fn mux_method(&mut self, name: &str, this: Value, args: &[Value]) -> Result<Value> {
        let owner = self.principal;
        if name == "openNative" {
            let socket = self.mux_socket(args)?;
            let capacity = arg(args, 2)?.int()?.clamp(1, 4096) as usize;
            let timeout = Duration::from_millis(arg(args, 3)?.int()?.max(1) as u64);
            let runtime = &mut self.vm.network.rtc;
            if runtime
                .listeners
                .values()
                .any(|l| Arc::ptr_eq(&l.socket, &socket))
            {
                return Ok(Long(0));
            }
            let id = runtime.next_id();
            runtime.listeners.insert(
                id,
                Listener {
                    owner,
                    socket,
                    java: this,
                    requests: HashMap::new(),
                    capacity,
                    timeout,
                    admission: None,
                    counts: [0; 7],
                },
            );
            return Ok(Long(id.into()));
        }
        if matches!(name, "proxyRelayNative" | "setProxyProtocolNative") {
            return self.mux_proxy(name, args);
        }
        let id = if matches!(name, "listenerIdNative" | "closeNative") {
            i32::try_from(arg(args, 0)?.long()?).unwrap_or(-1)
        } else {
            arg(args, 0)?.int()?
        };
        let runtime = &self.vm.network.rtc;
        let Some(listener) = self
            .vm
            .network
            .rtc
            .listeners
            .get(&id)
            .filter(|l| l.owner == owner)
        else {
            return Ok(match name {
                "statsNative" | "prepareConfiguredNative" | "closeNative" => Null,
                _ => Int(-1),
            });
        };
        Ok(match name {
            "listenerIdNative" => Int(id),
            "closeNative" => {
                self.vm.network.rtc.listeners.remove(&id);
                Null
            }
            "statsNative" => {
                let mut counts = listener.counts;
                for p in runtime
                    .peers
                    .values()
                    .filter(|p| p.closed == 0 && Arc::ptr_eq(&p.socket, &listener.socket))
                {
                    counts[2] += 1;
                    counts[3] += i64::from(p.peer.selected.is_some());
                }
                counts[4] = listener.requests.len() as i64;
                self.allocate("[J", Data::Values(counts.into_iter().map(Long).collect()))?
            }
            "setAdmissionNative" => {
                let admission = if arg(args, 1)? == Null {
                    None
                } else {
                    let context = self.bytes(args[1])?.to_vec();
                    let names = self.vm.heap.values(arg(args, 2)?)?;
                    let values = self.vm.heap.values(arg(args, 3)?)?;
                    if names.len() != values.len() {
                        return Ok(Int(-1));
                    }
                    let mut keys = HashMap::new();
                    for (&kid, &value) in names.iter().zip(values.iter()) {
                        let key = self.bytes(value)?;
                        if key.is_empty() {
                            return Ok(Int(-1));
                        }
                        keys.insert(self.text(kid)?.to_string(), key.to_vec());
                    }
                    Some(Admission { context, keys })
                };
                self.vm
                    .network
                    .rtc
                    .listeners
                    .get_mut(&id)
                    .unwrap()
                    .admission = admission;
                Int(0)
            }
            "prepareConfiguredNative" => {
                let request = arg(args, 1)?.long()?;
                let Some(pending) = listener.requests.get(&request) else {
                    return self.mux_result(-1, -1);
                };
                let local = self.text(arg(args, 20)?)?.to_owned();
                let password = self.text(arg(args, 21)?)?.to_owned();
                let description = self.text(arg(args, 19)?)?.to_owned();
                if self
                    .vm
                    .network
                    .rtc
                    .peers
                    .values()
                    .any(|p| p.admission == Some((id, request)))
                    || pending.local != local
                    || !sdp::Description::parse(&description)
                        .is_ok_and(|d| d.ufrag == pending.remote)
                {
                    return self.mux_result(-1, -1);
                }
                let mut config = args[2..19].to_vec();
                config.insert(7, Int(0));
                let pc = self
                    .rtc_create_on(&config, Some(listener.socket.clone()))?
                    .int()?;
                if pc < 0 {
                    return self.mux_result(pc, -1);
                }
                let p = self.vm.network.rtc.peers.get_mut(&pc).unwrap();
                if p.peer.local.set_credentials(&local, &password).is_err()
                    || p.peer.remote_description(&description, true).is_err()
                {
                    self.vm.network.rtc.peers.remove(&pc);
                    return self.mux_result(-1, -1);
                }
                p.admission = Some((id, request));
                p.remote = Some((description, "offer".into()));
                p.describe(true);
                self.mux_result(0, pc)?
            }
            "acceptNative" | "attachNative" | "rejectNative" => {
                let request = arg(args, 1)?.long()?;
                let Some(pending) = listener.requests.get(&request) else {
                    return Ok(Int(-1));
                };
                if name != "rejectNative" {
                    let pc = arg(args, 2)?.int()?;
                    let Some(p) = self.vm.network.rtc.peers.get_mut(&pc).filter(|p| {
                        p.owner == owner
                            && p.peer.local.ufrag == pending.local
                            && p.admission.is_none_or(|key| key == (id, request))
                    }) else {
                        return Ok(Int(-1));
                    };
                    p.socket = listener.socket.clone();
                    if !p
                        .peer
                        .input(pending.source, &pending.packet, Instant::now())?
                    {
                        return Ok(Int(-1));
                    }
                    p.admission = None;
                    p.flush(&self.vm.network.rtc.proxies)?;
                }
                let listener = self.vm.network.rtc.listeners.get_mut(&id).unwrap();
                listener.counts[1] += i64::from(name == "rejectNative");
                listener.requests.remove(&request);
                Int(0)
            }
            _ => return Err(Fault::invalid("unknown ICE listener operation")),
        })
    }

    fn mux_result(&mut self, status: i32, peer: i32) -> Result<Value> {
        self.allocate("[I", Data::Values(vec![Int(status), Int(peer)]))
    }
}
