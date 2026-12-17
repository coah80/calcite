use std::sync::OnceLock;

use calcite_codec::DataResult;
use calcite_nbt::{Compound, Tag};
pub use calcite_snbt::parse_snbt;

pub type TextCodec = for<'a> fn(&'a Tag) -> DataResult<'a, Tag>;

static CODEC: OnceLock<TextCodec> = OnceLock::new();

pub fn install_codec(codec: TextCodec) {
    let _ = CODEC.set(codec);
}

pub fn stored(tag: &Tag) -> DataResult<'_, Tag> {
    match CODEC.get() {
        Some(codec) => codec(tag),
        None => validated(tag),
    }
}

pub fn validated(tag: &Tag) -> DataResult<'_, Tag> {
    if valid(tag) {
        DataResult::Success(tag.clone())
    } else {
        DataResult::error(move || format!("Not a text component: {tag}"))
    }
}

pub fn valid(tag: &Tag) -> bool {
    match tag {
        Tag::String(_) => true,
        Tag::List(items) => !items.is_empty() && items.iter().all(valid),
        Tag::Compound(compound) => has_contents(compound) && valid_extra(compound),
        _ => false,
    }
}

fn valid_extra(compound: &Compound) -> bool {
    match compound.get("extra") {
        None => true,
        Some(Tag::List(items)) => !items.is_empty() && items.iter().all(valid),
        Some(_) => false,
    }
}

fn has_contents(compound: &Compound) -> bool {
    let string = |key: &str| compound.string(key).is_some();
    match compound.get("type") {
        Some(Tag::String(kind)) => match kind.as_str() {
            "text" => string("text"),
            "translatable" => string("translate"),
            "keybind" => string("keybind"),
            "score" => compound.compound("score").is_some(),
            "selector" => string("selector"),
            "nbt" => string("nbt"),
            "object" => string("sprite") || compound.get("player").is_some(),
            _ => false,
        },
        Some(_) => false,
        None => {
            ["text", "translate", "keybind", "selector", "nbt", "sprite"]
                .iter()
                .any(|key| string(key))
                || compound.compound("score").is_some()
                || compound.get("player").is_some()
        }
    }
}

pub fn canonical(tag: &Tag) -> Tag {
    match tag {
        Tag::List(items) if !items.is_empty() => {
            let mut first = expanded(canonical(&items[0]));
            let mut extra = match first.remove("extra") {
                Some(Tag::List(extra)) => extra,
                _ => Vec::new(),
            };
            extra.extend(items[1..].iter().map(canonical));
            first.insert("extra".to_owned(), Tag::List(extra));
            Tag::Compound(java_ordered(&first))
        }
        Tag::Compound(compound) => {
            let mut compound = compound.clone();
            if let Some(Tag::List(extra)) = compound.get("extra") {
                let extra = extra.iter().map(canonical).collect();
                compound.insert("extra".to_owned(), Tag::List(extra));
            }
            collapsed(compound)
        }
        other => other.clone(),
    }
}

fn expanded(tag: Tag) -> Compound {
    match tag {
        Tag::Compound(compound) => compound,
        Tag::String(text) => {
            let mut compound = Compound::new();
            compound.insert("text".to_owned(), Tag::String(text));
            compound
        }
        _ => Compound::new(),
    }
}

fn collapsed(compound: Compound) -> Tag {
    match (compound.len(), compound.get("text")) {
        (1, Some(Tag::String(text))) => Tag::String(text.clone()),
        _ => Tag::Compound(java_ordered(&compound)),
    }
}

fn java_ordered(compound: &Compound) -> Compound {
    let mut ordered = Compound::new();
    for (key, value) in compound.iter_java_order() {
        ordered.insert(key.to_owned(), value.clone());
    }
    ordered
}
