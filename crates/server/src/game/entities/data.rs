use calcite_data::data_serializers;
use calcite_data::data_serializers::{BLOCK_STATE, OPTIONAL_COMPONENT};
use calcite_data::{DataDefault, entity_data_layout, registry};
use calcite_items::{ItemStack, Patch, Stored, Value, component_id, decode_component, wire_component_bytes};
use calcite_protocol::play::{self, EntityValue};

use super::item::encoded;
use crate::world::{registry_entries, registry_id};

const ANY_HOLDER: &str = "minecraft:any";
const PROFILE_COMPONENT: &str = "minecraft:profile";

pub const FLAGS: u8 = 0;
const AIR: u8 = 1;
pub const CUSTOM_NAME: u8 = 2;
pub const CUSTOM_NAME_VISIBLE: u8 = 3;
pub const SILENT: u8 = 4;
pub const NO_GRAVITY: u8 = 5;
pub const POSE: u8 = 6;
pub const TICKS_FROZEN: u8 = 7;
pub const ON_FIRE_FLAG: u8 = 0;
pub const SHIFT_KEY_FLAG: u8 = 1;
pub const SPRINTING_FLAG: u8 = 3;
pub const SWIMMING_FLAG: u8 = 4;
pub const INVISIBLE_FLAG: u8 = 5;
pub const GLOWING_FLAG: u8 = 6;
const MAX_AIR: i32 = 300;
const ITEMS: &str = "minecraft:item";
const EMPTY_STACK: &str = "empty";
pub const STANDING: i32 = 0;
pub const CROUCHING: i32 = 5;
const DYING: i32 = 7;

#[derive(Clone, Copy, Default)]
struct Mark {
    replaced: bool,
    dirty: bool,
}

fn is_default(value: &EntityValue, initial: &EntityValue, mark: Mark) -> bool {
    match value {
        EntityValue::Item(_) => !mark.replaced,
        _ => same(value, initial),
    }
}

fn same(first: &EntityValue, second: &EntityValue) -> bool {
    let bits = |values: &[f32], others: &[f32]| values.iter().zip(others).all(|(value, other)| value.to_bits() == other.to_bits());
    match (first, second) {
        (EntityValue::Float(value), EntityValue::Float(other)) => value.to_bits() == other.to_bits(),
        (EntityValue::Floats3(kind, values), EntityValue::Floats3(other_kind, others)) => kind == other_kind && bits(values, others),
        (EntityValue::Floats4(kind, values), EntityValue::Floats4(other_kind, others)) => kind == other_kind && bits(values, others),
        _ => first == second,
    }
}

pub struct SynchedData {
    values: Vec<EntityValue>,
    initial: Vec<EntityValue>,
    marks: Vec<Mark>,
    dirty: bool,
}

impl SynchedData {
    pub fn base() -> SynchedData {
        let mut data = SynchedData {
            values: Vec::new(),
            initial: Vec::new(),
            marks: Vec::new(),
            dirty: false,
        };
        data.define(EntityValue::Byte(0));
        data.define(EntityValue::Int(MAX_AIR));
        data.define(EntityValue::Name(None));
        data.define(EntityValue::Bool(false));
        data.define(EntityValue::Bool(false));
        data.define(EntityValue::Bool(false));
        data.define(EntityValue::Pose(STANDING));
        data.define(EntityValue::Int(0));
        data
    }

    pub fn of_type(kind: usize) -> Option<SynchedData> {
        let mut data = SynchedData {
            values: Vec::new(),
            initial: Vec::new(),
            marks: Vec::new(),
            dirty: false,
        };
        for slot in entity_data_layout(kind) {
            data.define(default_value(slot.serializer, slot.default)?);
        }
        Some(data)
    }

    pub fn define(&mut self, value: EntityValue) {
        self.initial.push(value.clone());
        self.values.push(value);
        self.marks.push(Mark::default());
    }

