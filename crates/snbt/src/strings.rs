use calcite_java_core::code_point_of;

use crate::Problem;
use crate::state::{Hint, State};

const EXPECTED_HEX_ESCAPE: &str = "snbt.parser.expected_hex_escape";
const INVALID_CODEPOINT: &str = "snbt.parser.invalid_codepoint";
const INVALID_CHARACTER_NAME: &str = "snbt.parser.invalid_character_name";
const INVALID_STRING_CONTENTS: &str = "snbt.parser.invalid_string_contents";
const EXPECTED_UNQUOTED_STRING: &str = "snbt.parser.expected_unquoted_string";
const DOUBLE_QUOTE: &[char] = &['"'];
const SINGLE_QUOTE: &[char] = &['\''];
const ESCAPE: &[char] = &['\\'];
const MAX_CODE_POINT: u32 = 0x10_FFFF;
const SIMPLE_ESCAPES: [(&[char], char); 9] = [
    (&['b'], '\u{8}'),
    (&['s'], ' '),
    (&['t'], '\t'),
    (&['n'], '\n'),
    (&['f'], '\u{c}'),
    (&['r'], '\r'),
    (&['\\'], '\\'),
    (&['\''], '\''),
    (&['"'], '"'),
];
const HEX_ESCAPES: [(&[char], usize); 3] = [(&['x'], 2), (&['u'], 4), (&['U'], 8)];
const NAME_ESCAPE: &[char] = &['N'];
const NAME_OPEN: &[char] = &['{'];
const NAME_CLOSE: &[char] = &['}'];

pub fn is_quote(c: char) -> bool {
    DOUBLE_QUOTE.contains(&c) || SINGLE_QUOTE.contains(&c)
}

pub fn quoted(state: &mut State) -> Option<String> {
    let mark = state.cursor;
    if state.character(DOUBLE_QUOTE) {
        let contents = contents(state, SINGLE_QUOTE);
        if state.character(DOUBLE_QUOTE) {
            return Some(contents);
        }
        state.cursor = mark;
        return None;
    }
    if state.character(SINGLE_QUOTE) {
        let contents = contents(state, DOUBLE_QUOTE);
        if state.character(SINGLE_QUOTE) {
            return Some(contents);
        }
        state.cursor = mark;
    }
    None
}

pub fn unquoted<'a>(state: &mut State<'a>) -> Option<&'a str> {
    let mark = state.cursor;
    state.skip_whitespace();
    let start = state.cursor;
    let rest = state.rest();
    let length = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')))
        .unwrap_or(rest.len());
    if length == 0 {
        state.cursor = mark;
        state.store(start, Hint::None, Problem::Plain(EXPECTED_UNQUOTED_STRING));
        return None;
    }
    state.cursor = start + length;
    Some(&rest[..length])
}

fn contents(state: &mut State, other_quote: &'static [char]) -> String {
    let mut units = Vec::new();
    while chunk(state, other_quote, &mut units) {}
    String::from_utf16_lossy(&units)
}

fn chunk(state: &mut State, other_quote: &'static [char], units: &mut Vec<u16>) -> bool {
    let rest = state.rest();
    let length = rest
        .find(|c: char| is_quote(c) || ESCAPE.contains(&c))
        .unwrap_or(rest.len());
    if length > 0 {
        units.extend(rest[..length].encode_utf16());
        state.cursor += length;
        return true;
    }
    state.fail(Problem::Plain(INVALID_STRING_CONTENTS));
    let mark = state.cursor;
    if state.character(ESCAPE) {
        if escape(state, units) {
            return true;
        }
        state.cursor = mark;
    }
    if state.character(other_quote) {
        units.extend(other_quote.iter().map(|quote| *quote as u16));
        return true;
    }
    false
}

fn escape(state: &mut State, units: &mut Vec<u16>) -> bool {
    let mark = state.cursor;
    for (key, value) in SIMPLE_ESCAPES {
        if state.character(key) {
            units.push(value as u16);
            return true;
        }
    }
    for (key, size) in HEX_ESCAPES {
        if !state.character(key) {
            continue;
        }
        let Some(digits) = hex_digits(state, size) else {
            state.cursor = mark;
            continue;
        };
        let code_point = u32::from_str_radix(digits, 16).expect("hex escapes hold at most eight hex digits");
        if code_point > MAX_CODE_POINT {
            state.fail(Problem::With(INVALID_CODEPOINT, format!("U+{code_point:08X}")));
            state.cursor = mark;
            return false;
        }
        push_code_point(units, code_point);
        return true;
    }
    if state.character(NAME_ESCAPE) {
        if state.character(NAME_OPEN)
            && let Some(name) = unicode_name(state)
            && state.character(NAME_CLOSE)
        {
            if let Some(code_point) = code_point_of(name) {
                push_code_point(units, code_point);
                return true;
            }
            state.fail(Problem::Plain(INVALID_CHARACTER_NAME));
        }
        state.cursor = mark;
    }
    false
}

fn hex_digits<'a>(state: &mut State<'a>, size: usize) -> Option<&'a str> {
    let rest = state.rest();
    let length = rest
        .chars()
        .take(size)
        .take_while(char::is_ascii_hexdigit)
        .count();
    if length < size {
        state.fail(Problem::With(EXPECTED_HEX_ESCAPE, size.to_string()));
        return None;
    }
    state.cursor += length;
    Some(&rest[..length])
}

fn unicode_name<'a>(state: &mut State<'a>) -> Option<&'a str> {
    let rest = state.rest();
    let length = rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | ' '))).unwrap_or(rest.len());
    if length == 0 {
        state.fail(Problem::Plain(INVALID_CHARACTER_NAME));
        return None;
    }
    state.cursor += length;
    Some(&rest[..length])
}

fn push_code_point(units: &mut Vec<u16>, code_point: u32) {
    match char::from_u32(code_point) {
        Some(c) => units.extend(c.encode_utf16(&mut [0; 2]).iter()),
        None => units.push(code_point as u16),
    }
}
