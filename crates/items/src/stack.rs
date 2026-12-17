use calcite_nbt::Tag;
use calcite_protocol::play::HashedItem;
use calcite_protocol::{DecodeError, Reader, write_varint};

use crate::components::shared::{EQUIPMENT_SLOT, ITEM, PATCH, STACK_COUNT, TEMPLATE, TEMPLATE_MAP, UNSIGNED_BYTE};
use crate::components::{self, id_of};
use crate::decode::{Context, Stored, decode};
use calcite_codec::DataResult;
use crate::{hash, patch, read};
use crate::schema::{Preset, Schema, always, defaulted, inline, required};
use crate::to_nbt::to_nbt;
use crate::value::{Patch, Value};

const CHARGED_PROJECTILES: &str = "minecraft:charged_projectiles";
pub(crate) const NO_BUNDLE_SELECTION: i32 = -1;
const UNCHECKED: &str = "com.google.common.util.concurrent.UncheckedExecutionException";
const ILLEGAL_ARGUMENT: &str = "java.lang.IllegalArgumentException";

#[derive(Clone, Debug)]
pub struct ItemStack {
    pub item: u32,
    pub count: i32,
    pub patch: Patch,
    pub(crate) bundle_selection: i32,
}

impl PartialEq for ItemStack {
    fn eq(&self, other: &ItemStack) -> bool {
        self.item == other.item && self.count == other.count && self.patch.same_entries(&other.patch)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EquipmentSlot {
    #[default]
    MainHand,
    Feet,
    Legs,
    Chest,
    Head,
    OffHand,
    Body,
    Saddle,
}

impl EquipmentSlot {
    pub const VALUES: [EquipmentSlot; 8] = [
        EquipmentSlot::MainHand,
        EquipmentSlot::OffHand,
        EquipmentSlot::Feet,
        EquipmentSlot::Legs,
        EquipmentSlot::Chest,
        EquipmentSlot::Head,
        EquipmentSlot::Body,
        EquipmentSlot::Saddle,
    ];

    pub(crate) fn from_index(index: u16) -> EquipmentSlot {
        EQUIPMENT_SLOTS[usize::from(index)]
    }

    pub fn name(self) -> &'static str {
        match self {
            EquipmentSlot::MainHand => "mainhand",
            EquipmentSlot::Feet => "feet",
            EquipmentSlot::Legs => "legs",
            EquipmentSlot::Chest => "chest",
            EquipmentSlot::Head => "head",
            EquipmentSlot::OffHand => "offhand",
            EquipmentSlot::Body => "body",
            EquipmentSlot::Saddle => "saddle",
        }
    }
}

const EQUIPMENT_SLOTS: [EquipmentSlot; 8] = [
    EquipmentSlot::MainHand,
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
    EquipmentSlot::OffHand,
    EquipmentSlot::Body,
    EquipmentSlot::Saddle,
];

pub fn hash_for_sync(id: u16, value: &Value) -> Result<i32, String> {
    let component = components::component(id);
    if component.persistent {
        return Ok(hash::component(id, value));
    }
    let failure = format!("Failed to hash {}=>{}: Component of type {} is not encodable", component.name, transient_text(component.schema, value), component.name);
    Err(format!("{UNCHECKED}: {ILLEGAL_ARGUMENT}: {failure}
Caused by: {ILLEGAL_ARGUMENT}: {failure}"))
}

fn transient_text(schema: &Schema, value: &Value) -> String {
    match (schema, value) {
        (_, Value::Unit) => "INSTANCE".to_owned(),
        (_, Value::Int(number)) => number.to_string(),
        (Schema::Enum(names, _), Value::Enum(index)) => names[*index as usize].0.to_uppercase(),
        (_, other) => unreachable!("transient components hold a unit, an int or an enum, not {other:?}"),
    }
}

pub(crate) static STACK: Schema = Schema::Record(&[
    required("id", &ITEM),
    always("count", &STACK_COUNT, Preset::Int(1)),
    defaulted("components", &PATCH, Preset::EmptyPatch),
]);

static SLOTTED: Schema = Schema::Record(&[
    always("Slot", &UNSIGNED_BYTE, Preset::Int(0)),
    inline(&STACK),
]);

static EQUIPMENT: Schema = Schema::Map {
    key: &EQUIPMENT_SLOT,
    value: &STACK,
};

impl ItemStack {
    pub fn decode(tag: &Tag) -> Option<ItemStack> {
        ItemStack::decode_reported(tag).result_or_partial()
    }

    pub fn decode_reported(tag: &Tag) -> DataResult<'_, ItemStack> {
        decode(&Stored, &STACK, tag).map(ItemStack::from_value)
    }

    pub fn decode_template_map<'a>(context: &dyn Context, tag: &'a Tag) -> DataResult<'a, ItemStack> {
        decode(context, &TEMPLATE_MAP, tag).map(ItemStack::from_value)
    }

