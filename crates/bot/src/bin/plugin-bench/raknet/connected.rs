use super::MAGIC;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::{self, Error, ErrorKind, Result};
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "malformed RakNet packet")
}

pub fn take<'a>(data: &mut &'a [u8], size: usize) -> Result<&'a [u8]> {
    data.split_off(..size).ok_or_else(invalid)
}

pub fn read<const N: usize>(data: &mut &[u8]) -> Result<[u8; N]> {
    take(data, N)?.try_into().map_err(|_| invalid())
}

fn triad(data: &mut &[u8]) -> Result<u32> {
    let [a, b, c] = read(data)?;
    Ok(u32::from_le_bytes([a, b, c, 0]))
}

fn put(out: &mut Vec<u8>, n: u32) {
    out.extend(&n.to_le_bytes()[..3]);
}

fn address(out: &mut Vec<u8>, ip: Ipv4Addr, port: u16) {
    out.push(4);
    out.extend(ip.octets().map(|n| !n));
    out.extend(port.to_be_bytes());
}

fn time() -> [u8; 8] {
    (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64)
        .to_be_bytes()
}

fn offline(socket: &UdpSocket, request: &[u8]) -> Result<Vec<u8>> {
    socket.send(request)?;
    let mut reply = [0; 2048];
    let size = socket
        .recv(&mut reply)
        .map_err(|e| Error::new(e.kind(), format!("RakNet reply to {:#x}: {e}", request[0])))?;
    if size < 25 || reply[0] != request[0] + 1 || reply[1..17] != MAGIC {
        return Err(Error::other(format!(
            "unexpected RakNet reply {:#x} to {:#x}",
            reply[0], request[0]
        )));
    }
    Ok(reply[17..size].to_vec())
}

#[derive(Default)]
struct Frames {
    received: BTreeSet<u32>,
    reliable_floor: u32,
    fragments: HashMap<(u16, Option<u32>), Vec<Option<Vec<u8>>>>,
    ordered: BTreeMap<u32, Vec<u8>>,
    next: u32,
    ready: VecDeque<Vec<u8>>,
}

impl Frames {
    fn insert(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let [flags] = read(&mut data)?;
            let length = usize::from(u16::from_be_bytes(read(&mut data)?)).div_ceil(8);
            let mode = flags >> 5;
            let reliable = matches!(mode, 2..=4 | 6 | 7)
                .then(|| triad(&mut data))
                .transpose()?;
            if matches!(mode, 1 | 4) {
                triad(&mut data)?;
            }
            let order = if matches!(mode, 1 | 3 | 4 | 7) {
                let order = triad(&mut data)?;
                if read::<1>(&mut data)? != [0] {
                    return Err(invalid());
                }
                Some(order)
            } else {
                None
            };
            let split = if flags & 16 != 0 {
                let count = u32::from_be_bytes(read(&mut data)?) as usize;
                let id = u16::from_be_bytes(read(&mut data)?);
                let index = u32::from_be_bytes(read(&mut data)?) as usize;
                if count > 16384 || index >= count {
                    return Err(invalid());
                }
                Some((count, id, index))
            } else {
                None
            };
            let body = take(&mut data, length)?;
            if let Some(index) = reliable {
                if index < self.reliable_floor || !self.received.insert(index) {
                    continue;
                }
                if index - self.reliable_floor > 65536 {
                    return Err(invalid());
                }
                while self.received.remove(&self.reliable_floor) {
                    self.reliable_floor += 1;
                }
            }
            let packet = if let Some((count, id, index)) = split {
                let key = (id, order);
                if self.fragments.len() > 128 {
                    return Err(invalid());
                }
                let parts = self
                    .fragments
                    .entry(key)
                    .or_insert_with(|| vec![None; count]);
                if parts.len() != count {
                    return Err(invalid());
                }
                parts[index] = Some(body.to_vec());
                if parts.iter().any(Option::is_none) {
                    continue;
                }
                self.fragments
                    .remove(&key)
                    .ok_or_else(invalid)?
                    .into_iter()
                    .flatten()
                    .flatten()
                    .collect()
            } else {
                body.to_vec()
            };
            if let Some(order) = order {
                if order < self.next {
                    continue;
                }
                if order - self.next > 4096 {
                    return Err(invalid());
                }
                self.ordered.insert(order, packet);
                while let Some(packet) = self.ordered.remove(&self.next) {
                    self.ready.push_back(packet);
                    self.next += 1;
                }
            } else {
                self.ready.push_back(packet);
            }
        }
        Ok(())
    }
}

pub struct Connection {
    socket: UdpSocket,
    mtu: usize,
    frames: Frames,
    sequence: u32,
    reliable: u32,
    order: u32,
    expected: u32,
    pending: BTreeMap<u32, (Instant, Vec<u8>)>,
}

