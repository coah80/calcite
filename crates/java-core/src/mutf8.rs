const MAX_ENCODED_LENGTH: usize = 65_535;
const SHOWN_UNITS: usize = 8;

pub fn read_prefixed(input:&mut &[u8])->std::io::Result<String>{
    use std::io::{ErrorKind, Read};
    let mut length=[0;2];
    input.read_exact(&mut length)?;
    let (bytes,rest)=input.split_at_checked(usize::from(u16::from_be_bytes(length))).ok_or(ErrorKind::UnexpectedEof)?;
    let (text,_)=decode(bytes).ok_or(ErrorKind::InvalidData)?;
    *input=rest;
    Ok(text)
}

pub fn decode(bytes: &[u8]) -> Option<(String, usize)> {
    if bytes.is_ascii() {
        return Some((String::from_utf8(bytes.to_vec()).ok()?, bytes.len()));
    }
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = u16::from(bytes[index]);
        match first >> 4 {
            0..=7 => {
                units.push(first);
                index += 1;
            }
            12 | 13 => {
                let second = continuation(bytes.get(index + 1))?;
                units.push(((first & 0x1F) << 6) | second);
                index += 2;
            }
            14 => {
                let second = continuation(bytes.get(index + 1))?;
                let third = continuation(bytes.get(index + 2))?;
                units.push(((first & 0x0F) << 12) | (second << 6) | third);
                index += 3;
            }
            _ => return None,
        }
    }
    let count = units.len();
    let text = char::decode_utf16(units)
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    Some((text, count))
}

fn continuation(byte: Option<&u8>) -> Option<u16> {
    let byte = *byte?;
    (byte & 0xC0 == 0x80).then_some(u16::from(byte & 0x3F))
}

pub struct Oversized {
    head: String,
    tail: String,
    bytes: usize,
}

impl Oversized {
    fn new(text: &str, bytes: usize) -> Oversized {
        let units: Vec<u16> = text.encode_utf16().collect();
        Oversized {
            head: String::from_utf16_lossy(&units[..SHOWN_UNITS]),
            tail: String::from_utf16_lossy(&units[units.len() - SHOWN_UNITS..]),
            bytes,
        }
    }

    pub fn exception(&self) -> String {
        format!("java.io.UTFDataFormatException: encoded string ({}...{}) too long: {} bytes", self.head, self.tail, self.bytes)
    }
}

pub fn write(text: &str, out: &mut Vec<u8>, oversized: &mut Vec<Oversized>) {
    let length: usize = text.chars().map(encoded_length).sum();
    if length > MAX_ENCODED_LENGTH {
        oversized.push(Oversized::new(text, length));
        out.extend_from_slice(&[0, 0]);
        return;
    }
    out.extend_from_slice(&(length as u16).to_be_bytes());
    write_body(text,out);
}

pub fn write_body(text:&str,out:&mut Vec<u8>){
    if text.is_ascii()&&!text.as_bytes().contains(&0) {
        out.extend_from_slice(text.as_bytes());
        return;
    }
    for unit in text.encode_utf16() {
        match unit {
            0x0001..=0x007F => out.push(unit as u8),
            0x0000 | 0x0080..=0x07FF => {
                out.push(0xC0 | (unit >> 6) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
            _ => {
                out.push(0xE0 | (unit >> 12) as u8);
                out.push(0x80 | ((unit >> 6) & 0x3F) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
        }
    }
}

fn encoded_length(character: char) -> usize {
    match character as u32 {
        0 => 2,
        0x01..=0x7F => 1,
        0x80..=0x7FF => 2,
        0x800..=0xFFFF => 3,
        _ => 6,
    }
}
