use serde_json::Value;
use crate::{Compound, Tag};

pub fn json_to_tag(value: &Value) -> Tag {
    match value {
        Value::Null => Tag::String(String::new()),
        Value::Bool(flag) => Tag::Byte(i8::from(*flag)),
        Value::Number(number) => match number.as_i64().map(i32::try_from) {
            Some(Ok(int)) => Tag::Int(int),
            Some(Err(_)) => Tag::Long(number.as_i64().unwrap_or_default()),
            None => Tag::Double(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => Tag::String(text.clone()),
        Value::Array(items) => Tag::List(items.iter().map(json_to_tag).collect()),
        Value::Object(fields) => {
            let mut compound = Compound::new();
            for (key, value) in fields {
                compound.insert(key.clone(), json_to_tag(value));
            }
            Tag::Compound(compound)
        }
    }
}