    pub fn redefine(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        self.initial[index] = value.clone();
        self.values[index] = value;
    }

    pub fn initial(&self, index: u8) -> &EntityValue {
        &self.initial[usize::from(index)]
    }

    pub fn get(&self, index: u8) -> &EntityValue {
        &self.values[usize::from(index)]
    }

    pub fn set(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        let colored = matches!(&value, EntityValue::Particles(particles) if particles.iter().any(|particle| particle.color.is_some()));
        if matches!(value, EntityValue::Item(_) | EntityValue::Particle(_)) || colored || !same(&self.values[index], &value) {
            self.values[index] = value;
            self.marks[index] = Mark { replaced: true, dirty: true };
            self.dirty = true;
        }
    }

    pub fn set_unsent(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        self.values[index] = value;
        self.marks[index].replaced = true;
    }

    pub fn replace(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        self.values[index] = value;
        self.marks[index] = Mark { replaced: true, dirty: true };
        self.dirty = true;
    }

    pub fn flag(&self, flag: u8) -> bool {
        matches!(self.get(FLAGS), EntityValue::Byte(flags) if flags & 1 << flag != 0)
    }

    pub fn set_flag(&mut self, flag: u8, on: bool) {
        let EntityValue::Byte(flags) = *self.get(FLAGS) else {
            unreachable!("the shared flags are a byte");
        };
        let flags = if on { flags | 1 << flag } else { flags & !(1 << flag) };
        self.set(FLAGS, EntityValue::Byte(flags));
    }

    pub fn boolean(&self, index: u8) -> bool {
        matches!(self.get(index), EntityValue::Bool(true))
    }

    pub fn byte(&self, index: u8) -> u8 {
        match self.get(index) {
            EntityValue::Byte(value) => *value,
            _ => 0,
        }
    }

    pub fn int(&self, index: u8) -> i32 {
        match self.get(index) {
            EntityValue::Int(value) => *value,
            _ => 0,
        }
    }

    pub fn set_standing(&mut self) {
        self.set(POSE, EntityValue::Pose(STANDING));
    }

    pub fn set_dying(&mut self) {
        self.set(POSE, EntityValue::Pose(DYING));
    }

    pub fn pose(&self) -> i32 {
        match self.get(POSE) {
            EntityValue::Pose(pose) => *pose,
            _ => STANDING,
        }
    }

    pub fn crouching(&self) -> bool {
        self.pose() == CROUCHING
    }

    pub fn sprinting(&self) -> bool {
        self.flag(SPRINTING_FLAG)
    }

    pub fn swimming(&self) -> bool {
        self.flag(SWIMMING_FLAG)
    }

    pub fn set_pose(&mut self, pose: i32) {
        self.set(POSE, EntityValue::Pose(pose));
    }

    pub fn air(&self) -> i32 {
        self.int(AIR)
    }

    pub fn set_air(&mut self, air: i32) {
        self.set(AIR, EntityValue::Int(air));
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn pack_dirty(&mut self, entity_id: i32) -> Option<Vec<u8>> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let mut values = Vec::new();
        for (index, (mark, value)) in self.marks.iter_mut().zip(&self.values).enumerate() {
            if mark.dirty {
                mark.dirty = false;
                values.push((index as u8, value));
            }
        }
        Some(play::set_entity_values(entity_id, &values))
    }

    pub fn pairing(&self, entity_id: i32) -> Option<Vec<u8>> {
        let values: Vec<(u8, &EntityValue)> = self
            .values
            .iter()
            .zip(&self.initial)
            .zip(&self.marks)
            .enumerate()
            .filter(|(_, ((value, initial), mark))| !is_default(value, initial, **mark))
            .map(|(index, ((value, _), _))| (index as u8, value))
            .collect();
        (!values.is_empty()).then(|| play::set_entity_values(entity_id, &values))
    }
}

