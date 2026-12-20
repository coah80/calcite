mod decompose;
pub mod text;
mod transformation;

use std::cell::OnceCell;

use calcite_codec::{self as codec, DataResult, Fields};
use calcite_data::data_serializers::{QUATERNION, VECTOR3};
use calcite_data::entity_data_ids::{
    BLOCK_DISPLAY_DATA_BLOCK_STATE_ID, DISPLAY_DATA_BILLBOARD_RENDER_CONSTRAINTS_ID, DISPLAY_DATA_BRIGHTNESS_OVERRIDE_ID, DISPLAY_DATA_GLOW_COLOR_OVERRIDE_ID,
    DISPLAY_DATA_HEIGHT_ID, DISPLAY_DATA_LEFT_ROTATION_ID, DISPLAY_DATA_POS_ROT_INTERPOLATION_DURATION_ID, DISPLAY_DATA_RIGHT_ROTATION_ID,
    DISPLAY_DATA_SCALE_ID, DISPLAY_DATA_SHADOW_RADIUS_ID, DISPLAY_DATA_SHADOW_STRENGTH_ID, DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID,
    DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID, DISPLAY_DATA_TRANSLATION_ID, DISPLAY_DATA_VIEW_RANGE_ID, DISPLAY_DATA_WIDTH_ID,
    ITEM_DISPLAY_DATA_ITEM_DISPLAY_ID, ITEM_DISPLAY_DATA_ITEM_STACK_ID,
};
use calcite_data::{Block, BlockState};
use calcite_items::{ItemStack, Patch};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use self::text::TextState;
pub use self::transformation::Transformation;
use super::data::SynchedData;
use super::save::Fields as SavedFields;
use super::entity::{Behavior, Entity};
use super::item::encoded;
use super::load_codecs::named;
use super::states::{block_state, encode_state};
use super::untouched::{ITEM_KEY, TRANSFORMATION_KEY, Untouched};
use crate::game::value_input::Input;

pub const BLOCK_DISPLAY: &str = "minecraft:block_display";
pub const ITEM_DISPLAY: &str = "minecraft:item_display";
pub const TEXT_DISPLAY: &str = "minecraft:text_display";
const AIR: &str = "minecraft:air";
const BILLBOARDS: [&str; 4] = ["fixed", "vertical", "horizontal", "center"];
const ITEM_TRANSFORMS: [&str; 10] = [
    "none",
    "thirdperson_lefthand",
    "thirdperson_righthand",
    "firstperson_lefthand",
    "firstperson_righthand",
    "head",
    "gui",
    "ground",
    "fixed",
    "on_shelf",
];
const MAX_TELEPORT_DURATION: i32 = 59;
const NO_OVERRIDE: i32 = -1;
const MAX_LIGHT: i32 = 15;
const BLOCK_LIGHT_SHIFT: u32 = 4;
const SKY_LIGHT_SHIFT: u32 = 20;
const DEFAULT_VIEW_RANGE: f32 = 1.0;
const DEFAULT_SHADOW_STRENGTH: f32 = 1.0;

pub enum DisplayState {
    Block,
    Item(HeldItem),
    Text(Box<TextState>),
}

pub struct HeldItem {
    pub stack: ItemStack,
    decoded_from: Option<Tag>,
    saved: OnceCell<Tag>,
    in_place: OnceCell<bool>,
}

impl HeldItem {
    fn new(stack: ItemStack, decoded_from: Option<Tag>) -> HeldItem {
        HeldItem { stack, decoded_from, saved: OnceCell::new(), in_place: OnceCell::new() }
    }

    fn saved(&self) -> &Tag {
        self.saved.get_or_init(|| self.stack.encode())
    }

    fn encoded(&self) -> Tag {
        self.saved().clone()
    }

    pub fn reloads_in_place(&self) -> bool {
        !self.stack.is_empty() && *self.in_place.get_or_init(|| self.decoded_from.as_ref() == Some(self.saved()))
    }
}

pub fn create(name: &str) -> Option<DisplayState> {
    match name {
        BLOCK_DISPLAY => Some(DisplayState::Block),
        ITEM_DISPLAY => Some(DisplayState::Item(HeldItem::new(empty(), None))),
        TEXT_DISPLAY => Some(DisplayState::Text(Box::new(TextState::new()))),
        _ => None,
    }
}

