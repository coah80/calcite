use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use std::io::{Error, Result};
use std::net::{IpAddr, SocketAddr};

const COOKIE: [u8; 4] = 0x2112a442u32.to_be_bytes();
pub type Transaction = [u8; 12];

pub fn transaction() -> Result<Transaction> {
    let mut id = [0; 12];
    getrandom::fill(&mut id).map_err(Error::other)?;
    Ok(id)
}

fn begin(kind: u16, id: Transaction) -> Vec<u8> {
    let mut packet = Vec::with_capacity(128);
    packet.extend(kind.to_be_bytes());
    packet.extend([0, 0]);
    packet.extend(COOKIE);
    packet.extend(id);
    packet
}

fn attribute(packet: &mut Vec<u8>, tag: u16, value: &[u8]) {
    packet.extend(tag.to_be_bytes());
    packet.extend((value.len() as u16).to_be_bytes());
    packet.extend(value);
    packet.resize(packet.len().next_multiple_of(4), 0);
}

fn length(packet: &mut [u8], extra: usize) {
    let len = (packet.len() - 20 + extra) as u16;
    packet[2..4].copy_from_slice(&len.to_be_bytes());
}

fn mac(key: &str, bytes: &[u8]) -> Hmac<Sha1> {
    let mut mac = Hmac::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
    mac.update(bytes);
    mac
}

fn finish(mut packet: Vec<u8>, key: Option<&str>) -> Vec<u8> {
    if let Some(key) = key {
        length(&mut packet, 24);
        let signature = mac(key, &packet).finalize().into_bytes();
        attribute(&mut packet, 8, &signature);
    }
    length(&mut packet, 8);
    let crc = crc32fast::hash(&packet) ^ 0x5354554e;
    attribute(&mut packet, 0x8028, &crc.to_be_bytes());
    packet
}

pub fn discovery(id: Transaction) -> Vec<u8> {
    finish(begin(1, id), None)
}

pub fn consent(id: Transaction, username: &str, key: &str) -> Vec<u8> {
    let mut packet = begin(1, id);
    attribute(&mut packet, 6, username.as_bytes());
    finish(packet, Some(key))
}

pub fn conflict(id: Transaction, key: &str) -> Vec<u8> {
    let mut packet = begin(0x111, id);
    attribute(&mut packet, 9, b"\x00\x00\x04\x57Role Conflict");
    finish(packet, Some(key))
}

pub fn check(
    id: Transaction,
    username: &str,
    key: &str,
    controlling: bool,
    tie: u64,
    nominate: bool,
) -> Vec<u8> {
    let mut packet = begin(1, id);
    attribute(&mut packet, 6, username.as_bytes());
    attribute(&mut packet, 0x24, &0x6effffffu32.to_be_bytes());
    attribute(
        &mut packet,
        if controlling { 0x802a } else { 0x8029 },
        &tie.to_be_bytes(),
    );
    if controlling && nominate {
        attribute(&mut packet, 0x25, &[]);
    }
    finish(packet, Some(key))
}

pub fn response(id: Transaction, address: SocketAddr, key: &str) -> Vec<u8> {
    let mut packet = begin(0x101, id);
    let mut value = vec![0, if address.is_ipv4() { 1 } else { 2 }];
    value.extend((address.port() ^ 0x2112).to_be_bytes());
    match address.ip() {
        IpAddr::V4(ip) => value.extend(ip.octets()),
        IpAddr::V6(ip) => value.extend(ip.octets()),
    }
    for (v, mask) in value[4..].iter_mut().zip(&packet[4..]) {
        *v ^= mask;
    }
    attribute(&mut packet, 0x20, &value);
    finish(packet, Some(key))
}

pub struct Binding<'a> {
    pub id: Transaction,
    pub request: bool,
    pub conflict: bool,
    pub username: Option<&'a str>,
    pub role: Option<(bool, u64)>,
    pub priority: Option<u32>,
    pub nominate: bool,
    pub mapped: Option<SocketAddr>,
    integrity: Option<usize>,
    bytes: &'a [u8],
}

impl<'a> Binding<'a> {
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < 20
            || bytes[4..8] != COOKIE
            || !matches!(&bytes[..2], [0, 1] | [1, 1] | [1, 17])
            || bytes.len() != 20 + u16::from_be_bytes([bytes[2], bytes[3]]) as usize
            || !bytes.len().is_multiple_of(4)
        {
            return None;
        }
        let mut binding = Self {
            id: bytes[8..20].try_into().ok()?,
            request: bytes[0] == 0,
            conflict: false,
            username: None,
            role: None,
            priority: None,
            nominate: false,
            mapped: None,
            integrity: None,
            bytes,
        };
        let mut i = 20;
        while i < bytes.len() {
            let tag = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
            let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            let value = bytes.get(i + 4..i + 4 + len)?;
            if binding.integrity.is_some() && tag != 0x8028 {
                return None;
            }
            match tag {
                6 if binding.username.is_none() => {
                    binding.username = Some(std::str::from_utf8(value).ok()?)
                }
                8 if len == 20 => binding.integrity = Some(i),
                9 if bytes[1] == 17 && value.starts_with(&[0, 0, 4, 87]) => binding.conflict = true,
                0x24 if binding.priority.is_none() => {
                    binding.priority = Some(u32::from_be_bytes(value.try_into().ok()?))
                }
                0x25 if len == 0 => binding.nominate = true,
                0x8029 | 0x802a if binding.role.is_none() => {
                    binding.role = Some((tag == 0x802a, u64::from_be_bytes(value.try_into().ok()?)))
                }
                0x8028 => {
                    if i + 8 != bytes.len()
                        || (crc32fast::hash(&bytes[..i]) ^ 0x5354554e).to_be_bytes() != value
                    {
                        return None;
                    }
                }
                0x20 | 1 => {
                    if !matches!((value.get(1)?, len), (1, 8) | (2, 20)) {
                        return None;
                    }
                    let mut port = u16::from_be_bytes([value[2], value[3]]);
                    let mut octets = [0u8; 16];
                    octets[..len - 4].copy_from_slice(&value[4..]);
                    if tag == 0x20 {
                        port ^= 0x2112;
                        for (byte, mask) in octets.iter_mut().zip(&bytes[4..20]) {
                            *byte ^= mask;
                        }
                    }
                    let ip = if len == 8 {
                        IpAddr::from(<[u8; 4]>::try_from(&octets[..4]).ok()?)
                    } else {
                        IpAddr::from(octets)
                    };
                    if binding.mapped.is_none() || tag == 0x20 {
                        binding.mapped = Some(SocketAddr::new(ip, port));
                    }
                }
                6 | 8 | 0x24 | 0x25 | 0x8029 | 0x802a => return None,
                _ => {}
            }
            i += 4 + len.next_multiple_of(4);
        }
        if bytes[1] == 17 && !binding.conflict {
            return None;
        }
        Some(binding)
    }

    pub fn authentic(&self, key: &str) -> bool {
        let Some(i) = self.integrity else {
            return false;
        };
        let mut header = self.bytes[..20].to_vec();
        length(&mut header, i + 4);
        let mut check = mac(key, &header);
        check.update(&self.bytes[20..i]);
        check.verify_slice(&self.bytes[i + 4..i + 24]).is_ok()
    }
}
