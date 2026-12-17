use std::fmt::{self, Display, Formatter, Write};

use calcite_java_core::number::{double_to_string, float_to_string};

use crate::quote::quote_and_escape;
use crate::tag::{Compound, Tag, unsigned_zero, unsigned_zero_f32};

const TRUE: &str = "true";
const FALSE: &str = "false";

impl Display for Tag {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Tag::Byte(value) => write!(out, "{value}b"),
            Tag::Short(value) => write!(out, "{value}s"),
            Tag::Int(value) => write!(out, "{value}"),
            Tag::Long(value) => write!(out, "{value}L"),
            Tag::Float(value) => write!(out, "{}f", float_to_string(unsigned_zero_f32(*value))),
            Tag::Double(value) => write!(out, "{}d", double_to_string(unsigned_zero(*value))),
            Tag::String(value) => out.write_str(&quote_and_escape(value)),
            Tag::ByteArray(values) => array(out, "[B;", values.iter().map(|value| format!("{value}B"))),
            Tag::IntArray(values) => array(out, "[I;", values.iter().map(i32::to_string)),
            Tag::LongArray(values) => array(out, "[L;", values.iter().map(|value| format!("{value}L"))),
            Tag::List(values) => array(out, "[", values.iter().map(Tag::to_string)),
            Tag::Compound(compound) => compound.fmt(out),
        }
    }
}

impl Display for Compound {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        let mut entries: Vec<(Vec<u16>, &str, &Tag)> =
            self.iter().map(|(key, tag)| (key.encode_utf16().collect(), key, tag)).collect();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        out.write_char('{')?;
        for (index, (_, key, tag)) in entries.into_iter().enumerate() {
            if index != 0 {
                out.write_char(',')?;
            }
            if plain_key(key) {
                out.write_str(key)?;
            } else {
                out.write_str(&quote_and_escape(key))?;
            }
            write!(out, ":{tag}")?;
        }
        out.write_char('}')
    }
}

fn array(out: &mut Formatter<'_>, open: &str, values: impl Iterator<Item = String>) -> fmt::Result {
    out.write_str(open)?;
    for (index, value) in values.enumerate() {
        if index != 0 {
            out.write_char(',')?;
        }
        out.write_str(&value)?;
    }
    out.write_char(']')
}

pub fn plain_key(key: &str) -> bool {
    let mut chars = key.chars();
    let starts_plain = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || matches!(first, '.' | '_'));
    starts_plain
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        && !key.eq_ignore_ascii_case(TRUE)
        && !key.eq_ignore_ascii_case(FALSE)
}