impl Connection {
    pub fn connect(port: u16) -> Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.connect((Ipv4Addr::LOCALHOST, port))?;
        socket.set_read_timeout(Some(Duration::from_secs(8)))?;
        let mut request = vec![5];
        request.extend(MAGIC);
        request.push(11);
        request.resize(1400 - 28, 0);
        let reply = offline(&socket, &request)?;
        let mut first = reply.as_slice();
        let server = read::<8>(&mut first)?;
        let mut guid = [0; 8];
        getrandom::fill(&mut guid).map_err(Error::other)?;
        let mut request = vec![7];
        request.extend(MAGIC);
        if read::<1>(&mut first)? == [1] {
            request.extend(take(&mut first, 4)?);
            request.push(0);
        }
        address(&mut request, Ipv4Addr::LOCALHOST, port);
        let offered = u16::from_be_bytes(read(&mut first)?);
        request.extend(offered.to_be_bytes());
        request.extend(guid);
        let reply = offline(&socket, &request)?;
        let mut second = reply.as_slice();
        if read::<8>(&mut second)? != server || read::<1>(&mut second)? != [4] {
            return Err(invalid());
        }
        take(&mut second, 6)?;
        let mtu = u16::from_be_bytes(read(&mut second)?);
        if !(576..=1400).contains(&mtu) || mtu > offered || read::<1>(&mut second)? != [0] {
            return Err(invalid());
        }
        let mut session = Self::established(socket, mtu);
        let mut request = vec![9];
        request.extend(guid);
        let sent = time();
        request.extend(sent);
        request.push(0);
        session.send(&request)?;
        let accepted = session
            .receive(Instant::now() + Duration::from_secs(10))?
            .ok_or_else(|| Error::other("RakNet connection timed out"))?;
        if accepted.first() != Some(&16)
            || accepted.len() < 26
            || accepted[accepted.len() - 16..accepted.len() - 8] != sent
        {
            return Err(invalid());
        }
        let mut incoming = vec![19];
        address(&mut incoming, Ipv4Addr::LOCALHOST, port);
        for _ in 0..20 {
            address(&mut incoming, Ipv4Addr::UNSPECIFIED, 0);
        }
        incoming.extend(&accepted[accepted.len() - 8..]);
        incoming.extend(time());
        session.send(&incoming)?;
        Ok(session)
    }

    fn established(socket: UdpSocket, mtu: u16) -> Self {
        Self {
            socket,
            mtu: mtu as usize,
            frames: Frames::default(),
            sequence: 0,
            reliable: 0,
            order: 0,
            expected: 0,
            pending: BTreeMap::new(),
        }
    }

    fn transmit(&mut self, mut packet: Vec<u8>) -> Result<()> {
        packet[1..4].copy_from_slice(&self.sequence.to_le_bytes()[..3]);
        self.socket.send(&packet)?;
        self.pending.insert(self.sequence, (Instant::now(), packet));
        self.sequence += 1;
        Ok(())
    }

    pub fn send(&mut self, body: &[u8]) -> Result<()> {
        let size = self.mtu - 28 - 4 - 10 - 10;
        let count = body.len().div_ceil(size);
        for (i, part) in body.chunks(size).enumerate() {
            let mut packet = vec![0x84, 0, 0, 0, if count > 1 { 0x70 } else { 0x60 }];
            packet.extend(((part.len() * 8) as u16).to_be_bytes());
            put(&mut packet, self.reliable);
            self.reliable += 1;
            put(&mut packet, self.order);
            packet.push(0);
            if count > 1 {
                packet.extend((count as u32).to_be_bytes());
                packet.extend((self.order as u16).to_be_bytes());
                packet.extend((i as u32).to_be_bytes());
            }
            packet.extend(part);
            self.transmit(packet)?;
        }
        self.order += 1;
        Ok(())
    }

    fn feedback(&self, kind: u8, start: u32, end: u32) -> Result<()> {
        let mut reply = vec![kind, 0, 1, u8::from(start == end)];
        put(&mut reply, start);
        if start != end {
            put(&mut reply, end);
        }
        self.socket.send(&reply)?;
        Ok(())
    }

    fn datagram(&mut self, mut data: &[u8]) -> Result<()> {
        let [kind] = read(&mut data)?;
        match kind {
            0xc0 | 0xa0 => {
                for _ in 0..u16::from_be_bytes(read(&mut data)?) {
                    let [single] = read(&mut data)?;
                    let start = triad(&mut data)?;
                    let end = if single == 0 {
                        triad(&mut data)?
                    } else {
                        start
                    };
                    if end < start || end - start > 16384 {
                        return Err(invalid());
                    }
                    for sequence in start..=end {
                        if let Some((_, packet)) = self.pending.remove(&sequence)
                            && kind == 0xa0
                        {
                            self.transmit(packet)?;
                        }
                    }
                }
            }
            0x80..=0x8f => {
                let sequence = triad(&mut data)?;
                self.feedback(0xc0, sequence, sequence)?;
                if sequence > self.expected {
                    self.feedback(0xa0, self.expected, sequence - 1)?;
                }
                self.expected = self.expected.max(sequence + 1);
                self.frames.insert(data)?;
            }
            _ => {
                return Err(Error::other(format!(
                    "unexpected RakNet datagram {kind:#x}"
                )));
            }
        }
        Ok(())
    }

    pub fn receive(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>> {
        let mut buffer = [0; 65535];
        loop {
            while let Some(packet) = self.frames.ready.pop_front() {
                match packet.first() {
                    Some(0) if packet.len() == 9 => {
                        let mut pong = vec![3];
                        pong.extend(&packet[1..]);
                        pong.extend(time());
                        self.send(&pong)?;
                    }
                    Some(3) => {}
                    Some(21) => {
                        return Err(Error::new(
                            ErrorKind::ConnectionAborted,
                            "RakNet peer disconnected",
                        ));
                    }
                    _ => return Ok(Some(packet)),
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            while let Some((&seq, (when, _))) = self.pending.first_key_value()
                && when.elapsed() > Duration::from_secs(1)
            {
                let (_, packet) = self.pending.remove(&seq).ok_or_else(invalid)?;
                self.transmit(packet)?;
            }
            self.socket
                .set_read_timeout(Some(remaining.min(Duration::from_millis(100))))?;
            match self.socket.recv(&mut buffer) {
                Ok(n) => self.datagram(&buffer[..n])?,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(reliable: u32, order: u32, split: Option<(u32, u32)>, body: &[u8]) -> Vec<u8> {
        let mut data = vec![if split.is_some() { 0x70 } else { 0x60 }];
        data.extend(((body.len() * 8) as u16).to_be_bytes());
        put(&mut data, reliable);
        put(&mut data, order);
        data.push(0);
        if let Some((count, index)) = split {
            data.extend(count.to_be_bytes());
            data.extend(5u16.to_be_bytes());
            data.extend(index.to_be_bytes());
        }
        data.extend(body);
        data
    }

    #[test]
    fn missing_datagrams_retransmit_and_arrive_in_order() -> Result<()> {
        let socket = || {
            let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
            s.set_read_timeout(Some(Duration::from_secs(1)))?;
            Ok::<_, Error>(s)
        };
        let (a, b) = (socket()?, socket()?);
        a.connect(b.local_addr()?)?;
        b.connect(a.local_addr()?)?;
        let mut sender = Connection::established(a, 1400);
        let mut receiver = Connection::established(b, 1400);
        let mut buf = [0; 1400];
        let payload = vec![42; 1800];
        sender.send(&payload)?;
        sender.send(b"next")?;
        receiver.socket.recv(&mut buf)?;
        for _ in 0..2 {
            let n = receiver.socket.recv(&mut buf)?;
            receiver.datagram(&buf[..n])?;
        }
        assert!(receiver.frames.ready.is_empty());
        for _ in 0..3 {
            let n = sender.socket.recv(&mut buf)?;
            sender.datagram(&buf[..n])?;
        }
        assert_eq!(sender.pending.len(), 1);
        assert!(sender.pending.contains_key(&3));
        let n = receiver.socket.recv(&mut buf)?;
        receiver.datagram(&buf[..n])?;
        receiver.datagram(&buf[..n])?;
        assert_eq!(receiver.frames.ready.pop_front(), Some(payload));
        assert_eq!(
            receiver.frames.ready.pop_front().as_deref(),
            Some(b"next".as_slice())
        );
        assert!(receiver.frames.ready.is_empty());
        let n = sender.socket.recv(&mut buf)?;
        sender.datagram(&buf[..n])?;
        assert!(sender.pending.is_empty());
        Ok(())
    }

    #[test]
    fn fragments_reassemble_before_ordered_delivery() {
        let mut frames = Frames::default();
        let second = frame(2, 1, None, b"next");
        frames.insert(&second).unwrap();
        frames.insert(&second).unwrap();
        frames.insert(&frame(1, 0, Some((2, 1)), b"world")).unwrap();
        assert!(frames.ready.is_empty());
        frames
            .insert(&frame(0, 0, Some((2, 0)), b"hello "))
            .unwrap();
        assert_eq!(frames.ready.pop_front().unwrap(), b"hello world");
        assert_eq!(frames.ready.pop_front().unwrap(), b"next");
        assert!(frames.ready.is_empty());
        assert!(frames.fragments.is_empty());
    }

    #[test]
    fn rejects_bad_split_indices_and_truncated_datagrams() {
        let packet = frame(0, 0, Some((2, 0)), b"payload");
        for n in 1..packet.len() {
            assert!(Frames::default().insert(&packet[..n]).is_err());
        }
        for split in [(0, 0), (2, 2), (u32::MAX, 0)] {
            assert!(
                Frames::default()
                    .insert(&frame(0, 0, Some(split), b"a"))
                    .is_err()
            );
        }
    }
}
