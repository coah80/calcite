use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};
mod mux;
mod proxy;
mod runtime;
use crate::vm::Data;
use Value::{Int, Long, Null};
use calcite_webrtc::{Channel, Identity, Peer, Reliability, sdp};
use runtime::Notice;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::{IpAddr, SocketAddr, UdpSocket},
    path::Path,
    sync::Arc,
};

struct DataChannel {
    peer: i32,
    stream: u16,
    config: Channel,
    callbacks: HashSet<String>,
    open: bool,
    closed: bool,
    messages: VecDeque<Vec<u8>>,
    available: usize,
}

struct Entry {
    owner: usize,
    listener: Value,
    socket: Arc<UdpSocket>,
    peer: Peer,
    admission: Option<(i32, i64)>,
    auto_negotiate: bool,
    dispatch_at: Option<std::time::Instant>,
    local_type: Option<String>,
    remote: Option<(String, String)>,
    callbacks: HashSet<String>,
    notices: VecDeque<Notice>,
    connected: bool,
    closed: i32,
}

#[derive(Default)]
pub(super) struct Runtime {
    certificates: HashMap<usize, Identity>,
    attempts: i64,
    last: i32,
    peers: HashMap<i32, Entry>,
    channels: HashMap<i32, DataChannel>,
    monitors: HashMap<i32, mux::Monitor>,
    listeners: HashMap<i32, mux::Listener>,
    proxies: HashMap<(usize, SocketAddr), proxy::Proxy>,
    dispatch_delay: HashMap<usize, std::time::Duration>,
    log_level: i32,
    settings: [i32; 13],
}

