use std::fmt::Write;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub pretty: bool,
    pub html_safe: bool,
}

pub fn push_string(out: &mut String, value: &str, html_safe: bool) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '<' | '>' | '&' | '=' | '\'' if html_safe => push_unicode_escape(out, character),
            '\u{0}'..='\u{1f}' | '\u{2028}' | '\u{2029}' => push_unicode_escape(out, character),
            _ => out.push(character),
        }
    }
    out.push('"');
}

fn push_unicode_escape(out: &mut String, character: char) {
    write!(out, "\\u{:04x}", u32::from(character)).expect("String writes never fail");
}

pub fn to_string(value: &Json, style: Style) -> String {
    let mut out = String::new();
    write_value(&mut out, value, style, 0);
    out
}

fn write_value(out: &mut String, value: &Json, style: Style, depth: usize) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Json::Int(value) => write!(out, "{value}").expect("String writes never fail"),
        Json::Text(value) => push_string(out, value, style.html_safe),
        Json::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                separate(out, style, depth + 1, index > 0);
                write_value(out, value, style, depth + 1);
            }
            close(out, style, depth, !values.is_empty(), ']');
        }
        Json::Object(fields) => {
            out.push('{');
            let present = fields.iter().filter(|(_, value)| *value != Json::Null);
            let mut written = 0;
            for (name, value) in present {
                separate(out, style, depth + 1, written > 0);
                push_string(out, name, style.html_safe);
                out.push_str(if style.pretty { ": " } else { ":" });
                write_value(out, value, style, depth + 1);
                written += 1;
            }
            close(out, style, depth, written > 0, '}');
        }
    }
}

fn separate(out: &mut String, style: Style, depth: usize, after_first: bool) {
    if after_first {
        out.push(',');
    }
    if style.pretty {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
}

fn close(out: &mut String, style: Style, depth: usize, non_empty: bool, bracket: char) {
    if style.pretty && non_empty {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
    out.push(bracket);
}
