use calcite_webrtc::{Channel, Event, Peer, Reliability, identity, stun::Binding};
use std::{
    io::{Error, ErrorKind, Result},
    net::{Ipv4Addr, UdpSocket},
    time::{Duration, Instant},
};

struct Link {
    socket: UdpSocket,
    peer: Peer,
}

impl Link {
    fn new() -> Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        let mut peer = Peer::new(socket.local_addr()?, identity()?, 262144)?;
        peer.loopback_only = true;
        Ok(Self { socket, peer })
    }
    fn pump(&mut self) -> Result<()> {
        let mut packet = [0u8; 65535];
        for _ in 0..256 {
            match self.socket.recv_from(&mut packet) {
                Ok((n, from)) => {
                    self.peer.input(from, &packet[..n], Instant::now())?;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        self.peer.poll(Instant::now())?;
        self.peer.flush(&self.socket)
    }
    fn open(&mut self) -> Result<u16> {
        let id = u16::from(!self.peer.active());
        self.peer.open(id, reliable())?;
        self.peer.open(id + 2, unreliable())?;
        Ok(id)
    }
}

fn reliable() -> Channel {
    Channel {
        label: "ReliableDataChannel".into(),
        ..Default::default()
    }
}
fn unreliable() -> Channel {
    Channel {
        label: "UnreliableDataChannel".into(),
        unordered: true,
        reliability: Reliability::Rexmit,
        ..Default::default()
    }
}

pub fn fixture() -> Result<()> {
    let vector = "000100582112a442b7e7a701bc34d686fa87dfae802200105354554e207465737420636c69656e74002400046e0001ff80290008932ff9b151263b36000600096576746a3a68367659202020000800149aeaa70cbfd8cb56781ef2b5b2d3f249c1b571a280280004e57a3bcf";
    let bytes = (0..vector.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&vector[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let binding =
        Binding::parse(&bytes).ok_or_else(|| Error::other("RFC 5769 STUN fingerprint"))?;
    if !binding.authentic("VOkJxbRl1RmTxUk/WvJxBt") || binding.authentic("invalid") {
        return Err(Error::other("RFC 5769 STUN integrity"));
    }
    let mut client = Link::new()?;
    let mut server = Link::new()?;
    server
        .peer
        .remote_description(&client.peer.description(), true)?;
    client
        .peer
        .remote_description(&server.peer.description(), false)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let payload = (0..32768).map(|v| v as u8).collect::<Vec<_>>();
    let mut received = 0;
    let mut channels = 0;
    while Instant::now() < deadline {
        client.pump()?;
        server.pump()?;
        while let Some(event) = client.peer.event() {
            match event {
                Event::Connected => {
                    client.open()?;
                }
                Event::Open(1) => {
                    client.peer.send(1, false, &payload)?;
                    client.peer.send(1, true, b"")?;
                }
                Event::Open(3) => client.peer.send(3, false, b"unreliable")?,
                Event::Message(1, false, bytes) if bytes == payload => received |= 1,
                Event::Message(1, true, bytes) if bytes.is_empty() => received |= 2,
                Event::Message(3, false, bytes) if bytes == b"unreliable" => received |= 4,
                _ => {}
            }
        }
        while let Some(event) = server.peer.event() {
            match event {
                Event::Channel(1, c) if c == reliable() => channels |= 1,
                Event::Channel(3, c) if c == unreliable() => channels |= 2,
                Event::Message(id, text, data) => server.peer.send(id, text, &data)?,
                _ => {}
            }
        }
        if received == 7 && channels == 3 {
            client.peer.close()?;
            client.peer.flush(&client.socket)?;
            println!(
                "WebRTC passed RFC 5769, UDP ICE, DTLS, SCTP, both NetherNet channels and 32768-byte echo"
            );
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err(Error::other(format!(
        "WebRTC timed out, ICE {:?}/{:?}, channels {channels}, messages {received}",
        client.peer.selected, server.peer.selected
    )))
}

pub struct Connection {
    link: Link,
    reliable: u16,
    assembly: [(Option<u8>, Vec<u8>); 2],
}

impl Connection {
    pub fn connect(
        port: u16,
        name: &str,
        key: &p384::SecretKey,
        expected_udp: u16,
    ) -> Result<Self> {
        let mut link = Link::new()?;
        let base = format!("http://127.0.0.1:{port}/v1/join");
        let query = "?version=1.26.70&protocol=2259&platform=7";
        let http = calcite_http::direct(Duration::from_secs(20));
        {
            let mut reply = http
                .get(format!("{base}{query}"))
                .call()
                .map_err(Error::other)?;
            if reply.status() != 200 {
                return Err(Error::other(format!(
                    "NetherNet probe returned {}",
                    reply.status()
                )));
            }
            let body = reply.body_mut().read_to_vec().map_err(Error::other)?;
            let pong: serde_json::Value = serde_json::from_slice(&body)?;
            if pong["protocol"] != 2259 {
                return Err(Error::other(format!("NetherNet probe returned {pong}")));
            }
        }
        let id = getrandom::u64().map_err(Error::other)?;
        let offer = super::bedrock::crypto::offer(key, &link.peer.description(), name)?;
        let mut response = http
            .post(format!("{base}/{id}{query}"))
            .header("Content-Type", "application/sdp")
            .header("Accept", "application/sdp")
            .send(offer.as_str())
            .map_err(Error::other)?;
        if response.status() != 200 {
            return Err(Error::other(format!(
                "NetherNet SDP POST returned {}",
                response.status()
            )));
        }
        let answer = response.body_mut().read_to_string().map_err(Error::other)?;
        super::bedrock::crypto::verify_answer(&answer)?;
        link.peer.remote_description(&answer, false)?;
        let mut first = None;
        let mut opened = 0;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            link.pump()?;
            while let Some(event) = link.peer.event() {
                match event {
                    Event::Connected => first = Some(link.open()?),
                    Event::Open(id) if Some(id) == first => opened |= 1,
                    Event::Open(id) if Some(id) == first.map(|i| i + 2) => opened |= 2,
                    Event::Disconnected => {
                        return Err(Error::other("peer disconnected during DCEP"));
                    }
                    _ => {}
                }
                if opened == 3 {
                    let selected = link
                        .peer
                        .selected
                        .ok_or_else(|| Error::other("no selected ICE candidate"))?;
                    if selected.port() != expected_udp || !selected.ip().is_loopback() {
                        return Err(Error::other(format!("unexpected ICE endpoint {selected}")));
                    }
                    println!(
                        "NetherNet HTTP {port}, signed SDP, ICE {selected}, DTLS, SCTP, ReliableDataChannel and UnreliableDataChannel"
                    );
                    return Ok(Self {
                        link,
                        reliable: first.unwrap(),
                        assembly: Default::default(),
                    });
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Err(Error::other(format!(
            "NetherNet DCEP timed out, ICE {:?}, streams {opened}",
            link.peer.selected
        )))
    }

    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        let size = self.link.peer.remote.as_ref().map_or(0, |r| r.max as usize);
        let size = match size {
            0 => 9999,
            1 => return Err(Error::other("invalid NetherNet message size")),
            n => (n - 1).min(9999),
        };
        let parts = data.chunks(size);
        let count = parts.len();
        if !(1..=256).contains(&count) {
            return Err(Error::other("invalid NetherNet frame size"));
        }
        for (i, part) in parts.enumerate() {
            let mut message = vec![(count - i - 1) as u8];
            message.extend(part);
            self.link.peer.send(self.reliable, false, &message)?;
        }
        self.link.pump()
    }

    pub fn receive(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>> {
        loop {
            self.link.pump()?;
            while let Some(event) = self.link.peer.event() {
                match event {
                    Event::Message(id, false, bytes) => {
                        let (&remaining, part) = bytes
                            .split_first()
                            .ok_or_else(|| Error::other("empty NetherNet segment"))?;
                        let (next, data) = &mut self.assembly[usize::from(id != self.reliable)];
                        if next.is_some_and(|n| n != remaining) || data.len() + part.len() > 2559744
                        {
                            return Err(Error::other("invalid NetherNet segment"));
                        }
                        data.extend(part);
                        *next = remaining.checked_sub(1);
                        if remaining == 0 {
                            return Ok(Some(std::mem::take(data)));
                        }
                    }
                    Event::Closed(_) | Event::Disconnected => {
                        return Err(ErrorKind::ConnectionAborted.into());
                    }
                    _ => {}
                }
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn close(&mut self) -> Result<()> {
        self.link.peer.close()?;
        self.link.peer.flush(&self.link.socket)
    }
}
