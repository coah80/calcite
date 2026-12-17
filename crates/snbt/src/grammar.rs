use calcite_java_core::uuid::uuid_from_string;
use calcite_nbt::{Compound, Tag};

use crate::Problem;
use crate::numbers::{IntegerLiteral, Width, can_start_number, float_literal, integer_literal};
use crate::state::{Hint, State};
use crate::strings::{is_quote, quoted, unquoted};

const INVALID_ARRAY_ELEMENT_TYPE: &str = "snbt.parser.invalid_array_element_type";
const INVALID_UNQUOTED_START: &str = "snbt.parser.invalid_unquoted_start";
const NO_SUCH_OPERATION: &str = "snbt.parser.no_such_operation";
const EMPTY_KEY: &str = "snbt.parser.empty_key";
const EXPECTED_STRING_UUID: &str = "snbt.parser.expected_string_uuid";
const EXPECTED_NUMBER_OR_BOOLEAN: &str = "snbt.parser.expected_number_or_boolean";
const SEPARATOR: &[char] = &[','];
const KEY_SEPARATOR: &[char] = &[':'];
const ARRAY_SEPARATOR: &[char] = &[';'];
const MAP_OPEN: &[char] = &['{'];
const MAP_CLOSE: &[char] = &['}'];
const LIST_OPEN: &[char] = &['['];
const LIST_CLOSE: &[char] = &[']'];
const ARGUMENTS_OPEN: &[char] = &['('];
const ARGUMENTS_CLOSE: &[char] = &[')'];
const TRUE: &str = "true";
const FALSE: &str = "false";
const BOOL: &str = "bool";
const UUID: &str = "uuid";
pub const BUILTINS: [&str; 4] = [FALSE, TRUE, BOOL, UUID];
const ARRAY_PREFIXES: [(&[char], ArrayKind); 3] = [
    (&['B'], ArrayKind::Byte),
    (&['L'], ArrayKind::Long),
    (&['I'], ArrayKind::Int),
];

#[derive(Debug, Clone, Copy)]
enum ArrayKind {
    Byte,
    Int,
    Long,
}

impl ArrayKind {
    fn width(self, element: Option<Width>) -> Option<Width> {
        match (self, element) {
            (ArrayKind::Byte, None | Some(Width::Byte)) => Some(Width::Byte),
            (ArrayKind::Int, None) => Some(Width::Int),
            (ArrayKind::Int, Some(width @ (Width::Byte | Width::Short | Width::Int))) => Some(width),
            (ArrayKind::Long, None) => Some(Width::Long),
            (ArrayKind::Long, Some(width)) => Some(width),
            _ => None,
        }
    }

    fn create(self, entries: &[IntegerLiteral]) -> Result<Tag, Problem> {
        let mut values = Vec::with_capacity(entries.len());
        for entry in entries {
            let width = self
                .width(entry.width())
                .ok_or(Problem::Plain(INVALID_ARRAY_ELEMENT_TYPE))?;
            values.push(entry.value(width)?);
        }
        Ok(match self {
            ArrayKind::Byte => Tag::ByteArray(values.iter().map(|value| *value as i8).collect()),
            ArrayKind::Int => Tag::IntArray(values.iter().map(|value| *value as i32).collect()),
            ArrayKind::Long => Tag::LongArray(values),
        })
    }
}

enum Body<'a> {
    Array(ArrayKind, Vec<IntegerLiteral<'a>>),
    List(Vec<Tag>),
}

pub fn literal(state: &mut State) -> Option<Tag> {
    if !state.enter() {
        return None;
    }
    let value = any_literal(state);
    state.leave();
    value
}

fn any_literal(state: &mut State) -> Option<Tag> {
    let mark = state.cursor;
    if state.lookahead(can_start_number) {
        if let Some(value) = float_literal(state) {
            return Some(value);
        }
        if let Some(integer) = integer_literal(state) {
            return match integer.tag() {
                Ok(tag) => Some(tag),
                Err(problem) => {
                    state.fail(problem);
                    state.cursor = mark;
                    None
                }
            };
        }
    }
    if state.lookahead(is_quote) {
        return quoted(state).map(Tag::String);
    }
    if state.lookahead(|c| MAP_OPEN.contains(&c)) {
        return map_literal(state);
    }
    if state.lookahead(|c| LIST_OPEN.contains(&c)) {
        return list_literal(state);
    }
    unquoted_or_builtin(state)
}

fn separated<'a, T>(state: &mut State<'a>, element: fn(&mut State<'a>) -> Option<T>) -> Vec<T> {
    let mut elements = Vec::new();
    loop {
        if !elements.is_empty() && !state.character(SEPARATOR) {
            break;
        }
        let Some(value) = element(state) else {
            break;
        };
        elements.push(value);
    }
    elements
}