fn villager_default(text: &str) -> Option<[i32; 3]> {
    let parts: Vec<&str> = text.split(' ').collect();
    let [type_registry, kind, profession_registry, profession, level] = parts.as_slice() else {
        return None;
    };
    let id = |registry: &str, name: &str| calcite_data::registry(registry)?.id_of(name).map(|id| id as i32);
    Some([id(type_registry, kind)?, id(profession_registry, profession)?, level.parse().ok()?])
}

pub fn default_stack(name: &str) -> Option<ItemStack> {
    if name == EMPTY_STACK {
        return Some(ItemStack::new(0, 0, Patch::default()));
    }
    let item = registry(ITEMS)?.id_of(name)?;
    Some(ItemStack::new(item as u32, 1, Patch::default()))
}

pub fn profile_component() -> u16 {
    component_id(PROFILE_COMPONENT).expect("vanilla has the profile component")
}

pub fn empty_profile() -> Value {
    decode_component(&Stored, profile_component(), &calcite_nbt::Tag::Compound(calcite_nbt::Compound::new()))
        .into_result()
        .expect("an empty compound is a profile")
}

pub fn profile_value(profile: &Value) -> EntityValue {
    EntityValue::Raw(i32::from(data_serializers::RESOLVABLE_PROFILE), wire_component_bytes(profile_component(), profile))
}

pub fn holder_wire(serializer: u8, id: i32) -> i32 {
    if serializer == data_serializers::PAINTING_VARIANT { id + 1 } else { id }
}

fn default_value(serializer: u8, default: DataDefault) -> Option<EntityValue> {
    let wire = i32::from(serializer);
    Some(match default {
        DataDefault::Byte(value) => EntityValue::Byte(value),
        DataDefault::Int(value) => EntityValue::Int(value),
        DataDefault::Float(value) => EntityValue::Float(value),
        DataDefault::Bool(value) => EntityValue::Bool(value),
        DataDefault::Empty if serializer == OPTIONAL_COMPONENT => EntityValue::Name(None),
        DataDefault::Empty => EntityValue::Empty(wire),
        DataDefault::Id(value) if serializer == data_serializers::POSE => EntityValue::Pose(value),
        DataDefault::Id(value) if serializer == BLOCK_STATE => EntityValue::BlockState(value),
        DataDefault::Id(value) => EntityValue::Id(wire, value),
        DataDefault::Holder(registry, ANY_HOLDER) => EntityValue::Id(wire, registry_entries(registry).filter(|entries| !entries.is_empty()).map(|_| holder_wire(serializer, 0))?),
        DataDefault::Holder(registry, key) => EntityValue::Id(wire, holder_wire(serializer, registry_id(registry, key)?)),
        DataDefault::Opaque(text) if serializer == data_serializers::VILLAGER_DATA => EntityValue::Villager(wire, villager_default(text)?),
        DataDefault::Item(name) => EntityValue::Item(encoded(&default_stack(name)?)),
        DataDefault::Floats3(values) => EntityValue::Floats3(wire, values),
        DataDefault::Floats4(values) => EntityValue::Floats4(wire, values),
        DataDefault::Text(text) if serializer == data_serializers::STRING => EntityValue::Text(wire, text.to_owned()),
        DataDefault::Text(text) if serializer == data_serializers::COMPONENT => EntityValue::Component(wire, calcite_nbt::Tag::String(text.to_owned())),
        DataDefault::Component(snbt) if serializer == OPTIONAL_COMPONENT => EntityValue::Name(Some(calcite_snbt::parse_snbt(snbt).ok()?)),
        DataDefault::Opaque(_) if serializer == data_serializers::RESOLVABLE_PROFILE => profile_value(&empty_profile()),
        DataDefault::Long(value) => super::wire_values::long_value(value),
        DataDefault::Text(_)
        | DataDefault::Component(_)
        | DataDefault::BlockPos(_)
        | DataDefault::Opaque(_) => return None,
    })
}
