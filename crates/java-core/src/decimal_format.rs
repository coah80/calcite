use crate::character::hex_digit;

const NAN: [char; 3] = ['N', 'a', 'N'];
const INFINITY: char = '\u{221e}';
const MINUS: char = '-';
const EXPONENT: char = 'E';
const LONG_DIGITS: usize = 19;
const LONG_MIN_DIGITS: &[u8] = b"9223372036854775808";
const ZERO: &str = "0";
const EXACT_DIGITS: usize = 800;

struct Digits {
    digits: Vec<u8>,
    decimal_at: i32,
}

struct Number {
    digits: Digits,
    positive: bool,
    infinite: bool,
}

pub fn parse_int(text: &[char], at: usize) -> Option<(i32, usize)> {
    if text.get(at..at + NAN.len()) == Some(&NAN) {
        return Some((0, at + NAN.len()));
    }
    let (number, end) = signed(text, at, false)?;
    Some((int_value(&number), end))
}

fn signed(text: &[char], at: usize, exponent: bool) -> Option<(Number, usize)> {
    let positive = text.get(at) != Some(&MINUS);
    let start = if positive { at } else { at + 1 };
    if !exponent && text.get(start) == Some(&INFINITY) {
        let digits = Digits { digits: Vec::new(), decimal_at: 0 };
        return Some((Number { digits, positive, infinite: true }, start + 1));
    }
    let (digits, end) = unsigned(text, start, exponent)?;
    Some((Number { digits, positive, infinite: false }, end))
}

fn unsigned(text: &[char], start: usize, exponent: bool) -> Option<(Digits, usize)> {
    let mut digits = Vec::new();
    let mut saw_digit = false;
    let mut shift: i32 = 0;
    let mut at = start;
    while let Some(&character) = text.get(at) {
        if let Some(digit) = decimal_digit(character) {
            saw_digit = true;
            if digit != 0 || !digits.is_empty() {
                digits.push(digit as u8);
            }
        } else if !exponent && character == EXPONENT {
            if let Some((value, end)) = exponent_value(text, at + 1) {
                shift = value;
                at = end;
            }
            break;
        } else {
            break;
        }
        at += 1;
    }
    if !saw_digit {
        return None;
    }
    let decimal_at = (digits.len() as i32).wrapping_add(shift);
    Some((Digits { digits, decimal_at }, at))
}

fn exponent_value(text: &[char], at: usize) -> Option<(i32, usize)> {
    let (number, end) = signed(text, at, true)?;
    let mut digits = number.digits;
    if !fits_long(&mut digits, number.positive, true) {
        return None;
    }
    let value = long_value(&digits) as i32;
    Some((if number.positive { value } else { value.wrapping_neg() }, end))
}

fn decimal_digit(character: char) -> Option<u32> {
    if let Some(digit) = character.to_digit(10).filter(|_| character.is_ascii_digit()) {
        return Some(digit);
    }
    let unit = u16::try_from(u32::from(character)).ok()?;
    hex_digit(unit).filter(|&digit| digit < 10)
}

fn fits_long(digits: &mut Digits, positive: bool, ignore_negative_zero: bool) -> bool {
    while digits.digits.last() == Some(&0) {
        digits.digits.pop();
    }
    let count = digits.digits.len() as i64;
    let decimal_at = i64::from(digits.decimal_at);
    if count == 0 {
        return positive || ignore_negative_zero;
    }
    if decimal_at < count || decimal_at > LONG_DIGITS as i64 {
        return false;
    }
    if decimal_at < LONG_DIGITS as i64 {
        return true;
    }
    for (index, &digit) in digits.digits.iter().enumerate() {
        let most = LONG_MIN_DIGITS[index] - b'0';
        if digit > most {
            return false;
        }
        if digit < most {
            return true;
        }
    }
    if count < decimal_at {
        return true;
    }
    !positive
}

fn long_value(digits: &Digits) -> i64 {
    let mut value: i64 = 0;
    for index in 0..digits.decimal_at.max(0) as usize {
        let digit = digits.digits.get(index).copied().unwrap_or(0);
        value = value.wrapping_mul(10).wrapping_add(i64::from(digit));
    }
    value
}

