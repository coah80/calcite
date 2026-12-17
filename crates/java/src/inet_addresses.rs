use crate::character;

const DOT: u16 = b'.' as u16;
const COLON: u16 = b':' as u16;
const PERCENT: u16 = b'%' as u16;
const IPV4_PARTS: usize = 4;
const IPV6_PARTS: i32 = 8;
const MAX_IPV6_DELIMITERS: usize = 8;
const MIN_IPV6_DELIMITERS: usize = 2;
const MAX_OCTET_LENGTH: usize = 3;
const MAX_HEXTET_LENGTH: usize = 4;
const DECIMAL_RADIX: u32 = 10;
const HEX_RADIX: u32 = 16;

pub fn is_inet_address(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    ip_string_to_bytes(&units).is_some()
}

fn digit(unit: u16, radix: u32) -> Option<u32> {
    character::digit(char::from_u32(u32::from(unit))?, radix)
}

fn ip_string_to_bytes(text: &[u16]) -> Option<Vec<u8>> {
    let mut has_colon = false;
    let mut has_dot = false;
    let mut percent = None;
    for (index, &unit) in text.iter().enumerate() {
        match unit {
            DOT => has_dot = true,
            COLON if has_dot => return None,
            COLON => has_colon = true,
            PERCENT => {
                percent = Some(index);
                break;
            }
            _ if digit(unit, HEX_RADIX).is_none() => return None,
            _ => {}
        }
    }
    if has_colon {
        let mut text = text.to_vec();
        if has_dot {
            text = dotted_quad_to_hex(&text)?;
        }
        if let Some(percent) = percent {
            text.truncate(percent);
        }
        return text_to_v6(&text);
    }
    if has_dot && percent.is_none() {
        return text_to_v4(text);
    }
    None
}

fn text_to_v4(text: &[u16]) -> Option<Vec<u8>> {
    if text.iter().filter(|&&unit| unit == DOT).count() + 1 != IPV4_PARTS {
        return None;
    }
    text.split(|&unit| unit == DOT).map(parse_octet).collect()
}

fn text_to_v6(text: &[u16]) -> Option<Vec<u8>> {
    let delimiters = text.iter().filter(|&&unit| unit == COLON).count();
    if !(MIN_IPV6_DELIMITERS..=MAX_IPV6_DELIMITERS).contains(&delimiters) {
        return None;
    }
    let mut skipped = IPV6_PARTS - (delimiters as i32 + 1);
    let mut has_skip = false;
    for index in 0..text.len() - 1 {
        if text[index] == COLON && text[index + 1] == COLON {
            if has_skip {
                return None;
            }
            has_skip = true;
            skipped += 1;
            if index == 0 {
                skipped += 1;
            }
            if index == text.len() - 2 {
                skipped += 1;
            }
        }
    }
    if text[0] == COLON && text[1] != COLON {
        return None;
    }
    if text[text.len() - 1] == COLON && text[text.len() - 2] != COLON {
        return None;
    }
    if (has_skip && skipped <= 0) || (!has_skip && delimiters + 1 != IPV6_PARTS as usize) {
        return None;
    }
    let mut bytes = Vec::with_capacity(16);
    let mut start = usize::from(text[0] == COLON);
    while start < text.len() {
        let end = text[start..].iter().position(|&unit| unit == COLON).map_or(text.len(), |offset| start + offset);
        if text[start] == COLON {
            for _ in 0..skipped {
                bytes.extend([0, 0]);
            }
        } else {
            bytes.extend(parse_hextet(&text[start..end])?.to_be_bytes());
        }
        start = end + 1;
    }
    Some(bytes)
}

fn dotted_quad_to_hex(text: &[u16]) -> Option<Vec<u16>> {
    let last_colon = text.iter().rposition(|&unit| unit == COLON).map_or(0, |index| index + 1);
    let quad = text_to_v4(&text[last_colon..])?;
    let penultimate = (u32::from(quad[0]) << 8) | u32::from(quad[1]);
    let ultimate = (u32::from(quad[2]) << 8) | u32::from(quad[3]);
    let mut converted = text[..last_colon].to_vec();
    converted.extend(format!("{penultimate:x}:{ultimate:x}").encode_utf16());
    Some(converted)
}

fn parse_octet(text: &[u16]) -> Option<u8> {
    if text.is_empty() || text.len() > MAX_OCTET_LENGTH || (text.len() > 1 && text[0] == u16::from(b'0')) {
        return None;
    }
    let mut octet = 0;
    for &unit in text {
        octet = octet * DECIMAL_RADIX + digit(unit, DECIMAL_RADIX)?;
    }
    u8::try_from(octet).ok()
}

fn parse_hextet(text: &[u16]) -> Option<u16> {
    if text.is_empty() || text.len() > MAX_HEXTET_LENGTH {
        return None;
    }
    let mut hextet = 0u32;
    for &unit in text {
        hextet = (hextet << 4) | digit(unit, HEX_RADIX)?;
    }
    Some(hextet as u16)
}
