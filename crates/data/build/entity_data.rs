use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use crate::extractor::Extraction;

pub const EXTRACTION: Extraction = Extraction { source: "build/EntityDataLayouts.java", outputs: &["entity_data.json"] };
const EMPTY: &str = "empty";

fn float(bits: &str) -> String {
    let bits: i32 = bits.parse().expect("floats are exported as bits");
    format!("f32::from_bits({}u32)", bits as u32)
}

fn floats(text: &str) -> Vec<String> {
    text.split(' ').map(float).collect()
}

fn default(serializer: &str, text: &str) -> String {
    let opaque = || format!("DataDefault::Opaque({text:?})");
    match serializer {
        "BYTE" => format!("DataDefault::Byte({text})"),
        "INT" => format!("DataDefault::Int({text})"),
        "LONG" => format!("DataDefault::Long({text})"),
        "FLOAT" => format!("DataDefault::Float({})", float(text)),
        "BOOLEAN" => format!("DataDefault::Bool({text})"),
        "STRING" | "COMPONENT" => format!("DataDefault::Text({text:?})"),
        "OPTIONAL_COMPONENT" if text.starts_with("some ") => format!("DataDefault::Component({:?})", &text["some ".len()..]),
        "ITEM_STACK" if text == EMPTY => "DataDefault::Empty".to_owned(),
        "ITEM_STACK" => format!("DataDefault::Item({text:?})"),
        "ROTATIONS" | "VECTOR3" => format!("DataDefault::Floats3([{}])", floats(text).join(",")),
        "QUATERNION" => format!("DataDefault::Floats4([{}])", floats(text).join(",")),
        "BLOCK_POS" => format!("DataDefault::BlockPos([{}])", text.replace(' ', ",")),
        "DIRECTION" | "POSE" | "BLOCK_STATE" | "SNIFFER_STATE" | "ARMADILLO_STATE" | "COPPER_GOLEM_STATE"
        | "WEATHERING_COPPER_STATE" | "HUMANOID_ARM" | "DYE_COLOR" => format!("DataDefault::Id({text})"),
        name if name.ends_with("_VARIANT") => match text.split_once(' ') {
            Some((registry, key)) => format!("DataDefault::Holder({registry:?}, {key:?})"),
            None => opaque(),
        },
        _ if text == EMPTY => "DataDefault::Empty".to_owned(),
        _ => opaque(),
    }
}

fn constant(owner: &str, field: &str) -> String {
    let mut name = String::new();
    for (index, character) in owner.chars().enumerate() {
        if character.is_uppercase() && index > 0 {
            name.push('_');
        }
        name.push(character.to_ascii_uppercase());
    }
    format!("{name}_{field}")
}

pub fn generate(out_dir: &Path, out: &mut String) {
    let extracted = out_dir.join(EXTRACTION.outputs[0]);
    let text = std::fs::read_to_string(&extracted).expect("the extractor wrote its output");
    let types: Vec<Value> = serde_json::from_str(&text).expect("extracted entity data layouts are JSON");
    let mut layouts = String::new();
    let mut lineages = String::new();
    let mut ids: BTreeMap<String, u64> = BTreeMap::new();
    let mut serializers: BTreeMap<String, u64> = BTreeMap::new();
    for entry in &types {
        let slots = entry["slots"]
            .as_array()
            .unwrap_or_else(|| panic!("entity type {} has no data layout: {}", entry["id"], entry["error"]));
        let lineage = entry["lineage"].as_array().unwrap_or_else(|| panic!("entity type {} has no lineage", entry["id"]));
        let names: Vec<String> = lineage.iter().map(|name| format!("{:?}", name.as_str().expect("class names are strings"))).collect();
        write!(lineages, "&[{}],", names.join(",")).expect("writing to a string");
        let mut rendered = String::new();
        for (position, slot) in slots.iter().enumerate() {
            let text = |key: &str| slot[key].as_str().unwrap_or_else(|| panic!("data slot {slot} lacks {key}"));
            let number = |key: &str| slot[key].as_u64().unwrap_or_else(|| panic!("data slot {slot} lacks {key}"));
            assert_eq!(number("index"), position as u64, "data slots are listed by index");
            let (owner, field, serializer) = (text("owner"), text("field"), number("serializer"));
            let name = constant(owner, field);
            let index = *ids.entry(name.clone()).or_insert(position as u64);
            assert_eq!(index, position as u64, "{name} has one index in every entity type");
            let serializer_name = text("serializer_name");
            serializers.insert(serializer_name.to_owned(), serializer);
            write!(
                rendered,
                "EntityDataSlot {{ owner: {owner:?}, field: {field:?}, serializer: {serializer}, serializer_name: {serializer_name:?}, default: {} }},",
                default(text("serializer_name"), text("default"))
            )
            .expect("writing to a string");
        }
        write!(layouts, "&[{rendered}],").expect("writing to a string");
    }
    writeln!(out, "pub static ENTITY_DATA: [&[EntityDataSlot]; {}] = [{layouts}];", types.len())
        .expect("writing to a string");
    writeln!(out, "pub static ENTITY_LINEAGE: [&[&str]; {}] = [{lineages}];", types.len()).expect("writing to a string");
    let constants: String = ids.iter().map(|(name, index)| format!("pub const {name}: u8 = {index};")).collect();
    writeln!(out, "pub mod entity_data_ids {{ {constants} }}").expect("writing to a string");
    let constants: String = serializers.iter().map(|(name, id)| format!("pub const {name}: u8 = {id};")).collect();
    writeln!(out, "pub mod data_serializers {{ {constants} }}").expect("writing to a string");
}
