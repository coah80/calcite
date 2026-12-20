use calcite_protocol::configuration::ClientInformation;
use calcite_protocol::play::{DataValue, Particle};
use calcite_world::SavedPlayer;

use crate::game::component::{self, Component, Decoding};
use crate::game::effect_rules::EffectLook;

use super::pose::Pose;
use super::synced::{Arm, Tracked};

const FLAGS_INDEX: u8 = 0;
const AIR_INDEX: u8 = 1;
const CUSTOM_NAME_INDEX: u8 = 2;
const CUSTOM_NAME_VISIBLE_INDEX: u8 = 3;
const SILENT_INDEX: u8 = 4;
const NO_GRAVITY_INDEX: u8 = 5;
const POSE_INDEX: u8 = 6;
const TICKS_FROZEN_INDEX: u8 = 7;
const LIVING_FLAGS_INDEX: u8 = 8;
const HEALTH_INDEX: u8 = 9;
const PARTICLES_INDEX: u8 = 10;
const AMBIENCE_INDEX: u8 = 11;
const ARROW_COUNT_INDEX: u8 = 12;
const STINGER_COUNT_INDEX: u8 = 13;
const MAIN_HAND_INDEX: u8 = 15;
const SKIN_PARTS_INDEX: u8 = 16;
const ABSORPTION_INDEX: u8 = 17;
const SCORE_INDEX: u8 = 18;
const SHOULDER_LEFT_INDEX: u8 = 19;
const SHOULDER_RIGHT_INDEX: u8 = 20;
const SLEEPING_POS_INDEX: u8 = 14;
const ON_FIRE_FLAG: u8 = 0;
const SHIFT_KEY_FLAG: u8 = 1;
const SPRINTING_FLAG: u8 = 3;
const SWIMMING_FLAG: u8 = 4;
const INVISIBLE_FLAG: u8 = 5;
const GLOWING_FLAG: u8 = 6;
const FALL_FLYING_FLAG: u8 = 7;
const USING_FLAG: u8 = 1;
const OFF_HAND_FLAG: u8 = 2;
const SPIN_ATTACK_FLAG: u8 = 4;
const DEFAULT_HEALTH: f32 = 1.0;
pub const MAX_AIR: i32 = 300;
const LEFT_ARM: i32 = 0;
const RIGHT_ARM: i32 = 1;
const LEFT_HAND: i32 = 0;

pub struct EntityData {
    flags: Tracked<u8>,
    air: Tracked<i32>,
    custom_name: Tracked<Option<Component>>,
    custom_name_visible: Tracked<bool>,
    silent: Tracked<bool>,
    no_gravity: Tracked<bool>,
    glowing_tag: bool,
    pose: Tracked<Pose>,
    ticks_frozen: Tracked<i32>,
    living_flags: Tracked<u8>,
    health: Tracked<f32>,
    particles: Tracked<Vec<Particle>>,
    ambience: Tracked<bool>,
    arrow_count: Tracked<i32>,
    stinger_count: Tracked<i32>,
    main_hand: Tracked<Arm>,
    skin_parts: Tracked<u8>,
    absorption: Tracked<f32>,
    score: Tracked<i32>,
    sleeping_pos: Tracked<Option<[i32; 3]>>,
    shoulder_parrots: [Tracked<Option<i32>>; 2],
    effects_dirty: bool,
}

impl Default for EntityData {
    fn default() -> EntityData {
        EntityData {
            flags: Tracked::new(0),
            air: Tracked::new(MAX_AIR),
            custom_name: Tracked::new(None),
            custom_name_visible: Tracked::new(false),
            silent: Tracked::new(false),
            no_gravity: Tracked::new(false),
            glowing_tag: false,
            pose: Tracked::new(Pose::Standing),
            ticks_frozen: Tracked::new(0),
            living_flags: Tracked::new(0),
            health: Tracked::new(DEFAULT_HEALTH),
            particles: Tracked::new(Vec::new()),
            ambience: Tracked::new(false),
            arrow_count: Tracked::new(0),
            stinger_count: Tracked::new(0),
            main_hand: Tracked::new(Arm(RIGHT_ARM)),
            skin_parts: Tracked::new(0),
            absorption: Tracked::new(0.0),
            score: Tracked::new(0),
            sleeping_pos: Tracked::new(None),
            shoulder_parrots: [Tracked::new(None), Tracked::new(None)],
            effects_dirty: true,
        }
    }
}

