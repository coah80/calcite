use crate::character::hex_digit;

const MINUS: u16 = b'-' as u16;
const PLUS: u16 = b'+' as u16;
const HEX_RADIX: i64 = 16;
const DECIMAL_RADIX: i64 = 10;

const PLAIN_EXPONENTS: std::ops::Range<i32> = -3..7;

pub fn double_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value == 0.0 {
        return format!("{sign}0.0");
    }
    decimal(sign, &format!("{:e}", value.abs()))
}

pub fn float_to_string(value: f32) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value == 0.0 {
        return format!("{sign}0.0");
    }
    decimal(sign, &format!("{:e}", value.abs()))
}

fn decimal(sign: &str, scientific: &str) -> String {
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("scientific formatting has an exponent");
    let exponent: i32 = exponent.parse().expect("the exponent is a number");
    let digits: String = mantissa.chars().filter(|&digit| digit != '.').collect();
    if !PLAIN_EXPONENTS.contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        return format!("{sign}{first}.{rest}E{exponent}");
    }
    let point = exponent + 1;
    if point <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat(point.unsigned_abs() as usize));
    }
    let point = point as usize;
    if point >= digits.len() {
        format!("{sign}{digits}{}.0", "0".repeat(point - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

pub fn format_fixed(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return double_to_string(value);
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("scientific formatting has an exponent");
    let exponent: i32 = exponent.parse().expect("the exponent is a number");
    let mut digits: Vec<u8> = mantissa.bytes().filter(|&byte| byte != b'.').map(|byte| byte - b'0').collect();
    let mut point = exponent + 1;
    if point <= 0 {
        let mut padded = vec![0; point.unsigned_abs() as usize + 1];
        padded.append(&mut digits);
        digits = padded;
        point = 1;
    }
    let point = point as usize;
    let kept = point + precision;
    let round_up = digits.get(kept).is_some_and(|&digit| digit >= 5);
    digits.resize(kept, 0);
    let mut whole = point;
    if round_up && !increment(&mut digits) {
        digits.insert(0, 1);
        whole += 1;
    }
    let text: String = digits.iter().map(|&digit| char::from(b'0' + digit)).collect();
    if precision == 0 {
        format!("{sign}{text}")
    } else {
        format!("{sign}{}.{}", &text[..whole], &text[whole..])
    }
}

fn increment(digits: &mut [u8]) -> bool {
    for digit in digits.iter_mut().rev() {
        if *digit < 9 {
            *digit += 1;
            return true;
        }
        *digit = 0;
    }
    false
}

pub fn round_float(value: f32) -> i32 {
    let floor = value.floor();
    let rounded = if value - floor >= 0.5 { floor + 1.0 } else { floor };
    rounded as i32
}

pub fn round_double(value: f64) -> i64 {
    let floor = value.floor();
    let rounded = if value - floor >= 0.5 { floor + 1.0 } else { floor };
    rounded as i64
}

pub fn parse_hex_int(text: &str) -> Option<i32> {
    parse_int(text, HEX_RADIX)
}

pub fn parse_decimal_int(text: &str) -> Option<i32> {
    parse_int(text, DECIMAL_RADIX)
}

fn parse_int(text: &str, radix: i64) -> Option<i32> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let (negative, digits) = match units.first() {
        Some(&MINUS) => (true, &units[1..]),
        Some(&PLUS) => (false, &units[1..]),
        _ => (false, &units[..]),
    };
    if digits.is_empty() {
        return None;
    }
    let bound = i64::from(i32::MAX) + 1;
    let mut magnitude = 0_i64;
    for &unit in digits {
        let digit = i64::from(hex_digit(unit)?);
        if digit >= radix {
            return None;
        }
        magnitude = magnitude * radix + digit;
        if magnitude > bound {
            return None;
        }
    }
    i32::try_from(if negative { -magnitude } else { magnitude }).ok()
}

pub fn floor(value: f64) -> i32 {
    let truncated = value as i32;
    if value < f64::from(truncated) {
        truncated.wrapping_sub(1)
    } else {
        truncated
    }
}
