use super::*;
use crate::{Plugins, Server};
use calcite_webrtc::Event;
use std::time::Instant;

pub(super) enum Notice {
    Number(&'static str, i32),
    Pair(&'static str, String, String),
    Wire(Event),
    Failure(String),
}

impl Runtime {
    pub(in crate::java::network) fn roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.listeners.values().map(|l| l.java));
        roots.extend(self.peers.values().map(|p| p.listener));
    }
    pub(in crate::java::network) fn remove(&mut self, owner: usize) {
        self.dispatch_delay.remove(&owner);
        self.certificates.remove(&owner);
        self.listeners.retain(|_, l| l.owner != owner);
        self.monitors.retain(|_, m| m.owner != owner);
        self.proxies.retain(|(o, _), _| *o != owner);
        self.peers.retain(|_, p| p.owner != owner);
        self.channels
            .retain(|_, c| self.peers.contains_key(&c.peer));
    }
    pub(super) fn next_id(&mut self) -> i32 {
        self.last = self.last.checked_add(1).unwrap_or(1);
        self.last
    }
    pub(super) fn channel(&mut self, peer: i32, stream: u16, config: Channel) -> i32 {
        let id = self.next_id();
        self.channels.insert(
            id,
            DataChannel {
                peer,
                stream,
                config,
                callbacks: Default::default(),
                open: false,
                closed: false,
                messages: Default::default(),
                available: 0,
            },
        );
        id
    }
    fn poll(&mut self) {
        let now = Instant::now();
        let mut ports = HashMap::new();
        for (&id, p) in &self.peers {
            if p.closed == 0 && p.local_type.is_some() && p.admission.is_none() {
                ports
                    .entry((p.owner, Arc::as_ptr(&p.socket)))
                    .or_insert_with(|| (p.socket.clone(), Vec::new(), Vec::new(), None))
                    .1
                    .push(id);
            }
        }
        for (&id, m) in &mut self.monitors {
            m.poll(now);
            ports
                .entry((m.owner, Arc::as_ptr(&m.socket)))
                .or_insert_with(|| (m.socket.clone(), Vec::new(), Vec::new(), None))
                .2
                .push(id);
        }
        for (&id, l) in &self.listeners {
            ports
                .entry((l.owner, Arc::as_ptr(&l.socket)))
                .or_insert_with(|| (l.socket.clone(), Vec::new(), Vec::new(), None))
                .3 = Some(id);
        }
        let mut buffer = [0; 65535];
        for ((owner, _), (socket, ids, monitors, listener)) in ports {
            let Ok(local) = socket.local_addr() else {
                continue;
            };
            'packet: for _ in 0..512 {
                let Ok((n, from)) = socket.recv_from(&mut buffer) else {
                    break;
                };
                let bytes = &buffer[..n];
                for id in &monitors {
                    if self
                        .monitors
                        .get_mut(id)
                        .is_some_and(|m| m.input(from, bytes, now))
                    {
                        continue 'packet;
                    }
                }
                let (from, bytes) = if let Some(proxy) = self.proxies.get_mut(&(owner, local)) {
                    let Some(packet) = proxy.input(from, bytes, now) else {
                        continue;
                    };
                    packet
                } else {
                    (from, bytes)
                };
                for id in &ids {
                    let Some(p) = self.peers.get_mut(id) else {
                        continue;
                    };
                    match p.peer.input(from, bytes, now) {
                        Ok(false) => continue,
                        Ok(true) => continue 'packet,
                        Err(e) => {
                            p.fail(e);
                            continue 'packet;
                        }
                    }
                }
                if let Some(l) = listener.and_then(|l| self.listeners.get_mut(&l)) {
                    l.input(from, bytes, now);
                }
            }
            for id in ids {
                let Some(p) = self.peers.get_mut(&id) else {
                    continue;
                };
                if p.closed != 0 {
                    continue;
                }
                if let Err(e) = p.peer.poll(now).and_then(|_| p.flush(&self.proxies)) {
                    p.fail(e);
                }
                while let Some(event) = p.peer.event() {
                    p.notices.push_back(Notice::Wire(event));
                }
            }
        }
    }
}

impl Entry {
    pub(super) fn flush(
        &mut self,
        proxies: &HashMap<(usize, SocketAddr), proxy::Proxy>,
    ) -> std::io::Result<()> {
        let Some(proxy) = proxies.get(&(self.owner, self.socket.local_addr()?)) else {
            return self.peer.flush(&self.socket);
        };
        self.peer.flush_with(|addr, bytes| match proxy.relay(addr) {
            Some(relay) => self.socket.send_to(bytes, relay),
            None => Ok(0),
        })
    }
    fn fail(&mut self, error: std::io::Error) {
        self.closed = 6;
        self.notices.push_back(Notice::Failure(error.to_string()));
    }
}