impl EntityData {
    pub(in crate::game) fn shared_flags(&self) -> u8 { self.flags.value }

    fn flag(&self, bit: u8) -> bool {
        self.flags.value & (1 << bit) != 0
    }

    fn set_flag(&mut self, bit: u8, on: bool) {
        let flags = self.flags.value;
        self.flags.set(if on {
            flags | (1 << bit)
        } else {
            flags & !(1 << bit)
        });
    }

    pub fn load_entity_flags(&mut self, saved: &SavedPlayer) {
        let kept = &saved.kept;
        let name = kept.get("CustomName").and_then(|name| component::decode(&Decoding::new(), name).into_result().ok());
        let flag = |key: &str| kept.boolean(key).unwrap_or(false);
        self.custom_name.set(name);
        self.custom_name_visible.set(flag("CustomNameVisible"));
        self.silent.set(flag("Silent"));
        self.no_gravity.set(saved.no_gravity.unwrap_or(false));
        self.glowing_tag = flag("Glowing");
        self.set_flag(GLOWING_FLAG, self.glowing_tag);
        if let Some(&[x, y, z]) = kept.int_array("sleeping_pos") {
            self.sleeping_pos.set(Some([x, y, z]));
            self.pose.set(Pose::Sleeping);
        }
        for (side, key) in ["ShoulderEntityLeft", "ShoulderEntityRight"].into_iter().enumerate() {
            let variant = kept.compound(key).and_then(crate::game::entities::mob::shoulder_variant);
            self.shoulder_parrots[side].set(variant);
        }
    }

    pub fn effects_dirty(&self) -> bool {
        self.effects_dirty
    }

    pub fn mark_effects_dirty(&mut self) {
        self.effects_dirty = true;
    }

    pub fn update_dirty_effects(&mut self, spectator: bool, empty: bool, look: EffectLook) {
        if !self.effects_dirty {
            return;
        }
        let glowing = look.glowing || self.glowing_tag;
        self.update_invisibility(spectator, empty, look);
        if self.flag(GLOWING_FLAG) != glowing {
            self.set_flag(GLOWING_FLAG, glowing);
        }
        self.effects_dirty = false;
    }

    pub fn update_invisibility(&mut self, spectator: bool, empty: bool, look: EffectLook) {
        if spectator || empty {
            self.particles.set(Vec::new());
            self.set_flag(INVISIBLE_FLAG, spectator);
        } else {
            self.set_flag(INVISIBLE_FLAG, look.invisible);
            self.particles.set(look.particles);
            self.ambience.set(look.ambient);
        }
    }

    pub fn shift_key_down(&self) -> bool {
        self.flag(SHIFT_KEY_FLAG)
    }

    pub fn glowing_tag(&self)->bool{self.glowing_tag}

    pub(super) fn set_no_gravity(&mut self, value: bool) {
        self.no_gravity.set(value);
    }

    pub fn set_glowing_tag(&mut self,on:bool){
        self.glowing_tag=on;
        self.mark_effects_dirty();
    }

    pub fn set_invisible(&mut self,on:bool){
        self.set_flag(INVISIBLE_FLAG,on);
    }

    pub fn invisible(&self) -> bool {
        self.flag(INVISIBLE_FLAG)
    }

    pub fn set_shift_key_down(&mut self, down: bool) {
        self.set_flag(SHIFT_KEY_FLAG, down);
    }

    pub fn sprinting(&self) -> bool {
        self.flag(SPRINTING_FLAG)
    }

    pub fn set_sprinting_flag(&mut self, sprinting: bool) {
        self.set_flag(SPRINTING_FLAG, sprinting);
    }

    pub fn swimming(&self) -> bool {
        self.flag(SWIMMING_FLAG)
    }

    pub fn set_swimming(&mut self, swimming: bool) {
        self.set_flag(SWIMMING_FLAG, swimming);
    }

    pub fn set_on_fire(&mut self, on_fire: bool) {
        self.set_flag(ON_FIRE_FLAG, on_fire);
    }

