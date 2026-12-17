use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use calcite_protocol::crypto::Cipher;
use calcite_protocol::login;
use calcite_protocol::{Compressor, Decompressor, frame, split_frame};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Packet(Vec<u8>),
    Closed,
    Reset,
    Quiet,
    Malformed(Vec<u8>),
}

pub struct Client {
    stream: TcpStream,
    buffer: Vec<u8>,
    threshold: Option<usize>,
    requested_threshold: Option<usize>,
    compressor: Compressor,
    decompressor: Decompressor,
    requested_cipher: Option<Cipher>,
    cipher: Option<Cipher>,
}

impl Client {
    pub fn connect(address: SocketAddr) -> io::Result<Client> {
        let stream = TcpStream::connect(address)?;
        stream.set_nodelay(true)?;
        Ok(Client {
            stream,
            buffer: Vec::new(),
            threshold: None,
            requested_threshold: None,
            compressor: Compressor::default(),
            decompressor: Decompressor::default(),
            requested_cipher: None,
            cipher: None,
        })
    }

    pub fn disconnect(mut self, timeout: Duration) -> io::Result<()> {
        if let Err(error) = self.stream.shutdown(Shutdown::Write) {
            if error.kind() == ErrorKind::NotConnected { return Ok(()); }
            return Err(error);
        }
        let until = Instant::now() + timeout;
        let mut scratch = [0; 8192];
        while let Some(remaining) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
            self.stream.set_read_timeout(Some(remaining))?;
            match self.stream.read(&mut scratch) {
                Ok(0) => return Ok(()),
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::ConnectionReset => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(ErrorKind::TimedOut, "server did not close the connection"))
    }

    pub fn setup_compression(&mut self, threshold: usize) {
        self.requested_threshold = Some(threshold);
    }

    pub fn activate_compression(&mut self) {
        self.threshold = self.requested_threshold;
    }

    pub fn finish_login(&mut self, finished: &[u8]) -> io::Result<()> {
        self.send(&login::login_acknowledged())?;
        if finished.last().is_some_and(|options| options & login::COMPRESSION != 0) {
            self.activate_compression();
        }
        Ok(())
    }

    pub fn prepare_encryption(&mut self, cipher: Cipher) {
        self.requested_cipher = Some(cipher);
    }

    pub fn apply_encryption(&mut self) -> io::Result<()> {
        self.send(&login::options_applied())?;
        self.cipher = self.requested_cipher.take();
        Ok(())
    }

    pub fn send(&mut self, packet: &[u8]) -> io::Result<()> {
        let framed = self.framed(packet)?;
        self.write(framed)
    }

    pub fn send_together(&mut self, packets: &[Vec<u8>]) -> io::Result<()> {
        let mut out = Vec::new();
        for packet in packets {
            out.extend(self.framed(packet)?);
        }
        self.write(out)
    }

    fn write(&mut self, mut bytes: Vec<u8>) -> io::Result<()> {
        if let Some(cipher) = &mut self.cipher {
            cipher.encrypt(&mut bytes);
        }
        self.stream.write_all(&bytes)
    }

    fn framed(&mut self, packet: &[u8]) -> io::Result<Vec<u8>> {
        let body = match self.threshold {
            None => packet.to_vec(),
            Some(threshold) => {
                let mut body = Vec::new();
                self.compressor
                    .encode(packet, threshold, &mut body)
                    .map_err(|error| {
                        io::Error::new(ErrorKind::InvalidInput, format!("{error:?}"))
                    })?;
                body
            }
        };
        frame(&body).map_err(|error| io::Error::new(ErrorKind::InvalidInput, format!("{error:?}")))
    }

    pub fn send_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write(bytes.to_vec())
    }

    pub fn next(&mut self, quiet: Duration) -> io::Result<Event> {
        let deadline = Instant::now() + quiet;
        loop {
            if let Some(event) = self.take_packet() {
                return Ok(event);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(Event::Quiet);
            }
            self.stream.set_read_timeout(Some(left))?;
            let mut chunk = [0u8; 16384];
            match self.stream.read(&mut chunk) {
                Ok(0) if self.buffer.is_empty() => return Ok(Event::Closed),
                Ok(0) => return Ok(Event::Malformed(std::mem::take(&mut self.buffer))),
                Ok(read) => {
                    let received = &mut chunk[..read];
                    if let Some(cipher) = &mut self.cipher {
                        cipher.decrypt(received);
                    }
                    self.buffer.extend_from_slice(received);
                }
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    return Ok(Event::Quiet);
                }
                Err(error) if error.kind() == ErrorKind::ConnectionReset => {
                    return Ok(Event::Reset);
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn take_packet(&mut self) -> Option<Event> {
        let (header, length) = match split_frame(&self.buffer) {
            Ok(Some(found)) => found,
            Ok(None) => return None,
            Err(_) => return Some(Event::Malformed(std::mem::take(&mut self.buffer))),
        };
        let body: Vec<u8> = self.buffer.drain(..header + length).skip(header).collect();
        let Some(threshold) = self.threshold else {
            return Some(Event::Packet(body));
        };
        let mut packet = Vec::new();
        match self.decompressor.decode(&body, threshold, &mut packet) {
            Ok(()) => Some(Event::Packet(packet)),
            Err(_) => Some(Event::Malformed(body)),
        }
    }
}