fn empty() -> ItemStack {
    ItemStack::new(0, 0, Patch::default())
}

fn air() -> BlockState {
    Block::from_name(AIR).expect("vanilla has air").default_state()
}

pub fn set_item(entity: &mut Entity, stack: ItemStack, replaces_empty: bool) {
    place_item(entity, stack, None, replaces_empty);
}

fn place_item(entity: &mut Entity, stack: ItemStack, decoded_from: Option<Tag>, replaces_empty: bool) {
    let Behavior::Display(DisplayState::Item(held)) = &mut entity.behavior else {
        return;
    };
    let unchanged = !replaces_empty && stack.is_empty() && held.stack.is_empty();
    if !unchanged {
        entity.data.set(ITEM_DISPLAY_DATA_ITEM_STACK_ID, EntityValue::Item(encoded(&stack)));
    }
    *held = HeldItem::new(stack, decoded_from);
}

fn reload_item(entity: &mut Entity) {
    let Behavior::Display(DisplayState::Item(held)) = &entity.behavior else {
        return;
    };
    if held.stack.is_empty() {
        return;
    }
    let EntityValue::Item(wire) = entity.data.get(ITEM_DISPLAY_DATA_ITEM_STACK_ID) else {
        return;
    };
    let wire = wire.clone();
    entity.data.set(ITEM_DISPLAY_DATA_ITEM_STACK_ID, EntityValue::Item(wire));
}

fn load_item(entity: &mut Entity, input: &mut Input) {
    let tag = input.tag.get("item");
    let same = match &entity.behavior {
        Behavior::Display(DisplayState::Item(held)) => tag.is_some() && held.decoded_from.as_ref() == tag,
        _ => false,
    };
    if same {
        reload_item(entity);
        return;
    }
    let (stack, decoded_from) = match tag {
        None => (empty(), None),
        Some(tag) => match ItemStack::decode_reported(tag) {
            DataResult::Success(stack) => (stack, Some(tag.clone())),
            failed => (input.problems.read("item", tag, failed).unwrap_or_else(empty), None),
        },
    };
    place_item(entity, stack, decoded_from, false);
}

fn float(data: &SynchedData, slot: u8) -> f32 {
    match data.get(slot) {
        EntityValue::Float(value) => *value,
        _ => 0.0,
    }
}

fn floats3(data: &SynchedData, slot: u8) -> [f32; 3] {
    match data.get(slot) {
        EntityValue::Floats3(_, values) => *values,
        _ => [0.0; 3],
    }
}

fn floats4(data: &SynchedData, slot: u8) -> [f32; 4] {
    match data.get(slot) {
        EntityValue::Floats4(_, values) => *values,
        _ => [0.0; 4],
    }
}

fn name_of(names: &'static [&'static str], id: u8) -> &'static str {
    names.get(usize::from(id)).copied().unwrap_or(names[0])
}

fn saved_index(names: &[&str], id: u8) -> usize {
    if usize::from(id) < names.len() { usize::from(id) } else { 0 }
}

fn shown_state(data: &SynchedData) -> BlockState {
    match data.get(BLOCK_DISPLAY_DATA_BLOCK_STATE_ID) {
        EntityValue::BlockState(id) => u16::try_from(*id).ok().and_then(BlockState::from_id).unwrap_or_else(air),
        _ => air(),
    }
}

fn light(tag: &Tag) -> DataResult<'_, i32> {
    codec::int(tag).flat_map(|value| {
        if (0..=MAX_LIGHT).contains(&value) {
            DataResult::Success(value)
        } else {
            DataResult::error(move || format!("Value must be within range [0;{MAX_LIGHT}]: {value}"))
        }
    })
}

fn brightness(tag: &Tag) -> DataResult<'_, i32> {
    codec::map(tag).flat_map(|map| {
        let mut fields = Fields::new();
        let block = fields.take(codec::field(map, "block", light));
        let sky = fields.take(codec::field(map, "sky", light));
        fields.finish(|| Some(block? << BLOCK_LIGHT_SHIFT | sky? << SKY_LIGHT_SHIFT))
    })
}

