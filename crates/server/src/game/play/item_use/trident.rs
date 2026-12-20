use calcite_items::{EquipmentSlot, ItemStack};

use super::super::PlayListener;
use super::super::menu::Acting;
use super::riptide::trident_sound;
use super::{UseContext, UseOrigin, UseResult, use_duration};
use crate::game::Shared;
use crate::game::enchanted::weapon_value;
use crate::game::enchanted_conditions::tool_checks;
use calcite_data::{ValueScene, without_loot};
use calcite_random::LegacyRandom;
use crate::game::entities::arrow::Pickup;
use crate::game::entities::projectile::{aim, shoot, with_source_movement};
use crate::game::entities::{Behavior, create_entity};
use calcite_data::entity_type_id;

const TRIDENT: &str = "minecraft:trident";
const PLAYERS: i32 = 7;
const THROW_THRESHOLD: i32 = 10;
const POWER: f32 = 2.5;
const UNCERTAINTY: f32 = 1.0;
const HAND_DROP: f32 = 0.1;

fn riptide(stack: &ItemStack, random: &mut LegacyRandom) -> f32 {
    weapon_value(stack, "minecraft:trident_spin_attack_strength", &ValueScene::default(), &mut without_loot(random), 0.0)
}

fn next_damage_breaks(stack: &ItemStack) -> bool {
    stack.is_damageable() && stack.damage_value() >= stack.max_damage() - 1
}

impl PlayListener {
    pub(in crate::game) fn in_water_or_rain(&self, shared: &Shared) -> bool {
        let place = &shared.world.levels[self.level];
        let [x, y, z] = self.movement.body.position;
        let block = [x, y, z].map(|axis| axis.floor() as i32);
        let top = self.bounding_box(shared).max[1].floor() as i32;
        self.in_water() || place.is_raining_at(block) || place.is_raining_at([block[0], top, block[2]])
    }

    pub(super) fn use_trident(&mut self, stack: &ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        if next_damage_breaks(stack) || (riptide(stack, &mut self.random) > 0.0 && !self.in_water_or_rain(origin.shared)) {
            return UseResult::Fail;
        }
        self.start_using_item(slot, stack);
        UseResult::CONSUME
    }

    pub(in crate::game::play) fn release_trident(&mut self, stack: &mut ItemStack, remaining: i32, acting: &mut Acting) -> bool {
        if use_duration(stack) - remaining < THROW_THRESHOLD {
            return false;
        }
        let riptide = riptide(stack, &mut self.random);
        if riptide > 0.0 && (!self.in_water_or_rain(acting.shared) || self.vehicle.is_some()) || next_damage_breaks(stack) {
            return false;
        }
        let sound = trident_sound(stack);
        self.award_item_used(stack.item, acting.commands, acting.scores);
        if !self.has_infinite_materials() && stack.is_damageable() {
            let change = stack.durability_change(1, &mut tool_checks(&acting.shared.world.levels[self.level], stack));
            if change != 0 {
                stack.set_damage_value((stack.damage_value() + change).min(stack.max_damage() - 1));
            }
        }
        if riptide > 0.0 {
            self.launch_riptide(stack, riptide, sound, acting);
            return true;
        }
        let thrown = if self.has_infinite_materials() { stack.copy_with_count(1) } else { stack.split(1) };
        let Some(mut entity) = entity_type_id(TRIDENT).and_then(|kind| create_entity(kind, acting.shared.next_entity_id())) else {
            return true;
        };
        let [x, y, z] = self.movement.body.position;
        entity.body.position = [x, y + self.eye_height(acting.shared) - f64::from(HAND_DROP), z];
        if let Behavior::Arrow(state) = &mut entity.behavior {
            state.hold_trident(&mut entity.data, &thrown);
            state.pick_up_components(&thrown);
            state.set_player_owner(self.uuid(), self.entity_id);
            if self.has_infinite_materials() {
                state.pickup = Pickup::CreativeOnly;
            }
        }
        crate::game::entities::arrow::settle_loyalty(&mut entity, &acting.shared.world.levels[self.level]);
        let [y_rot, x_rot] = self.movement.body.rotation;
        shoot(&mut entity, aim(x_rot, y_rot, 0.0), POWER, UNCERTAINTY);
        entity.body.delta = with_source_movement(entity.body.delta, self.movement.known_movement(), self.movement.body.on_ground);
        let spot = (entity.id, entity.body.position);
        self.spawn_launched(entity, &thrown, acting.shared, acting.commands);
        let mut context = UseContext { commands: acting.commands, shared: acting.shared, scores: acting.scores, announcements: &mut acting.others, hearing: None, entities: None };
        self.entity_sound_for_all(sound, PLAYERS, spot, &mut context);
        true
    }
}
