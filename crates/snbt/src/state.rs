use calcite_java_core::character::is_whitespace;

use crate::Problem;

const MAX_DEPTH: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hint {
    None,
    Chars(&'static [char]),
    Builtins,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub hint: Hint,
    pub problem: Problem,
}

pub struct State<'a> {
    pub input: &'a str,
    pub cursor: usize,
    last_cursor: Option<usize>,
    entries: Vec<Entry>,
    depth: usize,
}

impl<'a> State<'a> {
    pub fn new(input: &'a str, cursor: usize) -> State<'a> {
        State {
            input,
            cursor,
            last_cursor: None,
            entries: Vec::new(),
            depth: 0,
        }
    }

    pub fn rest(&self) -> &'a str {
        &self.input[self.cursor..]
    }

    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub fn skip_whitespace(&mut self) {
        let skipped = self
            .rest()
            .find(|c: char| !is_whitespace(c))
            .unwrap_or(self.rest().len());
        self.cursor += skipped;
    }

    pub fn store(&mut self, cursor: usize, hint: Hint, problem: Problem) {
        self.reach(cursor);
        if self.last_cursor == Some(cursor) {
            self.entries.push(Entry { hint, problem });
        }
    }

    pub fn fail(&mut self, problem: Problem) {
        self.store(self.cursor, Hint::None, problem);
    }

    pub fn finish(&mut self) {
        self.reach(self.cursor);
    }

    fn reach(&mut self, cursor: usize) {
        if self.last_cursor.is_none_or(|last| cursor > last) {
            self.last_cursor = Some(cursor);
            self.entries.clear();
        }
    }

    pub fn errors(&self) -> Option<(usize, &[Entry])> {
        let cursor = self.last_cursor?;
        (!self.entries.is_empty()).then_some((cursor, self.entries.as_slice()))
    }

    pub fn character(&mut self, accepted: &'static [char]) -> bool {
        let mark = self.cursor;
        self.skip_whitespace();
        if let Some(found) = self.peek().filter(|c| accepted.contains(c)) {
            self.cursor += found.len_utf8();
            return true;
        }
        let cursor = self.cursor;
        self.cursor = mark;
        self.store(cursor, Hint::Chars(accepted), Problem::Literal(accepted));
        false
    }

    pub fn lookahead(&mut self, accepted: impl Fn(char) -> bool) -> bool {
        let mark = self.cursor;
        self.skip_whitespace();
        let found = self.peek().is_some_and(accepted);
        self.cursor = mark;
        found
    }

    pub fn enter(&mut self) -> bool {
        if self.depth >= MAX_DEPTH {
            self.fail(Problem::TooDeep);
            return false;
        }
        self.depth += 1;
        true
    }

    pub fn leave(&mut self) {
        self.depth -= 1;
    }
}