fn encode_brightness(packed: i32) -> Tag {
    let mut tag = Compound::new();
    tag.insert("block".to_owned(), Tag::Int(packed >> BLOCK_LIGHT_SHIFT & MAX_LIGHT));
    tag.insert("sky".to_owned(), Tag::Int(packed >> SKY_LIGHT_SHIFT & MAX_LIGHT));
    Tag::Compound(tag)
}

fn set_transformation(data: &mut SynchedData, transformation: &Transformation) {
    let (vector, quaternion) = (i32::from(VECTOR3), i32::from(QUATERNION));
    data.set(DISPLAY_DATA_TRANSLATION_ID, EntityValue::Floats3(vector, transformation.translation));
    data.set(DISPLAY_DATA_LEFT_ROTATION_ID, EntityValue::Floats4(quaternion, transformation.left_rotation));
    data.set(DISPLAY_DATA_SCALE_ID, EntityValue::Floats3(vector, transformation.scale));
    data.set(DISPLAY_DATA_RIGHT_ROTATION_ID, EntityValue::Floats4(quaternion, transformation.right_rotation));
}

pub fn transformation(entity: &Entity) -> Option<Transformation> {
    matches!(entity.behavior, Behavior::Display(_)).then(|| transformation_of(&entity.data))
}

pub fn transform(entity: &mut Entity, transformation: &Transformation) -> bool {
    if !matches!(entity.behavior, Behavior::Display(_)) {
        return false;
    }
    set_transformation(&mut entity.data, transformation);
    true
}

fn transformation_of(data: &SynchedData) -> Transformation {
    Transformation {
        translation: floats3(data, DISPLAY_DATA_TRANSLATION_ID),
        left_rotation: floats4(data, DISPLAY_DATA_LEFT_ROTATION_ID),
        scale: floats3(data, DISPLAY_DATA_SCALE_ID),
        right_rotation: floats4(data, DISPLAY_DATA_RIGHT_ROTATION_ID),
    }
}

fn load_shared(data: &mut SynchedData, input: &mut Input, untouched: Untouched) {
    let transformation = if untouched.keeps(TRANSFORMATION_KEY) {
        transformation::reloaded(&transformation_of(data))
    } else {
        input.read(TRANSFORMATION_KEY, transformation::decode).unwrap_or(Transformation::IDENTITY)
    };
    set_transformation(data, &transformation);
    let duration = input.int_kept("interpolation_duration", 0, Some(data.int(DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID)));
    data.set(DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID, EntityValue::Int(duration));
    let start = input.int_or("start_interpolation", 0);
    data.replace(DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID, EntityValue::Int(start));
    let teleport = input.int_kept("teleport_duration", 0, Some(data.int(DISPLAY_DATA_POS_ROT_INTERPOLATION_DURATION_ID))).clamp(0, MAX_TELEPORT_DURATION);
    data.set(DISPLAY_DATA_POS_ROT_INTERPOLATION_DURATION_ID, EntityValue::Int(teleport));
    let kept = saved_index(&BILLBOARDS, data.byte(DISPLAY_DATA_BILLBOARD_RENDER_CONSTRAINTS_ID));
    let billboard = input.read_kept("billboard", |tag| named(tag, &BILLBOARDS), Some(kept)).unwrap_or(0);
    data.set(DISPLAY_DATA_BILLBOARD_RENDER_CONSTRAINTS_ID, EntityValue::Byte(billboard as u8));
    let floats = [
        ("view_range", DEFAULT_VIEW_RANGE, DISPLAY_DATA_VIEW_RANGE_ID),
        ("shadow_radius", 0.0, DISPLAY_DATA_SHADOW_RADIUS_ID),
        ("shadow_strength", DEFAULT_SHADOW_STRENGTH, DISPLAY_DATA_SHADOW_STRENGTH_ID),
        ("width", 0.0, DISPLAY_DATA_WIDTH_ID),
        ("height", 0.0, DISPLAY_DATA_HEIGHT_ID),
    ];
    for (name, default, slot) in floats {
        let saved = float(data, slot);
        let value = input.float_kept(name, default, if saved == 0.0 { 0.0 } else { saved });
        data.set(slot, EntityValue::Float(value));
    }
    let glow = input.int_kept("glow_color_override", NO_OVERRIDE, Some(data.int(DISPLAY_DATA_GLOW_COLOR_OVERRIDE_ID)));
    data.set(DISPLAY_DATA_GLOW_COLOR_OVERRIDE_ID, EntityValue::Int(glow));
    let packed = data.int(DISPLAY_DATA_BRIGHTNESS_OVERRIDE_ID);
    let kept = (packed != NO_OVERRIDE).then(|| (packed >> BLOCK_LIGHT_SHIFT & MAX_LIGHT) << BLOCK_LIGHT_SHIFT | (packed >> SKY_LIGHT_SHIFT & MAX_LIGHT) << SKY_LIGHT_SHIFT);
    let packed = input.read_kept("brightness", brightness, kept).unwrap_or(NO_OVERRIDE);
    data.set(DISPLAY_DATA_BRIGHTNESS_OVERRIDE_ID, EntityValue::Int(packed));
}

