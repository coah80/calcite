mod client;
pub mod encryption;
pub mod session;

pub use client::{Client, Event};

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Closed,
    Reset,
    StillOpen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub received: Vec<u8>,
    pub ending: Ending,
}

pub fn exchange(address: SocketAddr, sent: &[u8], quiet: Duration) -> io::Result<Exchange> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_nodelay(true)?;
    stream.write_all(sent)?;
    stream.set_read_timeout(Some(quiet))?;
    let mut received = Vec::new();
    let mut chunk = [0u8; 4096];
    let ending = loop {
        match stream.read(&mut chunk) {
            Ok(0) => break Ending::Closed,
            Ok(read) => received.extend_from_slice(&chunk[..read]),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                break Ending::StillOpen;
            }
            Err(error) if error.kind() == ErrorKind::ConnectionReset => break Ending::Reset,
            Err(error) => return Err(error),
        }
    };
    Ok(Exchange { received, ending })
}
