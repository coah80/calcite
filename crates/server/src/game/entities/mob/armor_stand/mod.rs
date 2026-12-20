mod hurt;
mod swap;

use calcite_data::data_serializers::ROTATIONS;
use calcite_data::entity_data_ids::{
    ARMOR_STAND_DATA_BODY_POSE, ARMOR_STAND_DATA_CLIENT_FLAGS, ARMOR_STAND_DATA_HEAD_POSE, ARMOR_STAND_DATA_LEFT_ARM_POSE,
    ARMOR_STAND_DATA_LEFT_LEG_POSE, ARMOR_STAND_DATA_RIGHT_ARM_POSE, ARMOR_STAND_DATA_RIGHT_LEG_POSE,
};
use calcite_items::EquipmentSlot;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::voice::{Voice, sound_id};
use crate::game::entities::data::{INVISIBLE_FLAG, NO_GRAVITY, SynchedData};
use crate::game::entities::entity::Entity;
use crate::physics::Dimensions;
pub use hurt::hurt;
pub use swap::interact;

pub const ARMOR_STAND: &str = "minecraft:armor_stand";
pub const FALL_SOUND: &str = "minecraft:entity.armor_stand.fall";
const HIT_SOUND: &str = "minecraft:entity.armor_stand.hit";
const BREAK_SOUND: &str = "minecraft:entity.armor_stand.break";
const SMALL: u8 = 1;
const SHOW_ARMS: u8 = 4;
const NO_BASE_PLATE: u8 = 8;
const MARKER: u8 = 16;
const SMALL_SCALE: f32 = 0.5;
const SMALL_EYE_HEIGHT: f32 = 0.9875;
const MARKER_DIMENSIONS: Dimensions = Dimensions { width: 0.0, height: 0.0, eye_height: 0.0 };
const POSE: &str = "Pose";
const TICK_OVERRIDE: &str = "Paper.CanTickOverride";
const POSES: [(&str, u8, [f32; 3]); 6] = [
    ("Head", ARMOR_STAND_DATA_HEAD_POSE, [0.0, 0.0, 0.0]),
    ("Body", ARMOR_STAND_DATA_BODY_POSE, [0.0, 0.0, 0.0]),
    ("LeftArm", ARMOR_STAND_DATA_LEFT_ARM_POSE, [-10.0, 0.0, -10.0]),
    ("RightArm", ARMOR_STAND_DATA_RIGHT_ARM_POSE, [-15.0, 0.0, 10.0]),
    ("LeftLeg", ARMOR_STAND_DATA_LEFT_LEG_POSE, [-1.0, 0.0, -1.0]),
    ("RightLeg", ARMOR_STAND_DATA_RIGHT_LEG_POSE, [1.0, 0.0, 1.0]),
];

#[derive(Default)]
pub struct ArmorStand {
    flags: u8,
    invisible: bool,
    disabled_slots: i32,
    pub last_hit: i64,
    immobile: bool,
    tick_override: Option<bool>,
}

pub fn stand_mut(entity: &mut Entity) -> Option<&mut ArmorStand> {
    match &mut super::state_mut(entity)?.kind {
        super::MobKind::ArmorStand(stand) => Some(stand),
        _ => None,
    }
}

impl ArmorStand {
    pub fn can_move(&self) -> bool {
        !self.immobile
    }

    pub fn set_can_move(&mut self, can_move: bool) {
        self.immobile = !can_move;
    }

    pub fn can_tick(&self) -> bool {
        self.tick_override.unwrap_or(true)
    }

    pub fn small(&self) -> bool {
        self.flags & SMALL != 0
    }

    pub fn show_arms(&self) -> bool {
        self.flags & SHOW_ARMS != 0
    }

    pub fn marker(&self) -> bool {
        self.flags & MARKER != 0
    }

    pub fn invisible(&self) -> bool {
        self.invisible
    }

    pub fn has_physics(&self, data: &SynchedData) -> bool {
        !self.marker() && !data.boolean(NO_GRAVITY)
    }

    pub fn can_use_slot(&self, slot: EquipmentSlot) -> bool {
        slot != EquipmentSlot::Body && slot != EquipmentSlot::Saddle && !self.disabled(slot)
    }

    fn disabled(&self, slot: EquipmentSlot) -> bool {
        self.disabled_slots & (1 << slot as i32) != 0 || is_hand(slot) && !self.show_arms()
    }