pub fn load(entity: &mut Entity, input: &mut Input, untouched: Untouched) {
    load_shared(&mut entity.data, input, untouched);
    match &entity.behavior {
        Behavior::Display(DisplayState::Block) => {
            let state = input.read_kept("block_state", block_state, Some(shown_state(&entity.data))).unwrap_or_else(air);
            entity.data.set(BLOCK_DISPLAY_DATA_BLOCK_STATE_ID, EntityValue::BlockState(i32::from(state.id())));
        }
        Behavior::Display(DisplayState::Item(_)) => {
            if untouched.keeps(ITEM_KEY) {
                reload_item(entity);
            } else {
                load_item(entity, input);
            }
            let kept = saved_index(&ITEM_TRANSFORMS, entity.data.byte(ITEM_DISPLAY_DATA_ITEM_DISPLAY_ID));
            let transform = input.read_kept("item_display", |tag| named(tag, &ITEM_TRANSFORMS), Some(kept)).unwrap_or(0);
            entity.data.set(ITEM_DISPLAY_DATA_ITEM_DISPLAY_ID, EntityValue::Byte(transform as u8));
        }
        Behavior::Display(DisplayState::Text(_)) => text::load(entity, input),
        _ => {}
    }
}

fn save_shared(data: &SynchedData, fields: SavedFields, put: &mut dyn FnMut(&str, Tag)) {
    if fields.wants("transformation") {
        put("transformation", transformation::encode(&transformation_of(data)));
    }
    put("billboard", Tag::String(name_of(&BILLBOARDS, data.byte(DISPLAY_DATA_BILLBOARD_RENDER_CONSTRAINTS_ID)).to_owned()));
    put("interpolation_duration", Tag::Int(data.int(DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID)));
    put("teleport_duration", Tag::Int(data.int(DISPLAY_DATA_POS_ROT_INTERPOLATION_DURATION_ID)));
    put("view_range", Tag::from_float(float(data, DISPLAY_DATA_VIEW_RANGE_ID)));
    put("shadow_radius", Tag::from_float(float(data, DISPLAY_DATA_SHADOW_RADIUS_ID)));
    put("shadow_strength", Tag::from_float(float(data, DISPLAY_DATA_SHADOW_STRENGTH_ID)));
    put("width", Tag::from_float(float(data, DISPLAY_DATA_WIDTH_ID)));
    put("height", Tag::from_float(float(data, DISPLAY_DATA_HEIGHT_ID)));
    put("glow_color_override", Tag::Int(data.int(DISPLAY_DATA_GLOW_COLOR_OVERRIDE_ID)));
    let packed = data.int(DISPLAY_DATA_BRIGHTNESS_OVERRIDE_ID);
    if packed != NO_OVERRIDE {
        put("brightness", encode_brightness(packed));
    }
}

pub fn save(entity: &Entity, fields: SavedFields, put: &mut dyn FnMut(&str, Tag)) {
    save_shared(&entity.data, fields, put);
    match &entity.behavior {
        Behavior::Display(DisplayState::Block) if fields.wants("block_state") => {
            put("block_state", encode_state(shown_state(&entity.data)));
        }
        Behavior::Display(DisplayState::Item(held)) => {
            if !held.stack.is_empty() && fields.wants("item") {
                put("item", held.encoded());
            }
            put("item_display", Tag::String(name_of(&ITEM_TRANSFORMS, entity.data.byte(ITEM_DISPLAY_DATA_ITEM_DISPLAY_ID)).to_owned()));
        }
        Behavior::Display(DisplayState::Text(_)) => text::save(entity, fields, put),
        _ => {}
    }
}