impl Plugins {
    pub(crate) fn poll_webrtc(&mut self, server: &mut dyn Server) {
        let rtc = &mut self.network.rtc;
        if rtc.peers.is_empty() && rtc.monitors.is_empty() && rtc.listeners.is_empty() {
            return;
        }
        rtc.poll();
        let now = Instant::now();
        let mut incoming = Vec::new();
        for (&id, listener) in &mut rtc.listeners {
            for request in listener.pending(now) {
                incoming.push((listener.owner, id, request));
            }
        }
        for (owner, id, request) in incoming {
            self.attempt(Some(server), owner, "ICE admission", |exec| {
                exec.mux_dispatch(id, request)
            });
        }
        let rtc = &mut self.network.rtc;
        rtc.peers.retain(|_, peer| {
            peer.admission.is_none_or(|(id, request)| {
                rtc.listeners.get(&id).is_some_and(|l| l.waiting(request))
            })
        });
        rtc.channels.retain(|_, c| rtc.peers.contains_key(&c.peer));
        let mut ready = Vec::new();
        for (&id, peer) in &mut rtc.peers {
            if peer.admission.is_some() || peer.notices.is_empty() {
                continue;
            }
            let delay = rtc
                .dispatch_delay
                .get(&peer.owner)
                .copied()
                .unwrap_or_default();
            if *peer.dispatch_at.get_or_insert(now + delay) <= now {
                peer.dispatch_at = None;
                ready.push((id, peer.owner));
            }
        }
        for (id, owner) in ready {
            for _ in 0..512 {
                if self.tick_budget_exhausted() {
                    break;
                }
                let Some(notice) = self
                    .network
                    .rtc
                    .peers
                    .get_mut(&id)
                    .and_then(|p| p.notices.pop_front())
                else {
                    break;
                };
                if self
                    .attempt(Some(server), owner, "WebRTC callback", |exec| {
                        exec.rtc_notice(id, notice)
                    })
                    .is_none()
                {
                    break;
                }
            }
        }
    }
}