impl Execution<'_> {
    pub(crate) fn rtc_method(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let Some(class) = m.class.strip_prefix("tel/schich/libdatachannel/") else {
            return Ok(None);
        };
        let value = match (class, m.name) {
            ("LinuxLibc", "detect") => self.string(if cfg!(target_env = "musl") {
                "musl"
            } else {
                "glibc"
            })?,
            ("Platform", "loadNativeLibrary")
                if self.text(arg(args, 0)?)? == "datachannel-java" =>
            {
                self.vm.network.rtc.certificates.insert(
                    self.principal,
                    calcite_webrtc::identity().map_err(|e| {
                        Fault::new("java/security/GeneralSecurityException", e.to_string())
                    })?,
                );
                Value::Null
            }
            ("LibDataChannel", "setLogLevelNative") => {
                self.vm.network.rtc.log_level = arg(args, 0)?.int()?;
                Value::Null
            }
            ("LibDataChannel", "setSctpSettingsNative") => {
                for (i, setting) in self.vm.network.rtc.settings.iter_mut().enumerate() {
                    *setting = arg(args, i)?.int()?;
                }
                Value::Null
            }
            ("LibDataChannel", "freeMemory") => {
                if arg(args, 0)?.long()? != 0 {
                    return Err(Fault::invalid("data channel buffers are managed by the VM"));
                }
                Null
            }
            ("IceUdpMuxListener", name) if name.ends_with("Native") && name != "prepareNative" => {
                self.mux_method(name, this, args)?
            }
            ("StunUdpMuxMonitor", name) if name.ends_with("Native") => {
                self.stun_monitor(name, args)?
            }
            ("LibDataChannelNative", _) | ("PeerConnection", "closeAsyncNative") => {
                self.rtc_native(m, args)?
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}

impl Execution<'_> {
    fn rtc_create_on(&mut self, args: &[Value], shared: Option<Arc<UdpSocket>>) -> Result<Value> {
        let owner = self.principal;
        let open = self.vm.network.policy.open;
        self.vm.network.rtc.attempts += 1;
        if self.vm.network.rtc.peers.len() >= 256 {
            return Ok(Int(-2));
        }
        let default = if open { "0.0.0.0" } else { "127.0.0.1" };
        let Ok(ip) = self
            .text(arg(args, 2)?)
            .unwrap_or(default)
            .parse::<IpAddr>()
        else {
            return Ok(Int(-1));
        };
        if !open && !ip.is_loopback() {
            return Ok(Int(-1));
        }
        let begin = arg(args, 10)?.int()?;
        let end = arg(args, 11)?.int()?.max(begin);
        if !(0..=65535).contains(&begin) || end > 65535 {
            return Ok(Int(-1));
        }
        let socket = shared.or_else(|| {
            (begin..=end.min(begin + 255)).find_map(|port| {
                self.vm
                    .network
                    .rtc
                    .udp(owner, SocketAddr::new(ip, port as u16), args[6].truth())
                    .ok()
            })
        });
        let Some(socket) = socket else {
            return Ok(Int(-2));
        };
        let mut addr = socket.local_addr()?;
        if addr.ip().is_unspecified() {
            let route = UdpSocket::bind(SocketAddr::new(ip, 0))?;
            let dest = if ip.is_ipv4() {
                "192.0.2.1:9"
            } else {
                "[2001:db8::1]:9"
            };
            if route.connect(dest).is_ok() {
                addr.set_ip(route.local_addr()?.ip());
            } else {
                addr.set_ip(if ip.is_ipv4() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    std::net::Ipv6Addr::LOCALHOST.into()
                });
            }
        }
        let identity = if args.get(15).is_some_and(|v| *v != Null) {
            let mut read = |value| {
                let path = self.private_path(owner, Path::new(self.text(value)?))?;
                String::from_utf8(self.read_file(&path)?).map_err(|_| Fault::invalid("invalid PEM"))
            };
            sdp::pem_identity(&read(args[15])?, &read(arg(args, 16)?)?)?
        } else {
            self.vm
                .network
                .rtc
                .certificates
                .get(&owner)
                .cloned()
                .ok_or_else(|| Fault::invalid("libdatachannel not initialized"))?
        };
        let max = match args[13].int()? {
            n if n > 0 => n.min(16 << 20) as u32,
            _ => 262144,
        };
        let mut peer = Peer::new(addr, identity, max)?;
        peer.loopback_only = !open;
        let runtime = &mut self.vm.network.rtc;
        peer.settings = runtime.settings;
        let id = runtime.next_id();
        runtime.peers.insert(
            id,
            Entry {
                owner,
                listener: Null,
                socket,
                peer,
                callbacks: Default::default(),
                notices: Default::default(),
                admission: None,
                auto_negotiate: !args[8].truth(),
                dispatch_at: None,
                local_type: None,
                remote: None,
                connected: false,
                closed: 0,
            },
        );
        Ok(Int(id))
    }

    fn rtc_native(&mut self, m: Member<'_>, args: &[Value]) -> Result<Value> {
        let name = m.name;
        if name == "setTestDispatchDelay" {
            let delay = arg(args, 0)?.int()?;
            if delay < 0 {
                return Ok(Int(-1));
            }
            self.vm.network.rtc.dispatch_delay.insert(
                self.principal,
                std::time::Duration::from_millis(delay as u64),
            );
            return Ok(Int(0));
        }
        if name == "rtcGetPeerConnectionCreationAttempts" {
            return Ok(Long(self.vm.network.rtc.attempts));
        }
        if matches!(
            name,
            "rtcCreatePeerConnection" | "rtcCreatePeerConnectionWithIdentity"
        ) {
            return self.rtc_create_on(args, None);
        }
        let id = arg(args, 0)?.int()?;
        let runtime = &self.vm.network.rtc;
        let channel = runtime.channels.get(&id);
        let pc = channel.map_or(id, |c| c.peer);
        if !runtime
            .peers
            .get(&pc)
            .is_some_and(|p| p.owner == self.principal)
        {
            return Ok(if m.descriptor.ends_with('I') {
                Int(-1)
            } else if m.descriptor.ends_with('Z') {
                (name == "rtcIsClosed").into()
            } else {
                Null
            });
        }
        if let Some(event) = name
            .strip_prefix("rtcSet")
            .and_then(|s| s.strip_suffix("Callback"))
        {
            let enabled = arg(args, 1)?.truth();
            let runtime = &mut self.vm.network.rtc;
            let callbacks = if let Some(c) = runtime.channels.get_mut(&id) {
                &mut c.callbacks
            } else {
                &mut runtime.peers.get_mut(&pc).unwrap().callbacks
            };
            if enabled {
                callbacks.insert(event.to_owned());
            } else {
                callbacks.remove(event);
            }
            return Ok(Int(0));
        }
        if channel.is_some() {
            return self.rtc_channel(pc, id, name, args);
        }
        let text = |n: usize| {
            args.get(n)
                .and_then(|&v| self.text(v).ok())
                .unwrap_or_default()
                .to_string()
        };
        let a = text(1);
        let b = text(2);
        let c = text(3);
        let runtime = &mut self.vm.network.rtc;
        let p = runtime.peers.get_mut(&pc).unwrap();
        let peer = &mut p.peer;
        let result = match name {
            "setupPeerConnectionListener" => {
                p.listener = arg(args, 1)?;
                Int(0)
            }
            "rtcSetRemoteDescription" => {
                let offer = b == "offer" || b.is_empty() && p.local_type.is_none();
                if peer.remote_description(&a, offer).is_err() {
                    return Ok(Int(-1));
                }
                p.remote = Some((a, if offer { "offer" } else { "answer" }.into()));
                p.notices.push_back(Notice::Number(
                    "SignalingStateChange",
                    if offer { 2 } else { 0 },
                ));
                p.notices.push_back(Notice::Number("StateChange", 1));
                p.notices.push_back(Notice::Number("IceStateChange", 1));
                if offer && p.auto_negotiate {
                    p.describe(true);
                }
                Int(0)
            }
            "rtcSetLocalDescription" | "rtcSetLocalDescriptionWithIce" => {
                if name.ends_with("WithIce") && peer.local.set_credentials(&b, &c).is_err() {
                    return Ok(Int(-1));
                }
                let answer = a == "answer" || a.is_empty() && p.remote.is_some();
                if answer && p.remote.is_none() {
                    return Ok(Int(-1));
                }
                p.describe(answer);
                Int(0)
            }
            "rtcGetLocalDescription"
            | "rtcGetLocalDescriptionType"
            | "rtcGetRemoteDescription"
            | "rtcGetRemoteDescriptionType"
            | "rtcGetLocalAddress"
            | "rtcGetRemoteAddress" => {
                let value = match name {
                    "rtcGetLocalDescription" => p.local_type.as_ref().map(|_| peer.description()),
                    "rtcGetLocalDescriptionType" => p.local_type.clone(),
                    "rtcGetRemoteDescription" => p.remote.as_ref().map(|v| v.0.clone()),
                    "rtcGetRemoteDescriptionType" => p.remote.as_ref().map(|v| v.1.clone()),
                    "rtcGetLocalAddress" => {
                        peer.selected.map(|_| peer.local.candidates[0].to_string())
                    }
                    _ => peer.selected.map(|s| s.to_string()),
                };
                if let Some(value) = value {
                    self.string(value)?
                } else {
                    Null
                }
            }
            "rtcAddRemoteCandidate" => {
                let Some(addr) = sdp::parse_candidate(&a) else {
                    return Ok(Int(-1));
                };
                let Some(remote) = &mut peer.remote else {
                    return Ok(Int(-3));
                };
                if !remote.candidates.contains(&addr) && remote.candidates.len() < 32 {
                    remote.candidates.push(addr);
                }
                Int(0)
            }
            "rtcGetSelectedCandidatePair" => {
                let Some(addr) = peer.selected else {
                    return Ok(Null);
                };
                let local = sdp::candidate(peer.local.candidates[0]);
                let args = [self.string(local)?, self.string(sdp::candidate(addr))?];
                self.rtc_object(
                    "CandidatePair",
                    "(Ljava/lang/String;Ljava/lang/String;)V",
                    &args,
                )?
            }
            "rtcGetRemoteMaxMessageSize" => Int(peer
                .remote
                .as_ref()
                .map_or(0, |r| r.max.min(i32::MAX as u32) as i32)),
            "rtcGetMaxDataChannelStream" => Int(65534),
            "rtcGetRtt" => Int(peer.rtt().map_or(-3, |t| t.as_millis() as i32)),
            "rtcGetCloseReason" => Int(p.closed),
            "rtcGetSctpStats" => {
                let Some(mut stats) = peer.stats() else {
                    return Ok(Null);
                };
                let rtt = peer.rtt().unwrap_or_default().as_millis() as i32;
                let mut fields = [Long(0); 14];
                fields[0] = Int(rtt);
                fields[1] = Int(runtime.settings[9]);
                fields[6] = Long(stats.get_num_t3timeouts() as i64);
                fields[10] = Long(stats.get_num_fast_retrans() as i64);
                let ty = "tel/schich/libdatachannel/SctpStats";
                self.invoke(
                    Member::new(
                        ty,
                        "create",
                        "(IIJJJJJJJJJJJJ)Ltel/schich/libdatachannel/SctpStats;",
                    ),
                    None,
                    &fields,
                    true,
                )?
            }
            "rtcCreateDataChannelEx" => self.create_rtc_channel(pc, args)?,
            "rtcDeletePeerConnection"
            | "rtcClosePeerConnection"
            | "rtcClosePeerConnectionAndWait"
            | "closeAsyncNative" => {
                if p.closed == 0 {
                    peer.close()?;
                    p.flush(&runtime.proxies)?;
                    p.closed = 1;
                }
                runtime.channels.retain(|_, c| c.peer != id);
                if name == "rtcDeletePeerConnection" || name == "closeAsyncNative" {
                    runtime.peers.remove(&pc);
                }
                if name == "closeAsyncNative" {
                    self.virtual_call(arg(args, 1)?, "nativeCloseCompleted", "()V", &[])?;
                }
                Int(0)
            }
            _ => return Err(Fault::missing(&m)),
        };
        Ok(result)
    }

    fn rtc_object(&mut self, name: &str, desc: &str, args: &[Value]) -> Result<Value> {
        let class = format!("tel/schich/libdatachannel/{name}");
        let obj = self.new_object(&class)?;
        self.invoke(Member::new(&class, "<init>", desc), Some(obj), args, true)?;
        Ok(obj)
    }
}

