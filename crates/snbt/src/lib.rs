mod grammar;
mod numbers;
mod state;
mod strings;

use calcite_brigadier::{StringReader, SyntaxError};
use calcite_nbt::Tag;

use state::{Hint, State};

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Literal(&'static [char]),
    Plain(&'static str),
    With(&'static str, String),
    TooDeep,
    Unrecognized,
}

impl Problem {
    pub fn expected(chars: &[char]) -> String {
        chars.iter().map(char::to_string).collect::<Vec<_>>().join("|")
    }
}

pub fn parse_snbt(text: &str) -> Result<Tag, String> {
    let mut reader = StringReader::new(text);
    let tag = parse::<Problem>(&mut reader).map_err(|error| format!("{:?}", error.message))?;
    reader.skip_whitespace();
    if reader.can_read() {
        return Err(format!("Trailing data in {text}"));
    }
    Ok(tag)
}

pub fn parse<M: From<Problem>>(reader: &mut StringReader) -> Result<Tag, SyntaxError<M>> {
    let mut state = State::new(reader.string(), reader.cursor());
    if let Some(tag) = grammar::literal(&mut state) {
        reader.set_cursor(state.cursor);
        return Ok(tag);
    }
    let (cursor, problem) = match state.errors() {
        Some((cursor, entries)) => (cursor, entries[0].problem.clone()),
        None => (state.cursor, Problem::Unrecognized),
    };
    let mut at = *reader;
    at.set_cursor(cursor);
    Err(SyntaxError::at(M::from(problem), &at))
}

pub fn suggestions(input: &str, start: usize) -> Option<(usize, Vec<String>)> {
    let mut state = State::new(input, start);
    if grammar::literal(&mut state).is_some() {
        state.finish();
    }
    let (cursor, entries) = state.errors()?;
    let values = entries
        .iter()
        .flat_map(|entry| match entry.hint {
            Hint::None => Vec::new(),
            Hint::Chars(chars) => chars.iter().map(char::to_string).collect(),
            Hint::Builtins => grammar::BUILTINS.iter().map(|name| (*name).to_owned()).collect(),
        })
        .collect();
    Some((cursor, values))
}
