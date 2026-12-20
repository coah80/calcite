use calcite_data::entity_data_ids::{TAMABLE_ANIMAL_DATA_FLAGS_ID, TAMABLE_ANIMAL_DATA_OWNERUUID_ID};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::super::combat::uuid_of;
use crate::game::entities::data::SynchedData;
use crate::game::entities::wire_values::{reference_of, reference_value};

const SITTING_POSE: u8 = 1;
const TAME: u8 = 4;
const OWNER: &str = "Owner";
const SITTING: &str = "Sitting";
const TAMING_EVENT: u8 = 7;
const FAILED_TAMING_EVENT: u8 = 6;

#[derive(Default)]
pub struct Pet {
    pub ordered_to_sit: bool,
}

fn set_flag(data: &mut SynchedData, flag: u8, on: bool) {
    let flags = data.byte(TAMABLE_ANIMAL_DATA_FLAGS_ID);
    let flags = if on { flags | flag } else { flags & !flag };
    data.set(TAMABLE_ANIMAL_DATA_FLAGS_ID, EntityValue::Byte(flags));
}

pub fn is_tame(data: &SynchedData) -> bool {
    data.byte(TAMABLE_ANIMAL_DATA_FLAGS_ID) & TAME != 0
}

pub fn set_tame_flag(data: &mut SynchedData, tame: bool) {
    set_flag(data, TAME, tame);
}

pub fn in_sitting_pose(data: &SynchedData) -> bool {
    data.byte(TAMABLE_ANIMAL_DATA_FLAGS_ID) & SITTING_POSE != 0
}

pub fn set_in_sitting_pose(data: &mut SynchedData, sitting: bool) {
    set_flag(data, SITTING_POSE, sitting);
}

pub fn owner(data: &SynchedData) -> Option<u128> {
    reference_of(data.get(TAMABLE_ANIMAL_DATA_OWNERUUID_ID))
}

pub fn set_owner(data: &mut SynchedData, owner: Option<u128>) {
    data.set(TAMABLE_ANIMAL_DATA_OWNERUUID_ID, reference_value(owner));
}

pub fn adopt(entity: &mut crate::game::entities::entity::Entity, owner: u128) {
    if super::super::state(entity).and_then(|mob| mob.kind.pet()).is_some() {
        set_owner(&mut entity.data, Some(owner));
    }
}

pub fn taming_event(tamed: bool) -> u8 {
    if tamed { TAMING_EVENT } else { FAILED_TAMING_EVENT }
}

impl Pet {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(owner) = owner(data) {
            put(OWNER, Tag::from_uuid(owner));
        }
        if is_tame(data) && owner(data).is_none() { put("Tame", Tag::Byte(1)); }
        put(SITTING, Tag::Byte(i8::from(self.ordered_to_sit)));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) -> bool {
        let owner = uuid_of(tag.get(OWNER));
        set_owner(data, owner);
        set_tame_flag(data, owner.is_some() || tag.boolean("Tame").unwrap_or(false));
        self.ordered_to_sit = tag.boolean(SITTING).unwrap_or(false);
        set_in_sitting_pose(data, self.ordered_to_sit);
        is_tame(data)
    }
}
