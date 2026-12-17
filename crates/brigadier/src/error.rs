use std::ops::{Deref, DerefMut};

use calcite_java_core::character::utf16_len;

use crate::reader::StringReader;

pub const CONTEXT_AMOUNT: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub enum BuiltIn {
    DoubleTooLow { found: f64, min: f64 },
    DoubleTooHigh { found: f64, max: f64 },
    FloatTooLow { found: f32, min: f32 },
    FloatTooHigh { found: f32, max: f32 },
    IntegerTooLow { found: i32, min: i32 },
    IntegerTooHigh { found: i32, max: i32 },
    LongTooLow { found: i64, min: i64 },
    LongTooHigh { found: i64, max: i64 },
    LiteralIncorrect { expected: String },
    ExpectedStartOfQuote,
    ExpectedEndOfQuote,
    InvalidEscape { character: String },
    InvalidBool { value: String },
    InvalidInt { value: String },
    ExpectedInt,
    InvalidLong { value: String },
    ExpectedLong,
    InvalidDouble { value: String },
    ExpectedDouble,
    InvalidFloat { value: String },
    ExpectedFloat,
    ExpectedBool,
    ExpectedSymbol { symbol: String },
    UnknownCommand,
    UnknownArgument,
    ExpectedArgumentSeparator,
    ParseException { message: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyntaxError<M>(Box<SyntaxFields<M>>);

#[derive(Debug, Clone, PartialEq)]
pub struct SyntaxFields<M> {
    pub message: M,
    pub context: Option<ErrorContext>,
}

impl<M> Deref for SyntaxError<M> {
    type Target = SyntaxFields<M>;

    fn deref(&self) -> &SyntaxFields<M> {
        &self.0
    }
}

impl<M> DerefMut for SyntaxError<M> {
    fn deref_mut(&mut self) -> &mut SyntaxFields<M> {
        &mut self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorContext {
    pub input: String,
    pub cursor: usize,
}

impl ErrorContext {
    pub fn cursor_utf16(&self) -> usize {
        utf16_len(&self.input[..self.cursor])
    }

    pub fn position_text(&self) -> String {
        let units: Vec<u16> = self.input.encode_utf16().collect();
        let position = self.cursor_utf16();
        let cursor = units.len().min(position);
        let ellipsis = if cursor > CONTEXT_AMOUNT { "..." } else { "" };
        let before = String::from_utf16_lossy(&units[cursor.saturating_sub(CONTEXT_AMOUNT)..cursor]);
        format!(" at position {position}: {ellipsis}{before}<--[HERE]")
    }
}

impl<M> SyntaxError<M> {
    pub fn new(message: impl Into<M>) -> SyntaxError<M> {
        SyntaxError::of(message.into(), None)
    }

    pub fn at(message: impl Into<M>, reader: &StringReader) -> SyntaxError<M> {
        let context = ErrorContext {
            input: reader.string().to_owned(),
            cursor: reader.cursor(),
        };
        SyntaxError::of(message.into(), Some(context))
    }

    pub fn of(message: M, context: Option<ErrorContext>) -> SyntaxError<M> {
        SyntaxError(Box::new(SyntaxFields { message, context }))
    }

    pub fn into_fields(self) -> SyntaxFields<M> {
        *self.0
    }

    pub fn map<N>(self, convert: impl FnOnce(M) -> N) -> SyntaxError<N> {
        let fields = self.into_fields();
        SyntaxError::of(convert(fields.message), fields.context)
    }
}
