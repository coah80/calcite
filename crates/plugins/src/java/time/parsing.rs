use std::borrow::Cow;

use calcite_java_core::character::utf16_len;
use jiff::{Zoned, fmt::strtime::{self, BrokenDownTime}, tz::TimeZone};

use super::{DATE, arg};
use crate::vm::{Execution, Fault, Result, Value};

fn clock_pattern(pattern: &str, midnight: bool) -> Cow<'_, str> {
    if !pattern.contains('K') { return Cow::Borrowed(pattern); }
    let mut output = String::new();
    let mut rest = pattern;
    while let Some((prefix, suffix)) = rest.split_once('%') {
        output.push_str(prefix);
        if let Some(next) = suffix.strip_prefix('%') {
            output.push_str("%%");
            rest = next;
        } else if let Some(next) = suffix.strip_prefix('K').or_else(|| suffix.strip_prefix("-K")) {
            output.push_str(if midnight { "24" } else if suffix.starts_with('-') { "%-H" } else { "%H" });
            rest = next;
        } else {
            output.push('%');
            rest = suffix;
        }
    }
    output.push_str(rest);
    Cow::Owned(output)
}

pub(in crate::java) fn format(pattern: &str, time: &Zoned) -> std::result::Result<String, jiff::Error> {
    strtime::format(clock_pattern(pattern, time.hour() == 0).as_ref(), time)
}

fn clock_input<'a>(pattern: &str, input: &'a str) -> Cow<'a, str> {
    if let Some((prefix, _)) = pattern.split_once("%K").or_else(|| pattern.split_once("%-K"))
        && let Ok((_, index)) = BrokenDownTime::parse_prefix(prefix, input)
        && input[index..].starts_with("24")
    {
        let mut replaced = input.to_owned();
        replaced.replace_range(index..index+2, "00");
        return Cow::Owned(replaced);
    }
    Cow::Borrowed(input)
}

pub(super) fn parse(pattern: &str, input: &str) -> std::result::Result<BrokenDownTime, jiff::Error> {
    strtime::parse(clock_pattern(pattern, false).as_ref(), clock_input(pattern, input).as_ref())
}

fn failed_at(pattern: &str, input: &str) -> usize {
    let mut offset = 0;
    let mut chars = pattern.char_indices();
    while let Some((start, ch)) = chars.next() {
        let end = if ch == '%' {
            let Some((index, _)) = chars.find(|(_, c)| c.is_ascii_alphabetic() || *c == '%') else { break };
            index + 1
        } else { start + ch.len_utf8() };
        let Ok((_, used)) = BrokenDownTime::parse_prefix(&pattern[start..end], &input[offset..]) else { break };
        offset += used;
    }
    offset
}

fn date_prefix(pattern: &str, input: &str, zone: TimeZone) -> std::result::Result<(i64, usize), usize> {
    let input = clock_input(pattern, input);
    let spec = clock_pattern(pattern, false);
    let (mut fields, used) = BrokenDownTime::parse_prefix(spec.as_ref(), input.as_ref())
        .map_err(|_| failed_at(&spec, &input))?;
    if fields.year().is_none() { fields.set_year(Some(1970)).map_err(|_| used)?; }
    if fields.day_of_year().is_none() {
        if fields.month().is_none() { fields.set_month(Some(1)).map_err(|_| used)?; }
        if fields.day().is_none() { fields.set_day(Some(1)).map_err(|_| used)?; }
    }
    let zone = fields.offset().map_or(zone, TimeZone::fixed);
    let at = fields.to_datetime().and_then(|dt| dt.to_zoned(zone)).map_err(|_| used)?;
    Ok((at.timestamp().as_millisecond(), used))
}

impl Execution<'_> {
    pub(super) fn parse_date(&mut self, formatter: Value, args: &[Value]) -> Result<Value> {
        let text = self.text(arg(args, 0)?)?;
        let pos = args.get(1).copied();
        if pos == Some(Value::Null) { return Err(Fault::null()); }
        let start = match pos { Some(p) => self.field(p, "index").int()?, None => 0 };
        let mut input = text;
        let mut skip = start;
        while skip > 0 && let Some(ch) = input.chars().next() {
            skip -= ch.len_utf16() as i32;
            input = &input[ch.len_utf8()..];
        }
        let spec = self.text(formatter)?;
        let zone = self.zone_rules(self.field(formatter, "zone"))?;
        let parsed = if skip == 0 { date_prefix(spec, input, zone) } else { Err(0) };
        match parsed {
            Ok((millis, used)) if used > 0 => {
                if let Some(pos) = pos {
                    let end = start + utf16_len(&input[..used]) as i32;
                    self.put(pos, "index", Value::Int(end))?;
                }
                self.date_value(DATE, millis)
            }
            _ => {
                let index = start + utf16_len(&input[..parsed.err().unwrap_or_default()]) as i32;
                let Some(pos) = pos else { return Err(Fault::new("java/text/ParseException", "unparseable date")); };
                self.put(pos, "errorIndex", Value::Int(index))?;
                Ok(Value::Null)
            }
        }
    }
}
