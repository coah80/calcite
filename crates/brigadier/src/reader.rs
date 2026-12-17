use std::str::FromStr;

use calcite_java_core::character::is_whitespace;

use crate::error::{BuiltIn, SyntaxError};

const ESCAPE: char = '\\';
const DOUBLE_QUOTE: char = '"';
const SINGLE_QUOTE: char = '\'';

#[derive(Debug, Clone, Copy)]
pub struct StringReader<'a> {
    string: &'a str,
    cursor: usize,
}

impl<'a> StringReader<'a> {
    pub fn new(string: &'a str) -> StringReader<'a> {
        StringReader { string, cursor: 0 }
    }

    pub fn string(&self) -> &'a str {
        self.string
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor;
    }

    pub fn total_length(&self) -> usize {
        self.string.len()
    }

    pub fn read_so_far(&self) -> &'a str {
        &self.string[..self.cursor]
    }

    pub fn remaining(&self) -> &'a str {
        &self.string[self.cursor..]
    }

    pub fn can_read_units(&self, units: usize) -> bool {
        let mut counted = 0;
        for c in self.remaining().chars() {
            if counted >= units {
                return true;
            }
            counted += c.len_utf16();
        }
        counted >= units
    }

    pub fn can_read(&self) -> bool {
        self.cursor < self.string.len()
    }

    pub fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    pub fn peek_at(&self, offset: usize) -> Option<char> {
        self.remaining().chars().nth(offset)
    }

    pub fn read(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.cursor += c.len_utf8();
        Some(c)
    }

    pub fn skip(&mut self) {
        self.read();
    }

    pub fn is_allowed_number(c: char) -> bool {
        c.is_ascii_digit() || c == '.' || c == '-'
    }

    pub fn is_quoted_string_start(c: char) -> bool {
        c == DOUBLE_QUOTE || c == SINGLE_QUOTE
    }

    pub fn is_allowed_in_unquoted_string(c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' || c == '+'
    }

    pub fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(is_whitespace) {
            self.skip();
        }
    }

    fn read_number_text(&mut self) -> &'a str {
        let start = self.cursor;
        while self.peek().is_some_and(StringReader::is_allowed_number) {
            self.skip();
        }
        &self.string[start..self.cursor]
    }

    fn read_number<T: FromStr, M: From<BuiltIn>>(
        &mut self,
        expected: BuiltIn,
        invalid: fn(String) -> BuiltIn,
    ) -> Result<T, SyntaxError<M>> {
        let start = self.cursor;
        let number = self.read_number_text();
        if number.is_empty() {
            return Err(SyntaxError::at(expected, self));
        }
        number.parse().map_err(|_| {
            self.cursor = start;
            SyntaxError::at(invalid(number.to_owned()), self)
        })
    }

    pub fn read_int<M: From<BuiltIn>>(&mut self) -> Result<i32, SyntaxError<M>> {
        self.read_number(BuiltIn::ExpectedInt, |value| BuiltIn::InvalidInt { value })
    }

    pub fn read_long<M: From<BuiltIn>>(&mut self) -> Result<i64, SyntaxError<M>> {
        self.read_number(BuiltIn::ExpectedLong, |value| BuiltIn::InvalidLong { value })
    }

    pub fn read_double<M: From<BuiltIn>>(&mut self) -> Result<f64, SyntaxError<M>> {
        self.read_number(BuiltIn::ExpectedDouble, |value| BuiltIn::InvalidDouble { value })
    }

    pub fn read_float<M: From<BuiltIn>>(&mut self) -> Result<f32, SyntaxError<M>> {
        self.read_number(BuiltIn::ExpectedFloat, |value| BuiltIn::InvalidFloat { value })
    }

    pub fn read_unquoted_string(&mut self) -> &'a str {
        let start = self.cursor;
        while self
            .peek()
            .is_some_and(StringReader::is_allowed_in_unquoted_string)
        {
            self.skip();
        }
        &self.string[start..self.cursor]
    }

    pub fn read_quoted_string<M: From<BuiltIn>>(&mut self) -> Result<String, SyntaxError<M>> {
        let Some(next) = self.peek() else {
            return Ok(String::new());
        };
        if !StringReader::is_quoted_string_start(next) {
            return Err(SyntaxError::at(BuiltIn::ExpectedStartOfQuote, self));
        }
        self.skip();
        self.read_string_until(next)
    }

    pub fn read_string_until<M: From<BuiltIn>>(
        &mut self,
        terminator: char,
    ) -> Result<String, SyntaxError<M>> {
        let mut result = String::new();
        let mut escaped = false;
        while let Some(c) = self.read() {
            if escaped {
                if c != terminator && c != ESCAPE {
                    self.cursor -= c.len_utf8();
                    return Err(SyntaxError::at(
                        BuiltIn::InvalidEscape {
                            character: c.to_string(),
                        },
                        self,
                    ));
                }
                result.push(c);
                escaped = false;
            } else if c == ESCAPE {
                escaped = true;
            } else if c == terminator {
                return Ok(result);
            } else {
                result.push(c);
            }
        }
        Err(SyntaxError::at(BuiltIn::ExpectedEndOfQuote, self))
    }

    pub fn read_string<M: From<BuiltIn>>(&mut self) -> Result<String, SyntaxError<M>> {
        match self.peek() {
            None => Ok(String::new()),
            Some(next) if StringReader::is_quoted_string_start(next) => {
                self.skip();
                self.read_string_until(next)
            }
            Some(_) => Ok(self.read_unquoted_string().to_owned()),
        }
    }

    pub fn read_boolean<M: From<BuiltIn>>(&mut self) -> Result<bool, SyntaxError<M>> {
        let start = self.cursor;
        let value = self.read_string()?;
        match value.as_str() {
            "" => Err(SyntaxError::at(BuiltIn::ExpectedBool, self)),
            "true" => Ok(true),
            "false" => Ok(false),
            _ => {
                self.cursor = start;
                Err(SyntaxError::at(BuiltIn::InvalidBool { value }, self))
            }
        }
    }

    pub fn expect<M: From<BuiltIn>>(&mut self, c: char) -> Result<(), SyntaxError<M>> {
        if self.peek() == Some(c) {
            self.skip();
            Ok(())
        } else {
            Err(SyntaxError::at(
                BuiltIn::ExpectedSymbol {
                    symbol: c.to_string(),
                },
                self,
            ))
        }
    }
}
