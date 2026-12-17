use std::cmp::Ordering;

use calcite_java_core::character::compare_ignore_case;

use crate::context::{ContextBuilder, StringRange};
use crate::hash_order::hash_set_order;
use crate::tree::NodeId;

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion<M> {
    pub range: StringRange,
    pub text: String,
    pub tooltip: Option<M>,
    pub integer: Option<i32>,
}

impl<M: Clone> Suggestion<M> {
    fn expand(&self, command: &str, range: StringRange) -> Suggestion<M> {
        if range == self.range {
            return self.clone();
        }
        let mut text = String::new();
        if range.start < self.range.start {
            text.push_str(&command[range.start..self.range.start]);
        }
        text.push_str(&self.text);
        if range.end > self.range.end {
            text.push_str(&command[self.range.end..range.end]);
        }
        Suggestion {
            range,
            text,
            tooltip: self.tooltip.clone(),
            integer: None,
        }
    }
}

fn compare_ignore_case_like_brigadier<M>(a: &Suggestion<M>, b: &Suggestion<M>) -> Ordering {
    match (a.integer, b.integer) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => a.text.encode_utf16().cmp(b.text.encode_utf16()),
        (None, _) => compare_ignore_case(&a.text, &b.text),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestions<M> {
    pub range: StringRange,
    pub list: Vec<Suggestion<M>>,
}

impl<M: Clone + PartialEq> Suggestions<M> {
    pub fn empty() -> Suggestions<M> {
        Suggestions {
            range: StringRange::at(0),
            list: Vec::new(),
        }
    }

    pub fn merge(command: &str, mut input: Vec<Suggestions<M>>) -> Suggestions<M> {
        if input.len() == 1 {
            return input.remove(0);
        }
        let texts = hash_set_order(command, input.into_iter().flat_map(|suggestions| suggestions.list));
        Suggestions::create(command, texts)
    }

    pub fn create(command: &str, suggestions: Vec<Suggestion<M>>) -> Suggestions<M> {
        let (Some(start), Some(end)) = (
            suggestions.iter().map(|suggestion| suggestion.range.start).min(),
            suggestions.iter().map(|suggestion| suggestion.range.end).max(),
        ) else {
            return Suggestions::empty();
        };
        let range = StringRange::between(start, end);
        let mut list = hash_set_order(command, suggestions.iter().map(|suggestion| suggestion.expand(command, range)));
        list.sort_by(compare_ignore_case_like_brigadier);
        Suggestions { range, list }
    }

    pub fn truncate(&mut self, limit: usize) {
        self.list.truncate(limit);
    }
}

pub struct SuggestionsBuilder<'a, M> {
    input: &'a str,
    start: usize,
    remaining_lower: String,
    result: Vec<Suggestion<M>>,
}

impl<'a, M: Clone + PartialEq> SuggestionsBuilder<'a, M> {
    pub fn new(input: &'a str, start: usize) -> SuggestionsBuilder<'a, M> {
        SuggestionsBuilder {
            input,
            start,
            remaining_lower: input[start..].to_lowercase(),
            result: Vec::new(),
        }
    }

    pub fn input(&self) -> &'a str {
        self.input
    }

    pub fn start(&self) -> usize {
        self.start
    }

    pub fn remaining(&self) -> &'a str {
        &self.input[self.start..]
    }

    pub fn remaining_lower(&self) -> &str {
        &self.remaining_lower
    }

    pub fn suggest(&mut self, text: &str) {
        self.push(text, None);
    }

    pub fn suggest_with(&mut self, text: &str, tooltip: M) {
        self.push(text, Some(tooltip));
    }

    pub fn suggest_integer(&mut self, value: i32) {
        self.result.push(Suggestion {
            range: StringRange::between(self.start, self.input.len()),
            text: value.to_string(),
            tooltip: None,
            integer: Some(value),
        });
    }

    fn push(&mut self, text: &str, tooltip: Option<M>) {
        if text == self.remaining() {
            return;
        }
        self.result.push(Suggestion {
            range: StringRange::between(self.start, self.input.len()),
            text: text.to_owned(),
            tooltip,
            integer: None,
        });
    }

    pub fn add(&mut self, other: SuggestionsBuilder<M>) {
        self.result.extend(other.result);
    }

    pub fn create_offset(&self, start: usize) -> SuggestionsBuilder<'a, M> {
        SuggestionsBuilder::new(self.input, start)
    }

    pub fn build(self) -> Suggestions<M> {
        Suggestions::create(self.input, self.result)
    }
}

pub struct SuggestionContext<'c, S, V> {
    pub context: &'c ContextBuilder<S, V>,
    pub parent: NodeId,
    pub start: usize,
}

impl<S, V> ContextBuilder<S, V> {
    pub fn find_suggestion_context(&self, cursor: usize) -> SuggestionContext<'_, S, V> {
        if self.range.end < cursor {
            if let Some(child) = &self.child {
                return child.find_suggestion_context(cursor);
            }
            return match self.nodes.last() {
                Some(last) => SuggestionContext {
                    context: self,
                    parent: last.node,
                    start: last.range.end + 1,
                },
                None => SuggestionContext {
                    context: self,
                    parent: self.root,
                    start: self.range.start,
                },
            };
        }
        let mut parent = self.root;
        for node in &self.nodes {
            if node.range.start <= cursor && cursor <= node.range.end {
                return SuggestionContext {
                    context: self,
                    parent,
                    start: node.range.start,
                };
            }
            parent = node.node;
        }
        SuggestionContext {
            context: self,
            parent,
            start: self.range.start,
        }
    }
}