    fn locked(&self, slot: EquipmentSlot, offset: i32) -> bool {
        self.disabled_slots & (1 << (slot as i32 + offset)) != 0
    }

    pub fn dimensions(&self, adult: Dimensions) -> Dimensions {
        if self.marker() {
            return MARKER_DIMENSIONS;
        }
        if !self.small() {
            return adult;
        }
        Dimensions { width: adult.width * SMALL_SCALE, height: adult.height * SMALL_SCALE, eye_height: SMALL_EYE_HEIGHT }
    }

    pub fn set_invisible(&mut self, data: &mut SynchedData, invisible: bool) {
        self.invisible = invisible;
        data.set_flag(INVISIBLE_FLAG, invisible);
    }

    fn set_flag(&mut self, data: &mut SynchedData, flag: u8, on: bool) {
        self.flags = if on { self.flags | flag } else { self.flags & !flag };
        data.set(ARMOR_STAND_DATA_CLIENT_FLAGS, EntityValue::Byte(self.flags));
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        let flag = |on: bool| Tag::Byte(i8::from(on));
        put("Invisible", flag(self.invisible));
        put("Small", flag(self.small()));
        put("ShowArms", flag(self.show_arms()));
        put("DisabledSlots", Tag::Int(self.disabled_slots));
        put("NoBasePlate", flag(self.flags & NO_BASE_PLATE != 0));
        if self.marker() {
            put("Marker", flag(true));
        }
        put(POSE, save_pose(data));
        if let Some(ticks) = self.tick_override {
            put(TICK_OVERRIDE, flag(ticks));
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, no_physics: &mut bool) {
        let boolean = |key: &str| tag.boolean(key).unwrap_or(false);
        self.set_invisible(data, boolean("Invisible"));
        self.set_flag(data, SMALL, boolean("Small"));
        self.set_flag(data, SHOW_ARMS, boolean("ShowArms"));
        self.disabled_slots = tag.int("DisabledSlots").unwrap_or(0);
        self.set_flag(data, NO_BASE_PLATE, boolean("NoBasePlate"));
        self.set_flag(data, MARKER, boolean("Marker"));
        if let Some(ticks) = tag.boolean(TICK_OVERRIDE) {
            self.tick_override = Some(ticks);
        }
        *no_physics = !self.has_physics(data);
        if let Some(pose) = tag.compound(POSE).and_then(read_pose) {
            for ((_, slot, _), rotations) in POSES.iter().zip(pose) {
                data.set(*slot, EntityValue::Floats3(i32::from(ROTATIONS), rotations));
            }
        }
    }
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Hurt => Some(sound_id(HIT_SOUND)),
        Voice::Death => Some(sound_id(BREAK_SOUND)),
        Voice::Ambient | Voice::Eat | Voice::Step => None,
    }
}

pub fn is_hand(slot: EquipmentSlot) -> bool {
    matches!(slot, EquipmentSlot::MainHand | EquipmentSlot::OffHand)
}

fn rotations(x: f32, y: f32, z: f32) -> [f32; 3] {
    [x, y, z].map(|angle| if angle.is_finite() { angle % 360.0 } else { 0.0 })
}

fn pose_of(data: &SynchedData, slot: u8) -> [f32; 3] {
    match data.get(slot) {
        EntityValue::Floats3(_, rotations) => *rotations,
        _ => [0.0; 3],
    }
}

fn save_pose(data: &SynchedData) -> Tag {
    let mut pose = Compound::new();
    for (key, slot, default) in POSES {
        let value = pose_of(data, slot);
        if value.map(f32::to_bits) != default.map(f32::to_bits) {
            pose.insert(key.to_owned(), Tag::List(value.map(Tag::Float).to_vec()));
        }
    }
    Tag::Compound(pose)
}

fn read_pose(tag: &Compound) -> Option<[[f32; 3]; 6]> {
    let mut pose = [[0.0; 3]; 6];
    for ((key, _, default), read) in POSES.iter().zip(pose.iter_mut()) {
        *read = match tag.get(key) {
            None => *default,
            Some(Tag::List(values)) if values.len() == 3 => {
                let [x, y, z] = [0, 1, 2].map(|index| values[index].float_value());
                rotations(x?, y?, z?)
            }
            Some(_) => return None,
        };
    }
    Some(pose)
}