    pub fn fall_flying(&self) -> bool {
        self.flag(FALL_FLYING_FLAG)
    }

    pub fn set_fall_flying(&mut self, fall_flying: bool) {
        self.set_flag(FALL_FLYING_FLAG, fall_flying);
    }

    pub fn silent(&self) -> bool {
        self.silent.value
    }

    pub fn air(&self) -> i32 {
        self.air.value
    }

    pub fn set_air(&mut self, air: i32) {
        self.air.set(air);
    }

    pub fn ticks_frozen(&self) -> i32 {
        self.ticks_frozen.value
    }

    pub fn set_ticks_frozen(&mut self, ticks: i32) {
        self.ticks_frozen.set(ticks);
    }

    pub fn stop_fall_flying(&mut self) {
        self.set_flag(FALL_FLYING_FLAG, true);
        self.set_flag(FALL_FLYING_FLAG, false);
    }

    pub fn is_using_item(&self) -> bool {
        self.living_flags.value & USING_FLAG != 0
    }

    pub fn uses_off_hand(&self) -> bool {
        self.living_flags.value & OFF_HAND_FLAG != 0
    }

    pub fn set_using_item(&mut self, using: bool) {
        self.set_living_flag(USING_FLAG, using);
    }

    pub fn set_using_off_hand(&mut self, off_hand: bool) {
        self.set_living_flag(OFF_HAND_FLAG, off_hand);
    }

    pub fn arrow_count(&self) -> i32 {
        self.arrow_count.value
    }

    pub fn set_arrow_count(&mut self, count: i32) {
        self.arrow_count.set(count);
    }

    pub fn stinger_count(&self) -> i32 {
        self.stinger_count.value
    }

    pub fn set_stinger_count(&mut self, count: i32) {
        self.stinger_count.set(count);
    }

    pub fn stick_stinger(&mut self) {
        self.stinger_count.set(self.stinger_count.value + 1);
    }

    pub fn stick_arrow(&mut self) {
        self.arrow_count.set(self.arrow_count.value + 1);
    }

    pub fn spin_attack(&self) -> bool {
        self.living_flags.value & SPIN_ATTACK_FLAG != 0
    }

    pub fn set_spin_attack(&mut self, spinning: bool) {
        self.set_living_flag(SPIN_ATTACK_FLAG, spinning);
    }

    fn set_living_flag(&mut self, flag: u8, on: bool) {
        let flags = self.living_flags.value;
        self.living_flags.set(if on { flags | flag } else { flags & !flag });
    }

    pub fn pose(&self) -> Pose {
        self.pose.value
    }

    pub fn set_pose(&mut self, pose: Pose) {
        self.pose.set(pose);
    }

    pub fn health(&self) -> f32 {
        self.health.value
    }

    pub fn set_health(&mut self, health: f32) {
        self.health.set(health);
    }

    pub fn set_client_options(&mut self, information: &ClientInformation) {
        self.skin_parts.set(information.model_customisation);
        let arm = if information.main_hand == LEFT_HAND {
            LEFT_ARM
        } else {
            RIGHT_ARM
        };
        self.main_hand.set(Arm(arm));
    }

    pub fn right_handed(&self) -> bool {
        self.main_hand.value.0 == RIGHT_ARM
    }

    pub fn skin_parts(&self) -> u8 {
        self.skin_parts.value
    }

    pub fn absorption(&self) -> f32 {
        self.absorption.value
    }

    pub fn set_absorption(&mut self, absorption: f32) {
        self.absorption.set(absorption);
    }

    pub fn score(&self) -> i32 {
        self.score.value
    }

    pub fn set_score(&mut self, score: i32) {
        self.score.set(score);
    }

    pub fn sleeping_pos(&self) -> Option<[i32; 3]> {
        self.sleeping_pos.value
    }

    pub fn set_shoulder_parrot(&mut self, side: usize, variant: Option<i32>) {
        self.shoulder_parrots[side].set(variant);
    }

    pub fn set_sleeping_pos(&mut self, pos: Option<[i32; 3]>) {
        self.sleeping_pos.set(pos);
    }

