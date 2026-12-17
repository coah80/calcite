use std::collections::HashMap;
use std::fmt::Write;

#[derive(Debug)]
pub struct MalformedEscape;

const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

pub fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

pub fn parse(text: &str) -> Result<HashMap<String, String>, MalformedEscape> {
    let chars: Vec<char> = text.chars().collect();
    let mut lines = LineReader {
        chars: &chars,
        position: 0,
    };
    let mut entries = HashMap::new();
    while let Some(line) = lines.next_line() {
        let (key, value) = split_entry(&line);
        entries.insert(unescape(key)?, unescape(value)?);
    }
    Ok(entries)
}

struct LineReader<'a> {
    chars: &'a [char],
    position: usize,
}

impl LineReader<'_> {
    fn next_char(&mut self) -> Option<char> {
        let character = self.chars.get(self.position).copied();
        self.position += 1;
        character
    }

    fn at_end(&self) -> bool {
        self.position >= self.chars.len()
    }

    fn next_line(&mut self) -> Option<Vec<char>> {
        let mut line = Vec::new();
        let mut skip_white_space = true;
        let mut appended_line_begin = false;
        let mut preceding_backslash = false;
        let mut skip_line_feed = false;
        loop {
            let Some(character) = self.next_char() else {
                if line.is_empty() {
                    return None;
                }
                if preceding_backslash {
                    line.pop();
                }
                return Some(line);
            };
            if skip_line_feed {
                skip_line_feed = false;
                if character == '\n' {
                    continue;
                }
            }
            if skip_white_space {
                if matches!(character, ' ' | '\t' | '\u{c}') {
                    continue;
                }
                if !appended_line_begin && matches!(character, '\r' | '\n') {
                    continue;
                }
                skip_white_space = false;
                appended_line_begin = false;
            }
            if line.is_empty() && matches!(character, '#' | '!') {
                loop {
                    match self.next_char() {
                        None => return None,
                        Some('\r' | '\n') => break,
                        Some(_) => {}
                    }
                }
                skip_white_space = true;
                continue;
            }
            if character != '\n' && character != '\r' {
                line.push(character);
                preceding_backslash = character == '\\' && !preceding_backslash;
                continue;
            }
            if line.is_empty() {
                skip_white_space = true;
                continue;
            }
            if self.at_end() {
                if preceding_backslash {
                    line.pop();
                }
                return Some(line);
            }
            if !preceding_backslash {
                return Some(line);
            }
            line.pop();
            skip_white_space = true;
            appended_line_begin = true;
            preceding_backslash = false;
            skip_line_feed = character == '\r';
        }
    }
}

fn split_entry(line: &[char]) -> (&[char], &[char]) {
    let mut key_length = 0;
    let mut value_start = line.len();
    let mut has_separator = false;
    let mut preceding_backslash = false;
    while key_length < line.len() {
        let character = line[key_length];
        if !preceding_backslash && matches!(character, '=' | ':') {
            value_start = key_length + 1;
            has_separator = true;
            break;
        }
        if !preceding_backslash && matches!(character, ' ' | '\t' | '\u{c}') {
            value_start = key_length + 1;
            break;
        }
        preceding_backslash = character == '\\' && !preceding_backslash;
        key_length += 1;
    }
    while value_start < line.len() {
        let character = line[value_start];
        if !matches!(character, ' ' | '\t' | '\u{c}') {
            if !has_separator && matches!(character, '=' | ':') {
                has_separator = true;
            } else {
                break;
            }
        }
        value_start += 1;
    }
    (&line[..key_length], &line[value_start..])
}

fn unescape(chars: &[char]) -> Result<String, MalformedEscape> {
    let mut units: Vec<u16> = Vec::with_capacity(chars.len());
    let mut rest = chars.iter();
    while let Some(&character) = rest.next() {
        if character != '\\' {
            let mut buffer = [0; 2];
            units.extend_from_slice(character.encode_utf16(&mut buffer));
            continue;
        }
        let escaped = *rest.next().ok_or(MalformedEscape)?;
        let unit = match escaped {
            'u' => {
                let mut value = 0u16;
                for _ in 0..4 {
                    let digit = rest
                        .next()
                        .and_then(|digit| digit.to_digit(16))
                        .ok_or(MalformedEscape)?;
                    value = (value << 4) | digit as u16;
                }
                value
            }
            't' => u16::from(b'\t'),
            'r' => u16::from(b'\r'),
            'n' => u16::from(b'\n'),
            'f' => 0x0c,
            other => {
                let mut buffer = [0; 2];
                units.extend_from_slice(other.encode_utf16(&mut buffer));
                continue;
            }
        };
        units.push(unit);
    }
    Ok(String::from_utf16_lossy(&units))
}

pub fn store(
    entries: &HashMap<String, String>,
    comment: &str,
    date: &str,
    escape_unicode: bool,
) -> String {
    let mut out = format!("#{comment}{NEWLINE}#{date}{NEWLINE}");
    let mut sorted: Vec<(&String, &String)> = entries.iter().collect();
    sorted.sort_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
    for (key, value) in sorted {
        escape(&mut out, key, true, escape_unicode);
        out.push('=');
        escape(&mut out, value, false, escape_unicode);
        out.push_str(NEWLINE);
    }
    out
}

fn escape(out: &mut String, text: &str, escape_space: bool, escape_unicode: bool) {
    for (index, character) in text.chars().enumerate() {
        match character {
            '\\' => out.push_str("\\\\"),
            ' ' => {
                if index == 0 || escape_space {
                    out.push('\\');
                }
                out.push(' ');
            }
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(character);
            }
            _ if escape_unicode && !(' '..='~').contains(&character) => {
                let mut buffer = [0; 2];
                for unit in character.encode_utf16(&mut buffer) {
                    write!(out, "\\u{unit:04X}").expect("String writes never fail");
                }
            }
            _ => out.push(character),
        }
    }
}
