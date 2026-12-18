pub use sctp_proto::ReliabilityType as Reliability;
use sctp_proto::{
    Association, AssociationHandle, ClientConfig, DatagramEvent, Endpoint, Event as SctpEvent,
    Payload, PayloadProtocolIdentifier as Ppi, ServerConfig, Stream, StreamEvent, TransportConfig,
};
use std::{
    collections::{HashMap, VecDeque},
    io::{Error, Result},
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Channel {
    pub label: String,
    pub protocol: String,
    pub unordered: bool,
    pub reliability: Reliability,
    pub parameter: u32,
    pub negotiated: bool,
}

impl Channel {
    fn open(&self) -> Result<Vec<u8>> {
        let mut data = vec![
            3,
            self.reliability as u8 | if self.unordered { 128 } else { 0 },
            1,
            0,
        ];
        data.extend(self.parameter.to_be_bytes());
        for field in [&self.label, &self.protocol] {
            data.extend(
                u16::try_from(field.len())
                    .map_err(Error::other)?
                    .to_be_bytes(),
            );
        }
        data.extend(self.label.as_bytes());
        data.extend(self.protocol.as_bytes());
        Ok(data)
    }
    fn parse(data: &[u8]) -> Result<Self> {
        let bad = || Error::other("invalid DCEP OPEN");
        if data.len() < 12 || data[0] != 3 {
            return Err(bad());
        }
        let reliability = match data[1] & 127 {
            0 => Reliability::Reliable,
            1 => Reliability::Rexmit,
            2 => Reliability::Timed,
            _ => return Err(bad()),
        };
        let parameter = u32::from_be_bytes(data[4..8].try_into().map_err(|_| bad())?);
        let split = 12 + u16::from_be_bytes([data[8], data[9]]) as usize;
        if split + u16::from_be_bytes([data[10], data[11]]) as usize != data.len() {
            return Err(bad());
        }
        Ok(Self {
            unordered: data[1] & 128 != 0,
            reliability,
            parameter,
            negotiated: false,
            label: std::str::from_utf8(&data[12..split])
                .map_err(Error::other)?
                .to_owned(),
            protocol: std::str::from_utf8(&data[split..])
                .map_err(Error::other)?
                .to_owned(),
        })
    }
    fn configure(&self, stream: &mut Stream<'_>) -> Result<()> {
        stream
            .set_reliability_params(self.unordered, self.reliability, self.parameter)
            .map_err(Error::other)
    }
}

#[derive(Debug)]
pub enum Event {
    Ice(SocketAddr),
    Connected,
    Channel(u16, Channel),
    Open(u16),
    Message(u16, bool, Vec<u8>),
    Low(u16),
    Closed(u16),
    Disconnected,
}

pub(crate) struct Channels {
    endpoint: Endpoint,
    association: Option<(AssociationHandle, Association)>,
    active: bool,
    waiting: HashMap<u16, Channel>,
    pub events: VecDeque<Event>,
    pub connected: bool,
    pub packets: VecDeque<Vec<u8>>,
}

impl Channels {
    pub fn new(
        active: bool,
        remote: SocketAddr,
        now: Instant,
        transport: TransportConfig,
    ) -> Result<Self> {
        let mut server = ServerConfig::default();
        server.transport = Arc::new(transport);
        let mut client = ClientConfig::default();
        client.transport = server.transport.clone();
        let mut endpoint = Endpoint::new(Default::default(), Some(Arc::new(server)));
        let association = if active {
            endpoint.reject_new_associations();
            Some(
                endpoint
                    .connect(now, client, remote)
                    .map_err(Error::other)?,
            )
        } else {
            None
        };
        Ok(Self {
            endpoint,
            association,
            active,
            waiting: HashMap::new(),
            events: VecDeque::new(),
            connected: false,
            packets: VecDeque::new(),
        })
    }
    pub fn input(&mut self, now: Instant, remote: SocketAddr, data: &[u8]) {
        if let Some((id, event)) =
            self.endpoint
                .handle(now, remote, None, None, data.to_vec().into())
        {
            match event {
                DatagramEvent::NewAssociation(a) if self.association.is_none() => {
                    self.endpoint.reject_new_associations();
                    self.association = Some((id, a))
                }
                DatagramEvent::AssociationEvent(e) => {
                    if let Some((handle, a)) = &mut self.association
                        && *handle == id
                    {
                        a.handle_event(e)
                    }
                }
                _ => {}
            }
        }
    }
    pub fn stream(&mut self, id: u16) -> Result<Stream<'_>> {
        self.association
            .as_mut()
            .ok_or_else(|| Error::other("no SCTP association"))?
            .1
            .stream(id)
            .map_err(Error::other)
    }
    pub fn open(&mut self, id: u16, channel: Channel) -> Result<()> {
        if id == u16::MAX || !channel.negotiated && (id % 2 == 0) != self.active {
            return Err(Error::other("invalid stream id for DTLS role"));
        }
        let mut stream = self
            .association
            .as_mut()
            .ok_or_else(|| Error::other("no SCTP association"))?
            .1
            .open_stream(id, Ppi::Binary)
            .map_err(Error::other)?;
        if channel.negotiated {
            channel.configure(&mut stream)?;
            self.events.push_back(Event::Open(id));
        } else {
            stream
                .write_with_ppi(&channel.open()?, Ppi::Dcep)
                .map_err(Error::other)?;
            self.waiting.insert(id, channel);
        }
        Ok(())
    }
    pub fn send(&mut self, id: u16, text: bool, bytes: &[u8]) -> Result<()> {
        let ppi = match (text, bytes.is_empty()) {
            (true, false) => Ppi::String,
            (false, false) => Ppi::Binary,
            (true, true) => Ppi::StringEmpty,
            (false, true) => Ppi::BinaryEmpty,
        };
        self.stream(id)?
            .write_with_ppi(if bytes.is_empty() { &[0] } else { bytes }, ppi)
            .map_err(Error::other)?;
        Ok(())
    }
    fn read(&mut self, id: u16) -> Result<()> {
        while let Some(chunks) = self.stream(id)?.read_sctp().map_err(Error::other)? {
            let mut bytes = vec![0; chunks.len()];
            chunks.read(&mut bytes).map_err(Error::other)?;
            match chunks.ppi {
                Ppi::Dcep => {
                    if bytes == [2] {
                        let Some(channel) = self.waiting.remove(&id) else {
                            continue;
                        };
                        channel.configure(&mut self.stream(id)?)?;
                    } else {
                        if (id % 2 == 0) == self.active || id == u16::MAX {
                            return Err(Error::other("DCEP stream parity mismatch"));
                        }
                        let channel = Channel::parse(&bytes)?;
                        let mut stream = self.stream(id)?;
                        stream
                            .write_with_ppi(&[2], Ppi::Dcep)
                            .map_err(Error::other)?;
                        channel.configure(&mut stream)?;
                        self.events.push_back(Event::Channel(id, channel));
                    }
                    self.events.push_back(Event::Open(id));
                }
                Ppi::String | Ppi::Binary | Ppi::StringEmpty | Ppi::BinaryEmpty => {
                    if matches!(chunks.ppi, Ppi::StringEmpty | Ppi::BinaryEmpty) {
                        bytes.clear();
                    }
                    let text = matches!(chunks.ppi, Ppi::String | Ppi::StringEmpty);
                    if text {
                        std::str::from_utf8(&bytes).map_err(Error::other)?;
                    }
                    self.events.push_back(Event::Message(id, text, bytes));
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn rtt(&self) -> Option<Duration> {
        self.association.as_ref().map(|(_, a)| a.rtt())
    }
    pub fn stats(&self) -> Option<sctp_proto::AssociationStats> {
        self.association.as_ref().map(|(_, a)| a.stats())
    }
    pub fn shutdown(&mut self) {
        if let Some((_, a)) = &mut self.association {
            let _ = a.shutdown();
        }
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if let Some((_, a)) = &mut self.association
            && a.poll_timeout().is_some_and(|t| t <= now)
        {
            a.handle_timeout(now);
        }
        while let Some(event) = self.association.as_mut().and_then(|(_, a)| a.poll()) {
            match event {
                SctpEvent::Connected => {
                    self.connected = true;
                    self.events.push_back(Event::Connected);
                }
                SctpEvent::AssociationLost { .. } => {
                    self.connected = false;
                    self.events.push_back(Event::Disconnected);
                }
                SctpEvent::HandshakeFailed { reason } => {
                    return Err(Error::other(format!("SCTP handshake failed: {reason:?}")));
                }
                SctpEvent::Stream(StreamEvent::Readable { id }) => self.read(id)?,
                SctpEvent::Stream(StreamEvent::Opened { .. }) => {
                    if let Some((_, a)) = &mut self.association {
                        a.accept_stream();
                    }
                }
                SctpEvent::Stream(StreamEvent::BufferedAmountLow { id }) => {
                    self.events.push_back(Event::Low(id))
                }
                SctpEvent::Stream(
                    StreamEvent::Finished { id }
                    | StreamEvent::Stopped { id, .. }
                    | StreamEvent::ResetComplete { id },
                ) => self.events.push_back(Event::Closed(id)),
                _ => {}
            }
        }
        if let Some((handle, a)) = &mut self.association {
            while let Some(e) = a.poll_endpoint_event() {
                if let Some(e) = self.endpoint.handle_event(*handle, e) {
                    a.handle_event(e);
                }
            }
            while let Some(tx) = a.poll_transmit(now) {
                if let Payload::RawEncode(packets) = tx.payload {
                    self.packets.extend(packets.into_iter().map(|b| b.to_vec()));
                }
            }
        }
        while let Some(tx) = self.endpoint.poll_transmit() {
            if let Payload::RawEncode(packets) = tx.payload {
                self.packets.extend(packets.into_iter().map(|b| b.to_vec()));
            }
        }
        Ok(())
    }
}
