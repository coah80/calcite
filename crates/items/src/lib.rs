mod behavior;
mod bundle;
mod check;
mod collection_matches;
mod collections;
mod components;
mod containers;
mod custom;
mod decode;
mod dispense;
mod dyes;
mod mutable_contents;
pub mod enchanting;
mod fireworks;
mod hash;
mod instruments;
mod json_length;
mod kinetic;
mod matching;
mod modifiers;
mod numbers;
mod offers;
mod particles;
mod patch;
mod prototypes;
mod read;
mod registries;
mod schema;
mod stack;
mod sulfur_content;
mod template;
mod text;
mod to_nbt;
mod uses;
mod value;
mod wear;
mod write;

use calcite_codec::DataResult;
use calcite_nbt::Tag;

const ITEMS: &str = "minecraft:item";

pub use behavior::{EquipSound, Equippable};
pub use bundle::{Bundle, can_be_in_bundle};
pub use decode::{Context, Stored};
pub use dispense::DispenseHolder;
pub use dyes::mix_dyes;
pub use enchanting::compatible as enchantments_compatible;
pub use fireworks::Fireworks;
pub use instruments::Instrument;
pub use kinetic::{KineticCondition, KineticWeapon};
pub use matching::{ItemTest, decode_count, decode_predicate, item_predicate};
pub use json_length::json_length;
pub use modifiers::Modifier;
pub use offers::{ItemCost, MerchantOffer, decode_exact_components, decode_offers, decode_offers_reported, encode_offers, write_offers};
pub use mutable_contents::MutableContents;
pub use particles::{decode_particle, decode_typed_particle, encode_typed_particle, write_particle};
pub use stack::{EquipmentSlot, ItemStack, hash_for_sync};
pub use template::{Logger, install_logger, validated as validated_template};
pub use uses::{BlocksAttacks, ConsumeEffect, ConsumeListener, Consumable, EffectSet, Food, PotionContents, SoundRef, StewEffect, UseCooldown, optional_sound, sound_ref};
pub mod hashing {
    pub use crate::hash::{DialogHasher, boolean, install_dialog_hasher, list, map, nbt, patch, string, template_entries, text};
}
pub use text::{TextCodec, canonical as canonical_text, install_codec as install_text_codec, validated as validated_text};
pub use value::{Patch, Value};

pub fn component_id(name: &str) -> Option<u16> {
    components::id_of(name)
}

pub fn component_name(id: u16) -> &'static str {
    components::component(id).name
}

pub fn is_persistent(id: u16) -> bool {
    components::component(id).persistent
}

pub fn persistent_components() -> impl Iterator<Item = &'static str> {
    components::all().filter(|component| component.persistent).map(|component| component.name)
}

pub fn decode_component<'a>(context: &dyn Context, id: u16, tag: &'a Tag) -> DataResult<'a, Value> {
    decode::decode(context, components::component(id).schema, tag)
}

pub fn decode_mob_effects<'a>(context: &dyn Context, tag: &'a Tag) -> DataResult<'a, Value> {
    decode::decode(context, &components::shared::MOB_EFFECTS, tag)
}

pub fn decode_trim_pattern(tag: &Tag) -> DataResult<'_, Value> {
    decode::decode(&Stored, &components::TRIM_PATTERN, tag)
}

pub fn encode_trim_pattern(value: &Value) -> Tag {
    to_nbt::to_nbt(&components::TRIM_PATTERN, value)
}

pub fn read_trim_pattern(reader: &mut calcite_protocol::Reader) -> Result<Value, calcite_protocol::DecodeError> {
    read::read(&components::TRIM_PATTERN, reader)
}

pub fn write_trim_pattern(value: &Value, out: &mut Vec<u8>) {
    write::write(&components::TRIM_PATTERN, value, out)
}

pub fn encode_component(id: u16, value: &Value) -> Tag {
    to_nbt::to_nbt(components::component(id).schema, value)
}

pub fn decode_component_map(context: &dyn Context, tag: &Tag) -> Vec<(u16, Value)> {
    match patch::decode(context, tag, true).result_or_partial() {
        Some(Value::Patch(map)) => map.0.into_iter().filter_map(|(id, value)| Some((id, value?))).collect(),
        _ => Vec::new(),
    }
}

pub fn component_map_error(context: &dyn Context, tag: &Tag) -> Option<String> {
    patch::decode(context, tag, true).into_result().err()
}

pub fn decode_patch<'a>(context: &dyn Context, tag: &'a Tag) -> DataResult<'a, Patch> {
    patch::decode(context, tag, false).map(|value| match value {
        Value::Patch(patch) => patch,
        _ => Patch::default(),
    })
}

pub fn wire_patch_bytes(patch: &Patch) -> Vec<u8> {
    let mut out = Vec::new();
    patch::write(patch, false, &mut out);
    out
}

pub fn wire_component_bytes(id: u16, value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    patch::write_component(components::component(id), value, &mut out);
    out
}

pub fn encode_component_map(map: &[(u16, Value)]) -> Tag {
    patch::to_nbt(&Patch(map.iter().map(|(id, value)| (*id, Some(value.clone()))).collect()))
}

pub fn item_tag(tag: &str) -> Option<Vec<u32>> {
    registries::tag_entries(ITEMS, tag)
}

pub fn registry_tag(registry: &str, tag: &str) -> Option<Vec<u32>> {
    registries::tag_entries(registry, tag)
}

pub fn check() -> Result<(), String> {
    components::check()?;
    particles::check()?;
    prototypes::check()
}