fn map_literal(state: &mut State) -> Option<Tag> {
    let mark = state.cursor;
    if !state.character(MAP_OPEN) {
        return None;
    }
    let entries = separated(state, map_entry);
    if !state.character(MAP_CLOSE) {
        state.cursor = mark;
        return None;
    }
    let mut compound = Compound::new();
    for (key, value) in entries {
        compound.insert(key, value);
    }
    Some(Tag::Compound(compound))
}

fn map_entry(state: &mut State) -> Option<(String, Tag)> {
    let mark = state.cursor;
    let key = quoted(state).or_else(|| unquoted(state).map(str::to_owned))?;
    if !state.character(KEY_SEPARATOR) {
        state.cursor = mark;
        return None;
    }
    let Some(value) = literal(state) else {
        state.cursor = mark;
        return None;
    };
    if key.is_empty() {
        state.fail(Problem::Plain(EMPTY_KEY));
        state.cursor = mark;
        return None;
    }
    Some((key, value))
}

fn list_literal(state: &mut State) -> Option<Tag> {
    let mark = state.cursor;
    if !state.character(LIST_OPEN) {
        return None;
    }
    let body = match array_body(state) {
        Some((kind, entries)) => Body::Array(kind, entries),
        None => Body::List(separated(state, literal)),
    };
    if !state.character(LIST_CLOSE) {
        state.cursor = mark;
        return None;
    }
    match body {
        Body::List(list) => Some(Tag::List(list)),
        Body::Array(kind, entries) => match kind.create(&entries) {
            Ok(tag) => Some(tag),
            Err(problem) => {
                state.fail(problem);
                state.cursor = mark;
                None
            }
        },
    }
}

fn array_body<'a>(state: &mut State<'a>) -> Option<(ArrayKind, Vec<IntegerLiteral<'a>>)> {
    let mark = state.cursor;
    let kind = ARRAY_PREFIXES
        .into_iter()
        .find_map(|(chars, kind)| state.character(chars).then_some(kind))?;
    if !state.character(ARRAY_SEPARATOR) {
        state.cursor = mark;
        return None;
    }
    Some((kind, separated(state, integer_literal)))
}

fn arguments(state: &mut State) -> Option<Vec<Tag>> {
    let mark = state.cursor;
    if !state.character(ARGUMENTS_OPEN) {
        return None;
    }
    let list = separated(state, literal);
    if !state.character(ARGUMENTS_CLOSE) {
        state.cursor = mark;
        return None;
    }
    Some(list)
}

fn unquoted_or_builtin(state: &mut State) -> Option<Tag> {
    let mark = state.cursor;
    let contents = unquoted(state)?;
    let arguments = arguments(state);
    let result = if contents.starts_with(can_start_number) {
        Err((Hint::Builtins, Problem::Plain(INVALID_UNQUOTED_START)))
    } else {
        builtin(contents, arguments).map_err(|problem| (Hint::None, problem))
    };
    match result {
        Ok(tag) => Some(tag),
        Err((hint, problem)) => {
            state.store(state.cursor, hint, problem);
            state.cursor = mark;
            None
        }
    }
}

fn builtin(contents: &str, arguments: Option<Vec<Tag>>) -> Result<Tag, Problem> {
    let Some(arguments) = arguments else {
        return Ok(if contents.eq_ignore_ascii_case(TRUE) {
            Tag::Byte(1)
        } else if contents.eq_ignore_ascii_case(FALSE) {
            Tag::Byte(0)
        } else {
            Tag::String(contents.to_owned())
        });
    };
    match (contents, arguments.as_slice()) {
        (BOOL, [argument]) => number(argument)
            .map(|value| Tag::Byte(i8::from(value != 0.0)))
            .ok_or(Problem::Plain(EXPECTED_NUMBER_OR_BOOLEAN)),
        (UUID, [argument]) => match argument {
            Tag::String(text) => uuid_from_string(text)
                .map(Tag::from_uuid)
                .ok_or(Problem::Plain(EXPECTED_STRING_UUID)),
            _ => Err(Problem::Plain(EXPECTED_STRING_UUID)),
        },
        _ => Err(Problem::With(NO_SUCH_OPERATION, format!("{contents}/{}", arguments.len()))),
    }
}

fn number(tag: &Tag) -> Option<f64> {
    match tag {
        Tag::Byte(value) => Some(f64::from(*value)),
        Tag::Short(value) => Some(f64::from(*value)),
        Tag::Int(value) => Some(f64::from(*value)),
        Tag::Long(value) => Some(*value as f64),
        Tag::Float(value) => Some(f64::from(*value)),
        Tag::Double(value) => Some(*value),
        _ => None,
    }
}

