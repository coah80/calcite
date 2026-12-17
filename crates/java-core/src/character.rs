use std::cmp::Ordering;
use std::sync::LazyLock;

pub fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{0B}'
            | '\u{0C}'
            | '\r'
            | '\u{1C}'..='\u{20}'
            | '\u{1680}'
            | '\u{2000}'..='\u{2006}'
            | '\u{2008}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

pub fn is_space_char(c: char) -> bool {
    matches!(c, ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

pub fn is_blank(text: &str) -> bool {
    text.chars().all(|c| is_whitespace(c) || is_space_char(c))
}

pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

pub fn equals_ignore_case(left: &str, right: &str) -> bool {
    left.chars().count() == right.chars().count()
        && left.chars().zip(right.chars()).all(|(first, second)| {
            if first == second {
                return true;
            }
            let (first, second) = (upper(first), upper(second));
            first == second || lower(first) == lower(second)
        })
}

pub fn compare_ignore_case(left: &str, right: &str) -> Ordering {
    for (first, second) in left.chars().zip(right.chars()) {
        if first == second {
            continue;
        }
        let (first, second) = (upper(first), upper(second));
        if first == second {
            continue;
        }
        let (first, second) = (lower(first), lower(second));
        if first != second {
            return first.cmp(&second);
        }
    }
    left.chars().count().cmp(&right.chars().count())
}

pub fn title(c: char) -> char {
    match c {
        'Ǆ'..='ǆ' => 'ǅ',
        'Ǉ'..='ǉ' => 'ǈ',
        'Ǌ'..='ǌ' => 'ǋ',
        'Ǳ'..='ǳ' => 'ǲ',
        '\u{10d0}'..='\u{10ff}' => c,
        _ => upper(c),
    }
}

pub fn upper(c: char) -> char {
    match c {
        '\u{1f80}'..='\u{1f87}' | '\u{1f90}'..='\u{1f97}' | '\u{1fa0}'..='\u{1fa7}' => {
            char::from_u32(c as u32 + 8).unwrap_or(c)
        }
        'ᾳ' => 'ᾼ',
        'ῃ' => 'ῌ',
        'ῳ' => 'ῼ',
        _ => single(c.to_uppercase()).unwrap_or(c),
    }
}

pub fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

const HEX_DIGITS: &str = include_str!("../data/hex_digits.txt");
const DECIMAL_SPAN: u16 = 10;
const HEX_LETTER_SPAN: u16 = 6;
const HEX_LETTER_VALUE: u32 = 10;

static HEX_RUNS: LazyLock<Vec<(u16, u16, u32)>> = LazyLock::new(|| HEX_DIGITS.lines().filter_map(hex_run).collect());

fn hex_run(line: &str) -> Option<(u16, u16, u32)> {
    let (kind, start) = line.split_once(' ')?;
    let start = u16::from_str_radix(start.strip_prefix("0x")?, 16).ok()?;
    match kind {
        "zero" => Some((start, DECIMAL_SPAN, 0)),
        "letter" => Some((start, HEX_LETTER_SPAN, HEX_LETTER_VALUE)),
        _ => None,
    }
}

pub fn hex_digit(unit: u16) -> Option<u32> {
    HEX_RUNS
        .iter()
        .find(|&&(start, span, _)| (start..start + span).contains(&unit))
        .map(|&(start, _, base)| u32::from(unit - start) + base)
}

pub fn digit(c: char, radix: u32) -> Option<u32> {
    if !(2..=36).contains(&radix) {
        return None;
    }
    match c {
        c if c.is_ascii() => c.to_digit(radix),
        'Ａ'..='Ｚ' | 'ａ'..='ｚ' => char::from_u32(c as u32 - 0xfee0)?.to_digit(radix),
        c if (c as u32) <= 0xffff => hex_digit(c as u16).filter(|&v| v < radix),
        _ => {
            let is_decimal = |c| unicode_general_category::get_general_category(c)
                == unicode_general_category::GeneralCategory::DecimalNumber;
            if !is_decimal(c) {
                return None;
            }
            let preceding = (0..c as u32).rev().map_while(char::from_u32).take_while(|&c| is_decimal(c)).count();
            let value = (preceding % 10) as u32;
            (value < radix).then_some(value)
        }
    }
}

const LETTER_OR_DIGIT: &str = include_str!("../data/letter_or_digit.txt");

static LETTER_OR_DIGIT_RUNS: LazyLock<Vec<(u16, u16)>> =
    LazyLock::new(|| LETTER_OR_DIGIT.lines().filter_map(letter_or_digit_run).collect());

fn letter_or_digit_run(line: &str) -> Option<(u16, u16)> {
    let (start, end) = line.split_once(' ')?;
    let unit = |text: &str| u16::from_str_radix(text.strip_prefix("0x")?, 16).ok();
    Some((unit(start)?, unit(end)?))
}

pub fn is_letter_or_digit(unit: u16) -> bool {
    let runs = &*LETTER_OR_DIGIT_RUNS;
    let after = runs.partition_point(|&(start, _)| start <= unit);
    after > 0 && unit <= runs[after - 1].1
}

pub fn letter_or_digit_ranges() -> &'static [(u16, u16)] {
    &LETTER_OR_DIGIT_RUNS
}