    pub fn is_dirty(&self) -> bool {
        self.flags.dirty
            || self.air.dirty
            || self.custom_name.dirty
            || self.custom_name_visible.dirty
            || self.silent.dirty
            || self.no_gravity.dirty
            || self.pose.dirty
            || self.ticks_frozen.dirty
            || self.living_flags.dirty
            || self.health.dirty
            || self.particles.dirty
            || self.ambience.dirty
            || self.arrow_count.dirty
            || self.stinger_count.dirty
            || self.main_hand.dirty
            || self.skin_parts.dirty
            || self.absorption.dirty
            || self.score.dirty
            || self.sleeping_pos.dirty
            || self.shoulder_parrots.iter().any(|parrot| parrot.dirty)
    }

    pub fn pack_dirty(&mut self) -> Vec<(u8, DataValue)> {
        let mut packed = Vec::new();
        self.flags.pack(FLAGS_INDEX, &mut packed);
        self.air.pack(AIR_INDEX, &mut packed);
        self.custom_name.pack(CUSTOM_NAME_INDEX, &mut packed);
        self.custom_name_visible.pack(CUSTOM_NAME_VISIBLE_INDEX, &mut packed);
        self.silent.pack(SILENT_INDEX, &mut packed);
        self.no_gravity.pack(NO_GRAVITY_INDEX, &mut packed);
        self.pose.pack(POSE_INDEX, &mut packed);
        self.ticks_frozen.pack(TICKS_FROZEN_INDEX, &mut packed);
        self.living_flags.pack(LIVING_FLAGS_INDEX, &mut packed);
        self.health.pack(HEALTH_INDEX, &mut packed);
        self.particles.pack(PARTICLES_INDEX, &mut packed);
        self.ambience.pack(AMBIENCE_INDEX, &mut packed);
        self.arrow_count.pack(ARROW_COUNT_INDEX, &mut packed);
        self.stinger_count.pack(STINGER_COUNT_INDEX, &mut packed);
        self.sleeping_pos.pack(SLEEPING_POS_INDEX, &mut packed);
        self.main_hand.pack(MAIN_HAND_INDEX, &mut packed);
        self.skin_parts.pack(SKIN_PARTS_INDEX, &mut packed);
        self.absorption.pack(ABSORPTION_INDEX, &mut packed);
        self.score.pack(SCORE_INDEX, &mut packed);
        let [left, right] = &mut self.shoulder_parrots;
        left.pack(SHOULDER_LEFT_INDEX, &mut packed);
        right.pack(SHOULDER_RIGHT_INDEX, &mut packed);
        packed
    }

    pub fn non_default(&self) -> Vec<(u8, DataValue)> {
        let mut values = Vec::new();
        self.flags.non_default(FLAGS_INDEX, &mut values);
        self.air.non_default(AIR_INDEX, &mut values);
        self.custom_name.non_default(CUSTOM_NAME_INDEX, &mut values);
        self.custom_name_visible.non_default(CUSTOM_NAME_VISIBLE_INDEX, &mut values);
        self.silent.non_default(SILENT_INDEX, &mut values);
        self.no_gravity.non_default(NO_GRAVITY_INDEX, &mut values);
        self.pose.non_default(POSE_INDEX, &mut values);
        self.ticks_frozen.non_default(TICKS_FROZEN_INDEX, &mut values);
        self.living_flags.non_default(LIVING_FLAGS_INDEX, &mut values);
        self.health.non_default(HEALTH_INDEX, &mut values);
        self.particles.non_default(PARTICLES_INDEX, &mut values);
        self.ambience.non_default(AMBIENCE_INDEX, &mut values);
        self.arrow_count.non_default(ARROW_COUNT_INDEX, &mut values);
        self.stinger_count.non_default(STINGER_COUNT_INDEX, &mut values);
        self.sleeping_pos.non_default(SLEEPING_POS_INDEX, &mut values);
        self.main_hand.non_default(MAIN_HAND_INDEX, &mut values);
        self.skin_parts.non_default(SKIN_PARTS_INDEX, &mut values);
        self.absorption.non_default(ABSORPTION_INDEX, &mut values);
        self.score.non_default(SCORE_INDEX, &mut values);
        self.shoulder_parrots[0].non_default(SHOULDER_LEFT_INDEX, &mut values);
        self.shoulder_parrots[1].non_default(SHOULDER_RIGHT_INDEX, &mut values);
        values
    }
}