impl Entry {
    fn describe(&mut self, answer: bool) {
        let kind = if answer { "answer" } else { "offer" };
        self.local_type = Some(kind.into());
        self.notices.push_back(Notice::Number(
            "SignalingStateChange",
            if answer { 0 } else { 1 },
        ));
        self.notices.push_back(Notice::Pair(
            "LocalDescription",
            self.peer.description(),
            kind.into(),
        ));
        self.notices
            .push_back(Notice::Number("GatheringStateChange", 1));
        for &addr in &self.peer.local.candidates {
            self.notices.push_back(Notice::Pair(
                "LocalCandidate",
                sdp::candidate(addr),
                self.peer.local.mid.clone(),
            ));
        }
        self.notices
            .push_back(Notice::Number("GatheringStateChange", 2));
    }
}

impl Execution<'_> {
    fn create_rtc_channel(&mut self, pc: i32, args: &[Value]) -> Result<Value> {
        let lifetime = arg(args, 4)?.long()?;
        let retries = arg(args, 5)?.int()?;
        let (reliability, parameter) = if !arg(args, 3)?.truth() {
            (Reliability::Reliable, 0)
        } else if lifetime > 0 {
            (Reliability::Timed, lifetime as u32)
        } else {
            (Reliability::Rexmit, retries.max(0) as u32)
        };
        let config = Channel {
            label: self.text(arg(args, 1)?)?.into(),
            protocol: self.text(arg(args, 6)?).unwrap_or_default().into(),
            unordered: arg(args, 2)?.truth(),
            negotiated: arg(args, 7)?.truth(),
            reliability,
            parameter,
        };
        let runtime = &mut self.vm.network.rtc;
        let entry = runtime.peers.get_mut(&pc).unwrap();
        let used = |sid| {
            runtime
                .channels
                .values()
                .any(|c| c.peer == pc && c.stream == sid)
        };
        let stream = if arg(args, 9)?.truth() {
            let sid = arg(args, 8)?.int()?;
            if !(0..65535).contains(&sid) || used(sid as u16) {
                return Ok(Int(-1));
            }
            sid as u16
        } else {
            let parity = u16::from(!entry.peer.active());
            let Some(sid) = (parity..65535).step_by(2).find(|&sid| !used(sid)) else {
                return Ok(Int(-2));
            };
            sid
        };
        if entry.connected {
            entry.peer.open(stream, config.clone())?;
        } else if entry.auto_negotiate && entry.local_type.is_none() {
            entry.describe(entry.remote.is_some());
        }
        Ok(Int(runtime.channel(pc, stream, config)))
    }
    fn rtc_channel(&mut self, pc: i32, id: i32, name: &str, args: &[Value]) -> Result<Value> {
        let runtime = &mut self.vm.network.rtc;
        let c = runtime.channels.get_mut(&id).unwrap();
        let p = runtime.peers.get_mut(&pc).unwrap();
        let sid = c.stream;
        Ok(match name {
            "rtcGetDataChannelStream" => Int(sid.into()),
            "rtcGetDataChannelLabel" | "rtcGetDataChannelProtocol" => {
                let text = if name.ends_with("Label") {
                    c.config.label.clone()
                } else {
                    c.config.protocol.clone()
                };
                self.string(text)?
            }
            "rtcGetDataChannelReliability" => {
                let conf = &c.config;
                let args = [
                    conf.unordered.into(),
                    (conf.reliability != Reliability::Reliable).into(),
                    Long(if conf.reliability == Reliability::Timed {
                        conf.parameter as i64
                    } else {
                        0
                    }),
                    Int(if conf.reliability == Reliability::Rexmit {
                        conf.parameter as i32
                    } else {
                        0
                    }),
                ];
                self.rtc_object("DataChannelReliability", "(ZZJI)V", &args)?
            }
            "rtcIsClosed" => c.closed.into(),
            "rtcIsOpen" => c.open.into(),
            "rtcGetAvailableAmount" => Int(c.available as i32),
            "rtcGetBufferedAmount" => Int(p.peer.buffered(sid).unwrap_or_default() as i32),
            "rtcMaxMessageSize" => Int(p
                .peer
                .remote
                .as_ref()
                .map_or(p.peer.local.max, |r| r.max.min(i32::MAX as u32))
                as i32),
            "rtcSetBufferedAmountLowThreshold" => {
                let n = arg(args, 1)?.int()?;
                if n < 0 {
                    return Ok(Int(-1));
                }
                p.peer.threshold(sid, n as usize)?;
                Int(0)
            }
            "rtcClose" | "rtcDeleteDataChannel" => {
                if c.open && p.closed == 0 {
                    p.peer.close_stream(sid)?;
                }
                c.open = false;
                c.closed = true;
                if name == "rtcDeleteDataChannel" {
                    runtime.channels.remove(&id);
                }
                Int(0)
            }
            "rtcReceiveMessage" => {
                let Some(data) = c.messages.pop_front() else {
                    return Ok(Null);
                };
                c.available -= data.len();
                self.rtc_buffer(data)?
            }
            "rtcSendMessage" | "rtcReceiveMessageInto" => {
                let buffer = arg(args, 1)?;
                let size = arg(args, 3)?.int()?;
                let offset = arg(args, 2)?.int()?;
                if offset < 0 {
                    return Ok(Int(-1));
                }
                let array = self.field(buffer, "array");
                let base = self
                    .field(buffer, "offset")
                    .int()
                    .unwrap_or_default()
                    .max(0) as usize;
                let start = base + offset as usize;
                let capacity = self.field(buffer, "capacity").int()?.max(0) as usize;
                if offset as usize + size.max(0) as usize > capacity {
                    return Ok(Int(-1));
                }
                if name == "rtcSendMessage" {
                    let Some(data) = self.bytes(array)?.get(start..base + capacity) else {
                        return Ok(Int(-1));
                    };
                    let data = if size < 0 {
                        data.split(|&v| v == 0).next().unwrap_or(&[])
                    } else {
                        &data[..size as usize]
                    };
                    let bytes = data.to_vec();
                    let p = self.vm.network.rtc.peers.get_mut(&pc).unwrap();
                    p.peer.send(sid, size < 0, &bytes)?;
                    Int(0)
                } else {
                    if self.field(buffer, "readonly").truth() {
                        return Ok(Int(-1));
                    }
                    let c = self.vm.network.rtc.channels.get_mut(&id).unwrap();
                    let Some(data) = c.messages.front() else {
                        return Ok(Int(-3));
                    };
                    if size < 0 || data.len() > size as usize {
                        return Ok(Int(-4));
                    }
                    let data = c.messages.pop_front().unwrap();
                    c.available -= data.len();
                    let Data::Bytes(dest) = &mut self.object_mut(array)?.data else {
                        return Ok(Int(-1));
                    };
                    let Some(dest) = dest.get_mut(start..start + data.len()) else {
                        return Ok(Int(-1));
                    };
                    dest.copy_from_slice(&data);
                    Int(data.len() as i32)
                }
            }
            _ => {
                return Err(Fault::invalid(format!(
                    "unknown data channel operation {name}"
                )));
            }
        })
    }
}