fn int_value(number: &Number) -> i32 {
    if number.infinite {
        return if number.positive { i32::MAX } else { i32::MIN };
    }
    let mut digits = Digits { digits: number.digits.digits.clone(), decimal_at: number.digits.decimal_at };
    if fits_long(&mut digits, number.positive, true) {
        let value = long_value(&digits);
        let value = if number.positive { value } else { value.wrapping_neg() };
        return value as i32;
    }
    let mantissa: String = digits.digits.iter().map(|digit| char::from(b'0' + digit)).collect();
    let value: f64 = format!("0.{mantissa}e{}", digits.decimal_at).parse().unwrap_or(0.0);
    let value = if number.positive { value } else { -value };
    value as i32
}

pub fn format_decimal(value: f64, max_fraction: usize) -> String {
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value.is_nan() {
        return NAN.iter().collect();
    }
    if value.is_infinite() {
        return format!("{sign}{INFINITY}");
    }
    let mut shortest = shortest_even(value.abs());
    if shortest.split_once('.').is_some_and(|(_, fraction)| fraction.len() == max_fraction + 1 && fraction.ends_with('5')) {
        shortest = format!("{:.*}", max_fraction, value.abs());
    }
    let (whole, fraction) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(max_fraction)).collect();
    let dropped = fraction.as_bytes().get(max_fraction..).unwrap_or(&[]);
    if rounds_up(&digits, dropped) {
        increment_text(&mut digits);
    }
    let whole_length = digits.len() - fraction.len().min(max_fraction);
    let (whole, fraction) = digits.split_at(whole_length);
    let whole = String::from_utf8_lossy(whole).trim_start_matches('0').to_owned();
    let fraction = String::from_utf8_lossy(fraction).trim_end_matches('0').to_owned();
    match (whole.is_empty(), fraction.is_empty()) {
        (true, true) => format!("{sign}{ZERO}"),
        (_, true) => format!("{sign}{whole}"),
        _ => format!("{sign}{whole}.{fraction}"),
    }
}

fn rounds_up(kept: &[u8], dropped: &[u8]) -> bool {
    let Some((&first, rest)) = dropped.split_first() else {
        return false;
    };
    match first.cmp(&b'5') {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => rest.iter().any(|&digit| digit != b'0') || kept.last().is_some_and(|&digit| (digit - b'0') % 2 == 1),
    }
}

fn increment_text(digits: &mut Vec<u8>) {
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            return;
        }
    }
    digits.insert(0, b'1');
}

fn shortest_even(value: f64) -> String {
    let (mut digits, mut exponent) = mantissa_digits(&format!("{value:e}"));
    let (exact, exact_exponent) = mantissa_digits(&format!("{value:.EXACT_DIGITS$e}"));
    let tie = exact_exponent == exponent && exact.len() == digits.len() + 1 && exact.last() == Some(&b'5');
    if tie && digits.last().is_some_and(|digit| (digit - b'0') % 2 == 1) {
        let truncated = &exact[..digits.len()];
        if truncated == digits.as_slice() {
            increment_text(&mut digits);
            if digits.len() > truncated.len() {
                digits.pop();
                exponent += 1;
            }
        } else {
            digits = truncated.to_vec();
        }
    }
    plain(&digits, exponent)
}

fn mantissa_digits(scientific: &str) -> (Vec<u8>, i32) {
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific formatting has an exponent");
    let mut digits: Vec<u8> = mantissa.bytes().filter(|&byte| byte != b'.').collect();
    while digits.len() > 1 && digits.last() == Some(&b'0') {
        digits.pop();
    }
    (digits, exponent.parse().expect("the exponent is a number"))
}

fn plain(digits: &[u8], exponent: i32) -> String {
    let text = String::from_utf8_lossy(digits);
    let length = digits.len() as i32;
    if exponent >= length - 1 {
        return format!("{text}{}", "0".repeat((exponent - length + 1) as usize));
    }
    if exponent >= 0 {
        let (whole, fraction) = text.split_at(exponent as usize + 1);
        return format!("{whole}.{fraction}");
    }
    format!("0.{}{text}", "0".repeat((-exponent - 1) as usize))
}