impl Execution<'_> {
    fn notify_peer(&mut self, id: i32, name: &str, desc: &str, args: &[Value]) -> Result<()> {
        if let Some(p) = self.vm.network.rtc.peers.get(&id)
            && p.listener != Null
            && p.callbacks.contains(name)
        {
            self.virtual_call(p.listener, &format!("on{name}"), desc, args)?;
        }
        Ok(())
    }
    fn notify_channel(&mut self, id: i32, name: &str, desc: &str, args: &[Value]) -> Result<()> {
        if let Some(c) = self.vm.network.rtc.channels.get(&id)
            && c.callbacks.contains(name)
            && let Some(p) = self.vm.network.rtc.peers.get(&c.peer)
            && p.listener != Null
        {
            let method = match name {
                "Message" if desc.contains("String") => "TextMessage",
                "Message" => "BinaryMessage",
                _ => name,
            };
            self.virtual_call(p.listener, &format!("onChannel{method}"), desc, args)?;
        }
        Ok(())
    }
    pub(super) fn rtc_buffer(&mut self, data: Vec<u8>) -> Result<Value> {
        let n = data.len() as i32;
        let array = self.allocate("[B", Data::Bytes(data))?;
        let buffer = self.new_buffer("java/nio/ByteBuffer", array, 0, n, n)?;
        self.put(buffer, "direct", true.into())?;
        Ok(buffer)
    }
    fn rtc_notice(&mut self, id: i32, notice: Notice) -> Result<()> {
        let stream = |runtime: &Runtime, sid| {
            runtime
                .channels
                .iter()
                .find(|(_, c)| c.peer == id && c.stream == sid)
                .map(|(&id, _)| id)
        };
        let event = match notice {
            Notice::Number(name, n) => return self.notify_peer(id, name, "(I)V", &[Int(n)]),
            Notice::Pair(name, a, b) => {
                let args = [self.string(a)?, self.string(b)?];
                return self.notify_peer(
                    id,
                    name,
                    "(Ljava/lang/String;Ljava/lang/String;)V",
                    &args,
                );
            }
            Notice::Failure(error) => {
                let channels = self
                    .vm
                    .network
                    .rtc
                    .channels
                    .iter()
                    .filter_map(|(&h, c)| (c.peer == id).then_some(h))
                    .collect::<Vec<_>>();
                for handle in channels {
                    let error = self.string(&error)?;
                    self.notify_channel(
                        handle,
                        "Error",
                        "(ILjava/lang/String;)V",
                        &[Int(handle), error],
                    )?;
                }
                self.notify_peer(id, "IceStateChange", "(I)V", &[Int(4)])?;
                return self.notify_peer(id, "StateChange", "(I)V", &[Int(4)]);
            }
            Notice::Wire(event) => event,
        };
        match event {
            Event::Ice(addr) => {
                let local = self.vm.network.rtc.peers[&id].peer.local.candidates[0];
                self.rtc_notice(
                    id,
                    Notice::Pair(
                        "SelectedCandidatePairChange",
                        sdp::candidate(local),
                        sdp::candidate(addr),
                    ),
                )?;
                self.notify_peer(id, "IceStateChange", "(I)V", &[Int(2)])?;
                self.notify_peer(id, "IceStateChange", "(I)V", &[Int(3)])?;
            }
            Event::Connected => {
                let runtime = &mut self.vm.network.rtc;
                let Some(p) = runtime.peers.get_mut(&id) else {
                    return Ok(());
                };
                p.connected = true;
                for c in runtime
                    .channels
                    .values()
                    .filter(|c| c.peer == id && !c.closed)
                {
                    p.peer.open(c.stream, c.config.clone())?;
                }
                self.notify_peer(id, "StateChange", "(I)V", &[Int(2)])?;
            }
            Event::Channel(sid, config) => {
                if stream(&self.vm.network.rtc, sid).is_none() {
                    let handle = self.vm.network.rtc.channel(id, sid, config);
                    self.notify_peer(id, "DataChannel", "(I)V", &[Int(handle)])?;
                }
            }
            Event::Open(sid) | Event::Closed(sid) | Event::Low(sid) => {
                let runtime = &mut self.vm.network.rtc;
                let Some(handle) = stream(runtime, sid) else {
                    return Ok(());
                };
                let Some(c) = runtime.channels.get_mut(&handle) else {
                    return Ok(());
                };
                let name = match event {
                    Event::Open(_) => {
                        c.open = true;
                        "Open"
                    }
                    Event::Closed(_) if c.closed => return Ok(()),
                    Event::Closed(_) => {
                        c.open = false;
                        c.closed = true;
                        "Closed"
                    }
                    _ => "BufferedAmountLow",
                };
                self.notify_channel(handle, name, "(I)V", &[Int(handle)])?;
            }
            Event::Message(sid, text, bytes) => {
                let runtime = &mut self.vm.network.rtc;
                let Some(handle) = stream(runtime, sid) else {
                    return Ok(());
                };
                let Some(c) = runtime.channels.get_mut(&handle) else {
                    return Ok(());
                };
                if c.callbacks.contains("Message") {
                    let (desc, value) = if text {
                        (
                            "(ILjava/lang/String;)V",
                            self.string(String::from_utf8_lossy(&bytes))?,
                        )
                    } else {
                        ("(ILjava/nio/ByteBuffer;)V", self.rtc_buffer(bytes)?)
                    };
                    self.notify_channel(handle, "Message", desc, &[Int(handle), value])?;
                } else {
                    if c.available + bytes.len() > 16 << 20 || c.messages.len() >= 4096 {
                        return Err(Fault::new(
                            "java/io/IOException",
                            "data channel receive queue full",
                        ));
                    }
                    c.available += bytes.len();
                    c.messages.push_back(bytes);
                    self.notify_channel(handle, "Available", "(I)V", &[Int(handle)])?;
                }
            }
            Event::Disconnected => {
                let Some(peer) = self.vm.network.rtc.peers.get_mut(&id) else {
                    return Ok(());
                };
                if peer.closed != 0 {
                    return Ok(());
                }
                peer.closed = 2;
                let mut closed = Vec::new();
                for (&handle, c) in &mut self.vm.network.rtc.channels {
                    if c.peer == id && !c.closed {
                        c.open = false;
                        c.closed = true;
                        closed.push(handle);
                    }
                }
                for handle in closed {
                    self.notify_channel(handle, "Closed", "(I)V", &[Int(handle)])?;
                }
                self.notify_peer(id, "IceStateChange", "(I)V", &[Int(6)])?;
                self.notify_peer(id, "StateChange", "(I)V", &[Int(5)])?;
            }
        }
        Ok(())
    }
}
