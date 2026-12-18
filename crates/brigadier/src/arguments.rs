use crate::error::{BuiltIn, SyntaxError};
use crate::reader::StringReader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringKind {
    Word,
    Phrase,
    Greedy,
}

pub fn hex_color(text: &str) -> Option<i32> {
    if !matches!(text.len(), 3 | 6) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let width = text.len() / 3;
    let mut color = 0xff;
    for channel in text.as_bytes().chunks_exact(width) {
        let value = i32::from_str_radix(std::str::from_utf8(channel).ok()?, 16).ok()?;
        color = (color << 8) | if width == 1 { value * 17 } else { value };
    }
    Some(color)
}

pub fn parse_integer<M: From<BuiltIn>>(
    reader: &mut StringReader,
    min: i32,
    max: i32,
) -> Result<i32, SyntaxError<M>> {
    let start = reader.cursor();
    let found = reader.read_int()?;
    let error = if found < min {
        BuiltIn::IntegerTooLow { found, min }
    } else if found > max {
        BuiltIn::IntegerTooHigh { found, max }
    } else {
        return Ok(found);
    };
    reader.set_cursor(start);
    Err(SyntaxError::at(error, reader))
}

pub fn parse_long<M: From<BuiltIn>>(
    reader: &mut StringReader,
    min: i64,
    max: i64,
) -> Result<i64, SyntaxError<M>> {
    let start = reader.cursor();
    let found = reader.read_long()?;
    let error = if found < min {
        BuiltIn::LongTooLow { found, min }
    } else if found > max {
        BuiltIn::LongTooHigh { found, max }
    } else {
        return Ok(found);
    };
    reader.set_cursor(start);
    Err(SyntaxError::at(error, reader))
}

pub fn parse_float<M: From<BuiltIn>>(
    reader: &mut StringReader,
    min: f32,
    max: f32,
) -> Result<f32, SyntaxError<M>> {
    let start = reader.cursor();
    let found = reader.read_float()?;
    let error = if found < min {
        BuiltIn::FloatTooLow { found, min }
    } else if found > max {
        BuiltIn::FloatTooHigh { found, max }
    } else {
        return Ok(found);
    };
    reader.set_cursor(start);
    Err(SyntaxError::at(error, reader))
}

pub fn parse_double<M: From<BuiltIn>>(
    reader: &mut StringReader,
    min: f64,
    max: f64,
) -> Result<f64, SyntaxError<M>> {
    let start = reader.cursor();
    let found = reader.read_double()?;
    let error = if found < min {
        BuiltIn::DoubleTooLow { found, min }
    } else if found > max {
        BuiltIn::DoubleTooHigh { found, max }
    } else {
        return Ok(found);
    };
    reader.set_cursor(start);
    Err(SyntaxError::at(error, reader))
}

pub fn parse_string<M: From<BuiltIn>>(
    reader: &mut StringReader,
    kind: StringKind,
) -> Result<String, SyntaxError<M>> {
    match kind {
        StringKind::Greedy => {
            let text = reader.remaining().to_owned();
            reader.set_cursor(reader.total_length());
            Ok(text)
        }
        StringKind::Word => Ok(reader.read_unquoted_string().to_owned()),
        StringKind::Phrase => reader.read_string(),
    }
}
