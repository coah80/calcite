use crate::outbox::Outbox;
use calcite_data::damage_type_ids::FLY_INTO_WALL;
use calcite_data::effect_ids::LEVITATION;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;


use super::PlayListener;
use super::breaking::item_name;
use super::combat::{Arena, DamageSource};
use super::scores::Scores;
use super::wear::Wear;
use crate::game::Shared;
use crate::game::entities::projectile::rocket::Carrier;
use crate::messages::ConnectionId;

const GLIDER: &str = "minecraft:glider";
const ROCKET: &str = "minecraft:firework_rocket";
const SMALL_FALL: &str = "minecraft:entity.player.small_fall";
const BIG_FALL: &str = "minecraft:entity.player.big_fall";
const BIG_FALL_DAMAGE: i32 = 4;
const WEAR_INTERVAL: i32 = 10;
const WEAR_EVERY: i32 = 2;
const ELYTRA_GLIDE: &str = "minecraft:elytra_glide";

pub fn can_glide_using(stack: &ItemStack, slot: EquipmentSlot) -> bool {
    stack.component(GLIDER).is_some()
        && stack.equippable().is_some_and(|equippable| equippable.slot == slot)
        && !stack.next_damage_will_break()
}

impl PlayListener {
    fn gliders(&self) -> Vec<EquipmentSlot> {
        EquipmentSlot::VALUES
            .into_iter()
            .filter(|&slot| self.inventory.item_by_slot(slot).is_some_and(|stack| can_glide_using(stack, slot)))
            .collect()
    }

    fn can_glide(&self) -> bool {
        !self.abilities.flying() && !self.movement.body.on_ground && self.vehicle.is_none() && !self.effects.has(LEVITATION) && !self.gliders().is_empty()
    }

    pub(super) fn try_to_start_fall_flying(&mut self, shared: &Shared) {
        let glide = !self.entity_data.fall_flying() && self.can_glide() && !self.in_water() && !self.in_lava();
        self.request_glide(glide, shared);
    }

    pub(super) fn request_glide(&mut self, glide: bool, shared: &Shared) {
        if shared.world.levels[self.level].plugin_events.smp.glide && self.entity_data.fall_flying() != glide {
            self.smp_action(move |game, id, _| game.toggle_glide(id, glide));
        } else { self.commit_glide(glide); }
    }

    pub(in crate::game) fn commit_glide(&mut self, glide: bool) {
        if glide { self.entity_data.set_fall_flying(true); } else { self.entity_data.stop_fall_flying(); }
    }

    pub(super) fn update_fall_flying(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        if !self.entity_data.fall_flying() {
            return;
        }
        self.movement.body.cap_gliding_fall();
        if !self.can_glide() {
            self.request_glide(false, shared);
            return;
        }
        let ticks = self.timers.fall_fly_ticks + 1;
        if ticks % WEAR_INTERVAL != 0 {
            return;
        }
        if (ticks / WEAR_INTERVAL) % WEAR_EVERY == 0 {
            let gliders = self.gliders();
            let slot = gliders[self.random.next_int_bounded(gliders.len() as i32) as usize];
            self.hurt_equipped(slot, 1, &mut Wear { shared, commands, scores });
        }
        self.vibrate(ELYTRA_GLIDE);
    }

    pub(super) fn count_fall_flying(&mut self) {
        self.timers.fall_fly_ticks = if self.entity_data.fall_flying() { self.timers.fall_fly_ticks + 1 } else { 0 };
    }

    fn holds_rocket_in(&self, slot: EquipmentSlot) -> bool {
        self.inventory.item_by_slot(slot).is_some_and(|stack| stack.count > 0 && item_name(stack.item) == ROCKET)
    }

    pub fn rocket_carrier(&self, connection: ConnectionId) -> Carrier {
        let only_in_off_hand = self.holds_rocket_in(EquipmentSlot::OffHand) && !self.holds_rocket_in(EquipmentSlot::MainHand);
        Carrier {
            connection,
            position: self.movement.body.position,
            delta: self.movement.body.delta,
            rotation: self.movement.body.rotation,
            gliding: self.entity_data.fall_flying(),
            right_arm: self.entity_data.right_handed() != only_in_off_hand,
        }
    }

    pub fn push_glide(&mut self, delta: [f64; 3]) {
        self.movement.body.delta = delta;
    }

    pub(super) fn hit_wall(&mut self, arena: &mut Arena) {
        let Some(damage) = self.movement.body.take_wall_impact() else {
            return;
        };
        let voice = if damage as i32 > BIG_FALL_DAMAGE { BIG_FALL } else { SMALL_FALL };
        self.play_sound_to_others(voice, 1.0, 1.0, arena.shared);
        self.hurt(&DamageSource::of(FLY_INTO_WALL.get()), damage, arena);
    }
}
