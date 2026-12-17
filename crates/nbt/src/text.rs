use crate::{Compound, Tag};
use calcite_java_core::gson::Json;

const COMPONENT_FIELDS: [&str; 30] = [
    "text", "translate", "fallback", "with", "keybind", "score", "name", "objective", "selector", "nbt", "interpret",
    "plain", "separator", "entity", "storage", "atlas", "sprite", "extra", "color", "shadow_color", "bold", "italic",
    "underlined", "strikethrough", "obfuscated", "click_event", "hover_event", "insertion", "font", "action",
];

pub fn component_json(tag: &Tag) -> Json {
    match tag {
        Tag::Byte(value) => Json::Bool(*value != 0),
        Tag::Short(value) => Json::Int(i64::from(*value)),
        Tag::Int(value) => Json::Int(i64::from(*value)),
        Tag::Long(value) => Json::Int(*value),
        Tag::String(text) => Json::Text(text.clone()),
        Tag::List(items) => Json::Array(items.iter().map(component_json).collect()),
        Tag::Compound(compound) => {
            let mut fields: Vec<(String, Json)> = compound.iter().map(|(key, value)| (key.to_owned(), component_json(value))).collect();
            fields.sort_by_key(|(key, _)| COMPONENT_FIELDS.iter().position(|known| known == key).unwrap_or(COMPONENT_FIELDS.len()));
            Json::Object(fields)
        }
        other => Json::Text(other.to_string()),
    }
}

const TEXT: &str = "text";
const EXTRA: &str = "extra";

pub struct Text {
    fields: Vec<(&'static str, Tag)>,
    siblings: Vec<Tag>,
}

impl Text {
    pub fn literal(text: &str) -> Text {
        Self::content(TEXT,Tag::String(text.to_owned()))
    }

    pub fn content(key:&'static str,value:Tag)->Text{
        Text {
            fields: vec![(key, value)],
            siblings: Vec::new(),
        }
    }

    pub fn empty() -> Text {
        Text::literal("")
    }

    pub fn translatable(key: &str, args: Vec<Tag>) -> Text {
        let mut fields = vec![("translate", Tag::String(key.to_owned()))];
        if !args.is_empty() {
            fields.push(("with", Tag::List(args)));
        }
        Text {
            fields,
            siblings: Vec::new(),
        }
    }

    pub fn with(mut self, key: &'static str, value: Tag) -> Text {
        match self.fields.iter_mut().find(|(name, _)| *name == key) {
            Some((_, slot)) => *slot = value,
            None => self.fields.push((key, value)),
        }
        self
    }

    pub fn color(self, color: &str) -> Text {
        self.with("color", Tag::String(color.to_owned()))
    }

    pub fn italic(self) -> Text {
        self.with("italic", Tag::Byte(1))
    }

    pub fn bold(self) -> Text {
        self.with("bold", Tag::Byte(1))
    }

    pub fn underlined(self) -> Text {
        self.with("underlined", Tag::Byte(1))
    }

    pub fn suggest_command(self, command: &str) -> Text {
        let event = compound(vec![
            ("action", Tag::String("suggest_command".to_owned())),
            ("command", Tag::String(command.to_owned())),
        ]);
        self.with("click_event", event)
    }

    pub fn open_url(self, url: &str) -> Text {
        let event = compound(vec![
            ("action", Tag::String("open_url".to_owned())),
            ("url", Tag::String(url.to_owned())),
        ]);
        self.with("click_event", event)
    }

    pub fn copy_to_clipboard(self, value: &str) -> Text {
        let event = compound(vec![
            ("action", Tag::String("copy_to_clipboard".to_owned())),
            ("value", Tag::String(value.to_owned())),
        ]);
        self.with("click_event", event)
    }

    pub fn hover_text(self, text: Tag) -> Text {
        let event = compound(vec![("action", Tag::String("show_text".to_owned())), ("value", text)]);
        self.with("hover_event", event)
    }

    pub fn hover_event(self, event: Tag) -> Text {
        self.with("hover_event", event)
    }

    pub fn insertion(self, text: &str) -> Text {
        self.with("insertion", Tag::String(text.to_owned()))
    }

    pub fn append(mut self, sibling: Tag) -> Text {
        self.siblings.push(sibling);
        self
    }

    pub fn into_tag(self) -> Tag {
        let plain = self.siblings.is_empty() && self.fields.len() == 1 && self.fields[0].0 == TEXT;
        let mut fields = self.fields;
        if plain {
            return fields.pop().expect("a literal has its text").1;
        }
        if !self.siblings.is_empty() {
            fields.push((EXTRA, Tag::List(self.siblings)));
        }
        compound(fields)
    }
}

pub fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    let mut compound = Compound::new();
    for (key, value) in entries {
        compound.insert(key.to_owned(), value);
    }
    Tag::Compound(compound.into_java_order())
}
