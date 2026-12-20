use calcite_data::identifier;
use calcite_nbt::{Compound, Tag};
use calcite_registries::codecs::presets::LEVEL_STEM;
use calcite_registries::value::Value;
use calcite_registries::{elements, encode};
use calcite_world::Dimension;

use super::flat_settings;
use crate::log;

const PRESETS: &str = "minecraft:worldgen/world_preset";
const NORMAL: &str = "minecraft:normal";
const FLAT: &str = "minecraft:flat";
const OVERWORLD: &str = "minecraft:overworld";
const PACK_DIMENSIONS: &str = "minecraft:dimension";
const LEGACY_NAMES: [(&str, &str); 2] = [("default", NORMAL), ("largebiomes", "minecraft:large_biomes")];

fn preset(id: &str) -> Option<&'static (String, Value)> {
    elements(PRESETS).iter().find(|(name, _)| name == id)
}

fn requested(level_type: &str) -> Option<&'static (String, Value)> {
    let id = identifier::parse(level_type).or_else(|| LEGACY_NAMES.iter().find(|(legacy, _)| *legacy == level_type).map(|(_, id)| (*id).to_owned()))?;
    preset(&id)
}

pub fn dimensions(level_type: &str, generator_settings: &str, thread: &str) -> Result<Vec<Dimension>, String> {
    let default = preset(NORMAL).or_else(|| elements(PRESETS).first()).ok_or("Invalid datapack contents: can't find default preset")?;
    let (id, preset) = requested(level_type).unwrap_or_else(|| {
        log::warn_from(thread, &format!("Failed to parse level-type {level_type}, defaulting to {}", default.0));
        default
    });
    let flat = if id == FLAT { flat_settings::parse(generator_settings, thread) } else { None };
    let Value::Map(stems) = preset.at(0) else {
        return Err(format!("{id} has no dimensions"));
    };
    stems
        .iter()
        .map(|(name, stem)| {
            let mut stem = stem_compound(name.text(), stem)?;
            if name.text() == OVERWORLD
                && let Some(settings) = &flat
            {
                stem.insert("generator".to_owned(), Tag::Compound(flat_generator(settings.clone())));
            }
            Dimension::from_stem(name.text(), &stem).ok_or_else(|| format!("{id}'s dimension {} is invalid", name.text()))
        })
        .collect()
}

pub fn preset_dimension(id: &str, dimension: &str, settings:&str) -> Result<Dimension, String> {
    let (_, preset) = preset(id).ok_or_else(|| format!("unknown world preset {id}"))?;
    let Value::Map(stems) = preset.at(0) else {
        return Err(format!("{id} has no dimensions"));
    };
    let (name, stem) = stems.iter().find(|(name, _)| name.text() == dimension).ok_or_else(|| format!("{id} has no {dimension}"))?;
    let mut stem = stem_compound(name.text(), stem)?;
    if id == FLAT && !settings.trim().is_empty() {
        let settings = flat_settings::parse(settings, crate::log::SERVER_THREAD).ok_or("invalid flat generator settings")?;
        stem.insert("generator".into(), Tag::Compound(flat_generator(settings)));
    }
    Dimension::from_stem(dimension, &stem).ok_or_else(|| format!("{id}'s dimension {dimension} is invalid"))
}

fn stem_compound(name: &str, stem: &Value) -> Result<Compound, String> {
    match encode(&LEVEL_STEM, stem) {
        Tag::Compound(stem) => Ok(stem),
        _ => Err(format!("dimension {name} is not an object")),
    }
}

pub fn pack_dimensions() -> Result<Vec<Dimension>, String> {
    let mut pack = Vec::new();
    for (name, stem) in elements(PACK_DIMENSIONS) {
        let stem = stem_compound(name, stem)?;
        pack.push(Dimension::from_stem(name, &stem).ok_or_else(|| format!("dimension {name} is invalid"))?);
    }
    Ok(pack)
}

pub fn baked(saved: &[Dimension]) -> Result<Vec<Dimension>, String> {
    let pack = pack_dimensions()?;
    let mut names: Vec<&str> = Vec::new();
    for dimension in saved.iter().chain(&pack) {
        if !names.contains(&dimension.name.as_str()) {
            names.push(&dimension.name);
        }
    }
    names.sort_by_key(|name| *name != OVERWORLD);
    Ok(names
        .iter()
        .filter_map(|name| pack.iter().chain(saved).find(|dimension| dimension.name == *name).cloned())
        .collect())
}

fn flat_generator(settings: Compound) -> Compound {
    let mut generator = Compound::new();
    generator.insert("type".to_owned(), Tag::String(FLAT.to_owned()));
    generator.insert("settings".to_owned(), Tag::Compound(settings));
    generator
}
