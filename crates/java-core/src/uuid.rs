use md5::{Digest, Md5};

pub fn name_uuid_from_bytes(bytes: &[u8]) -> u128 {
    let mut hash: [u8; 16] = Md5::digest(bytes).into();
    hash[6] = (hash[6] & 0x0f) | 0x30;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    u128::from_be_bytes(hash)
}

pub fn random_uuid() -> Result<u128, getrandom::Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(u128::from_be_bytes(bytes))
}

#[derive(Clone, Copy)]
pub struct UuidText([u8; 36]);

impl UuidText {
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("hex digits and dashes are ASCII")
    }
}

#[derive(Clone, Copy)]
pub struct UuidKey {
    uuid: u128,
    text: UuidText,
    hash: i32,
}

impl UuidKey {
    pub fn of(uuid: u128) -> UuidKey {
        let text = uuid_text(uuid);
        UuidKey { uuid, hash: crate::string_hash(text.as_str()), text }
    }

    pub fn uuid(&self) -> u128 {
        self.uuid
    }

    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    pub fn hash(&self) -> i32 {
        self.hash
    }
}

pub fn uuid_to_string(uuid: u128) -> String {
    uuid_text(uuid).as_str().to_owned()
}

pub fn uuid_text(uuid: u128) -> UuidText {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = [b'-'; 36];
    let mut at = 0;
    for index in 0..32 {
        if matches!(index, 8 | 12 | 16 | 20) {
            at += 1;
        }
        text[at] = DIGITS[((uuid >> (124 - index * 4)) & 0xf) as usize];
        at += 1;
    }
    UuidText(text)
}

pub fn uuid_from_string(text: &str) -> Option<u128> {
    parse_uuid(text).ok()
}

const UUID_LENGTH: usize = 36;
const DASH_POSITIONS: [usize; 4] = [8, 13, 18, 23];
const DASH: u16 = b'-' as u16;
const PLUS: u16 = b'+' as u16;
const SIGN: i32 = !0xFF;
const RADIX: i64 = 16;

pub enum UuidError {
    Illegal(String),
    Number(String),
}

impl UuidError {
    pub fn exception(&self) -> String {
        match self {
            UuidError::Illegal(message) => format!("java.lang.IllegalArgumentException: {message}"),
            UuidError::Number(message) => format!("java.lang.NumberFormatException: {message}"),
        }
    }

    fn into_message(self) -> String {
        match self {
            UuidError::Illegal(message) | UuidError::Number(message) => message,
        }
    }
}

pub fn parse_uuid(text: &str) -> Result<u128, String> {
    checked_uuid(text).map_err(UuidError::into_message)
}

pub fn checked_uuid(text: &str) -> Result<u128, UuidError> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() == UUID_LENGTH
        && DASH_POSITIONS.iter().all(|&position| units[position] == DASH)
        && let Some(uuid) = parse_canonical(&units)
    {
        return Ok(uuid);
    }
    parse_loose(text, &units)
}

fn parse_canonical(units: &[u16]) -> Option<u128> {
    units
        .iter()
        .enumerate()
        .filter(|(index, _)| !DASH_POSITIONS.contains(index))
        .try_fold(0_u128, |uuid, (_, &unit)| Some(uuid << 4 | u128::from(ascii_hex(unit)?)))
}

fn ascii_hex(unit: u16) -> Option<u32> {
    char::from_u32(u32::from(unit)).and_then(|c| c.to_digit(16))
}

fn parse_loose(text: &str, units: &[u16]) -> Result<u128, UuidError> {
    if units.len() > UUID_LENGTH {
        return Err(UuidError::Illegal("UUID string too large".to_owned()));
    }
    let dashes: Vec<usize> = units
        .iter()
        .enumerate()
        .filter(|(_, unit)| **unit == DASH)
        .map(|(index, _)| index)
        .collect();
    let [first, second, third, fourth] = dashes[..] else {
        return Err(UuidError::Illegal(format!("Invalid UUID string: {text}")));
    };
    let most = (parse_long(units, 0, first)? & 0xffff_ffff) << 32
        | (parse_long(units, first + 1, second)? & 0xffff) << 16
        | parse_long(units, second + 1, third)? & 0xffff;
    let least = (parse_long(units, third + 1, fourth)? & 0xffff) << 48
        | parse_long(units, fourth + 1, units.len())? & 0xffff_ffff_ffff;
    Ok(u128::from(most as u64) << 64 | u128::from(least as u64))
}

fn parse_long(units: &[u16], begin: usize, end: usize) -> Result<i64, UuidError> {
    if begin == end {
        return Err(UuidError::Number("For input string: \"\" under radix 16".to_owned()));
    }
    let digit_of = |unit: u16| crate::character::hex_digit(unit).map_or(-1, |digit| digit as i32);
    let mut index = begin;
    let first = units[index];
    index += 1;
    let mut digit = if first != DASH && first != PLUS { digit_of(first) } else { SIGN };
    if digit >= 0 || digit == SIGN && end - begin > 1 {
        let limit = if first != DASH { i64::MIN + 1 } else { i64::MIN };
        let multiple_limit = limit / RADIX;
        let mut result = -i64::from(digit & 0xFF);
        let mut in_range = true;
        while index < end {
            digit = digit_of(units[index]);
            index += 1;
            if digit < 0 {
                break;
            }
            in_range = result > multiple_limit
                || result == multiple_limit && i64::from(digit) <= RADIX * multiple_limit - limit;
            if !in_range {
                break;
            }
            result = RADIX * result - i64::from(digit);
        }
        if in_range && index == end && digit >= 0 {
            return Ok(if first != DASH { -result } else { result });
        }
    }
    let error_index = index - usize::from(digit >= -1);
    Err(UuidError::Number(format!(
        "Error at index {} in: \"{}\"",
        error_index - begin,
        String::from_utf16_lossy(&units[begin..end])
    )))
}