    pub fn decode_template(tag: &Tag) -> Option<ItemStack> {
        decode(&Stored, &TEMPLATE, tag).result_or_partial().map(ItemStack::from_value)
    }

    pub fn decode_template_reported(tag: &Tag) -> DataResult<'_, ItemStack> {
        decode(&Stored, &TEMPLATE, tag).map(ItemStack::from_value)
    }

    pub fn decode_error(tag: &Tag) -> Option<String> {
        match decode(&Stored, &STACK, tag) {
            DataResult::Success(_) => None,
            DataResult::Error(message, _) => Some(message.render()),
        }
    }

    pub fn decode_slotted_reported(tag: &Tag) -> (Option<(u8, ItemStack)>, Option<String>) {
        match decode(&Stored, &SLOTTED, tag) {
            DataResult::Success(value) => (Some(slotted(value)), None),
            DataResult::Error(message, partial) => (partial.map(slotted), Some(message.render())),
        }
    }

    pub fn decode_slotted(tag: &Tag) -> Option<(u8, ItemStack)> {
        let Value::Record(mut fields) = decode(&Stored, &SLOTTED, tag).result_or_partial()? else {
            unreachable!("a slotted stack is a record");
        };
        let stack = ItemStack::from_value(fields.pop().expect("the stack follows the slot"));
        let Some(Value::Int(slot)) = fields.pop() else {
            unreachable!("a slot is an unsigned byte");
        };
        Some((slot as u8, stack))
    }

    pub fn decode_equipment(tag: &Tag) -> Vec<(EquipmentSlot, ItemStack)> {
        let Some(Value::Map(entries)) = decode(&Stored, &EQUIPMENT, tag).result_or_partial() else {
            return Vec::new();
        };
        entries
            .into_iter()
            .map(|(slot, stack)| match slot {
                Value::Enum(index) => (EQUIPMENT_SLOTS[usize::from(index)], ItemStack::from_value(stack)),
                _ => unreachable!("equipment keys are slots"),
            })
            .collect()
    }

    pub fn encode_template(&self) -> Tag {
        to_nbt(&TEMPLATE, &self.to_value())
    }

    pub fn encode(&self) -> Tag {
        to_nbt(&STACK, &self.to_value())
    }

    pub fn encode_slotted(slot: u8, stack: &ItemStack) -> Tag {
        let fields = vec![Value::Int(i32::from(slot)), stack.to_value()];
        to_nbt(&SLOTTED, &Value::Record(fields)).into_java_order()
    }

    pub fn encode_equipment(entries: &[(EquipmentSlot, &ItemStack)]) -> Tag {
        let entries = entries
            .iter()
            .map(|(slot, stack)| {
                let index = EQUIPMENT_SLOTS
                    .iter()
                    .position(|known| known == slot)
                    .expect("every slot has a name");
                (Value::Enum(index as u16), stack.to_value())
            })
            .collect();
        to_nbt(&EQUIPMENT, &Value::Map(entries))
    }

    pub(crate) fn to_value(&self) -> Value {
        Value::Record(vec![
            Value::Reference(self.item),
            Value::Int(self.count),
            Value::Patch(self.patch.clone()),
        ])
    }

    pub fn component(&self, name: &str) -> Option<&Value> {
        self.component_by_id(id_of(name).expect("vanilla has this component"))
    }

    pub fn component_by_id(&self, id: u16) -> Option<&Value> {
        crate::behavior::component_of(self.item, &self.patch, id)
    }

    pub fn write_optional(stack: Option<&ItemStack>, out: &mut Vec<u8>) {
        let Some(stack) = stack else {
            write_varint(out, 0);
            return;
        };
        write_varint(out, stack.count);
        write_varint(out, stack.item as i32);
        patch::write(&stack.patch, false, out);
    }

    fn read_optional_inner(reader: &mut Reader, delimited: bool) -> Result<Option<ItemStack>, DecodeError> {
        let count = reader.varint()?;
        if count <= 0 {
            return Ok(None);
        }
        let item = read::item(reader)?;
        let patch = read::patch(reader, false, delimited)?;
        let stack = ItemStack::new(item, count, patch);
        Ok((!stack.is_empty()).then_some(stack))
    }

    pub fn read_optional(reader: &mut Reader) -> Result<Option<ItemStack>, DecodeError> {
        Self::read_optional_inner(reader, false)
    }

    pub fn read_untrusted(bytes: &[u8]) -> Result<Option<ItemStack>, DecodeError> {
        let mut reader = Reader::new(bytes);
        let stack = Self::read_optional_inner(&mut reader, true)?;
        reader.finish()?;
        let Some(stack) = stack else {
            return Ok(None);
        };
        if !decode(&Stored, &STACK, &stack.encode()).is_success() {
            return Err(DecodeError::BadNbt);
        }
        Ok(Some(stack))
    }

    pub fn write_untrusted(stack: Option<&ItemStack>, out: &mut Vec<u8>) {
        let Some(stack) = stack else {
            write_varint(out, 0);
            return;
        };
        write_varint(out, stack.count);
        write_varint(out, stack.item as i32);
        let added: Vec<(u16, &Value)> = stack.patch.0.iter().filter_map(|(id, value)| Some((*id, value.as_ref()?))).collect();
        write_varint(out, added.len() as i32);
        write_varint(out, (stack.patch.0.len() - added.len()) as i32);
        for (id, value) in added {
            write_varint(out, i32::from(id));
            let mut bytes = Vec::new();
            patch::write_component(components::component(id), value, &mut bytes);
            write_varint(out, bytes.len() as i32);
            out.extend_from_slice(&bytes);
        }
        for (id, value) in &stack.patch.0 {
            if value.is_none() {
                write_varint(out, i32::from(*id));
            }
        }
    }

    pub fn from_wire_patch(item: u32, count: i32, patch: &[u8]) -> Result<ItemStack, DecodeError> {
        let mut reader = Reader::new(patch);
        let patch = read::patch(&mut reader, false, false)?;
        reader.finish()?;
        Ok(ItemStack::new(item, count, patch))
    }

    pub fn read_wire_patch(reader: &mut Reader) -> Result<Patch, DecodeError> {
        read::patch(reader, false, false)
    }

    pub fn wire_patch(patch: &[u8]) -> Result<Patch, DecodeError> {
        let mut reader = Reader::new(patch);
        let patch = read::patch(&mut reader, false, false)?;
        reader.finish()?;
        Ok(patch)
    }

    pub fn apply_components(&mut self, patch: &Patch) {
        let mut merged = std::mem::take(&mut self.patch);
        for (id, value) in &patch.0 {
            if ItemStack::touches_bundle(*id) {
                self.bundle_selection = NO_BUNDLE_SELECTION;
            }
            match merged.0.iter_mut().find(|(existing, _)| existing == id) {
                Some((_, slot)) => *slot = value.clone(),
                None => merged.0.push((*id, value.clone())),
            }
        }
        self.patch = ItemStack::new(self.item, self.count, merged).patch;
    }

    pub fn set_component(&mut self, name: &str, value: Value) {
        let id = id_of(name).expect("vanilla has this component");
        self.apply_components(&Patch(vec![(id, Some(value))]));
    }

    pub fn charged_projectiles(&self) -> Vec<ItemStack> {
        match self.component(CHARGED_PROJECTILES) {
            Some(Value::List(items)) => items.iter().map(ItemStack::from_template).collect(),
            _ => Vec::new(),
        }
    }

    pub fn set_charged_projectiles(&mut self, projectiles: &[ItemStack]) {
        let items = projectiles.iter().filter(|stack| !stack.is_empty()).map(ItemStack::to_value).collect();
        self.set_component(CHARGED_PROJECTILES, Value::List(items));
    }

    pub fn remove_component(&mut self, name: &str) {
        let id = id_of(name).expect("vanilla has this component");
        self.apply_components(&Patch(vec![(id, None)]));
    }

    pub fn transmute_copy(&self, item: u32, count: i32) -> ItemStack {
        ItemStack::new(item, count, self.patch.clone())
    }

    pub fn hashed(&self) -> HashedItem {
        HashedItem {
            item: self.item as i32,
            count: self.count,
            added: self
                .patch
                .0
                .iter()
                .filter_map(|(id, value)| Some((i32::from(*id), hash::component(*id, value.as_ref()?))))
                .collect(),
            removed: self
                .patch
                .0
                .iter()
                .filter(|(_, value)| value.is_none())
                .map(|(id, _)| i32::from(*id))
                .collect(),
        }
    }

    pub fn matches_hashed(stack: Option<&ItemStack>, hashed: Option<&HashedItem>) -> Result<bool, String> {
        let (stack, hashed) = match (stack, hashed) {
            (None, None) => return Ok(true),
            (Some(stack), Some(hashed)) => (stack, hashed),
            _ => return Ok(false),
        };
        if hashed.count != stack.count || hashed.item != stack.item as i32 {
            return Ok(false);
        }
        let removed: Vec<i32> = stack.patch.0.iter().filter(|(_, value)| value.is_none()).map(|(id, _)| i32::from(*id)).collect();
        if removed.len() != hashed.removed.len() || removed.iter().any(|id| !hashed.removed.contains(id)) {
            return Ok(false);
        }
        let added: Vec<(u16, &Value)> = stack.patch.0.iter().filter_map(|(id, value)| Some((*id, value.as_ref()?))).collect();
        if added.len() != hashed.added.len() {
            return Ok(false);
        }
        for (id, value) in added {
            let Some((_, sent)) = hashed.added.iter().find(|(component, _)| *component == i32::from(id)) else {
                return Ok(false);
            };
            if *sent != hash_for_sync(id, value)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn from_value(value: Value) -> ItemStack {
        let Value::Record(fields) = value else {
            unreachable!("a stack is a record");
        };
        match <[Value; 3]>::try_from(fields) {
            Ok([Value::Reference(item), Value::Int(count), Value::Patch(patch)]) => ItemStack::new(item, count, patch),
            _ => unreachable!("a stack holds an item, a count and a patch"),
        }
    }
}

fn slotted(value: Value) -> (u8, ItemStack) {
    let Value::Record(mut fields) = value else {
        unreachable!("a slotted stack is a record");
    };
    let stack = ItemStack::from_value(fields.pop().expect("the stack follows the slot"));
    let Some(Value::Int(slot)) = fields.pop() else {
        unreachable!("a slot is an unsigned byte");
    };
    (slot as u8, stack)
}
