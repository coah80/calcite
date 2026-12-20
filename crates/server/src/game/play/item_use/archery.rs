use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::super::PlayListener;
use super::super::menu::Acting;
use super::super::wear::Wear;
use super::ammo::Held;
use super::sounds::registered;
use super::{UseContext, UseOrigin, UseResult, use_duration};
use crate::game::entities::projectile::{Spread, aim, shoot, with_source_movement};

const SHOOT_SOUND: &str = "minecraft:entity.arrow.shoot";
const SPREAD: &str = "minecraft:projectile_spread";
const PLAYERS: i32 = 7;
const FULL_DRAW: f32 = 20.0;
const MIN_POWER: f32 = 0.1;
const VELOCITY_SCALE: f32 = 3.0;
const UNCERTAINTY: f32 = 1.0;
const PITCH_SPREAD: f32 = 0.4;
const PITCH_BASE: f32 = 1.2;
const PITCH_POWER: f32 = 0.5;

pub fn power_for_time(held: i32) -> f32 {
    let draw = held as f32 / FULL_DRAW;
    ((draw * draw + draw * 2.0) / 3.0).min(1.0)
}

impl PlayListener {
    pub(super) fn draw_bow(&mut self, stack: &ItemStack, slot: EquipmentSlot, _origin: &mut UseOrigin) -> UseResult {
        if self.find_ammo(Held::Arrows).is_none() {
            return UseResult::Fail;
        }
        self.start_using_item(slot, stack);
        UseResult::CONSUME
    }

    pub(in crate::game::play) fn release_bow(&mut self, bow: &mut ItemStack, hand: EquipmentSlot, remaining: i32, acting: &mut Acting) -> bool {
        let Some((slot, ammo)) = self.find_ammo(Held::Arrows) else {
            return false;
        };
        let power = power_for_time(use_duration(bow) - remaining);
        if power < MIN_POWER {
            return false;
        }
        let events = &acting.shared.world.levels[self.level].plugin_events;
        let defer = events.launch || events.shoot;
        let drawn = self.draw(bow, slot, ammo, acting.shared, defer);
        let spread = if drawn.is_empty() { 0.0 } else { self.wielder_value(bow, SPREAD, acting.shared, 0.0).max(0.0) };
        let mut angles = Spread::new(drawn.len(), spread);
        for (index, arrow) in drawn.into_iter().enumerate() {
            let angle = angles.next_angle(index);
            self.loose_arrow(bow, arrow, power, angle, acting, defer.then_some(hand));
            if defer { continue; }
            let Acting { shared, commands, scores, .. } = acting;
            self.hurt_and_break(bow, 1, hand, &mut Wear { shared, commands, scores });
            if bow.is_empty() {
                break;
            }
        }
        let roll = acting.shared.world.levels[self.level].random.next_float();
        let pitch = 1.0 / (roll * PITCH_SPREAD + PITCH_BASE) + power * PITCH_POWER;
        let mut context = UseContext { commands: acting.commands, shared: acting.shared, scores: acting.scores, announcements: &mut acting.others, hearing: None, entities: None };
        self.sound_for_all(registered(SHOOT_SOUND), PLAYERS, 1.0, pitch, &mut context);
        self.award_item_used(bow.item, acting.commands, acting.scores);
        true
    }

    fn loose_arrow(&mut self, bow: &ItemStack, drawn: ItemStack, power: f32, angle: f32, acting: &mut Acting, deferred: Option<EquipmentSlot>) {
        let Some(mut entity) = self.create_arrow(bow, &drawn, power == 1.0, acting.shared) else {
            return;
        };
        let [y_rot, x_rot] = self.movement.body.rotation;
        shoot(&mut entity, aim(x_rot, y_rot + angle, 0.0), power * VELOCITY_SCALE, UNCERTAINTY);
        entity.body.delta = with_source_movement(entity.body.delta, self.movement.known_movement(), self.movement.body.on_ground);
        if let Some(hand) = deferred {
            let shot = super::BowShot { weapon: bow.clone(), projectile: drawn, hand, power, wear: 1, crossbow: false };
            self.signal(super::super::sight::Signal::Shot(Box::new(entity), Box::new(shot)));
        } else { self.spawn_launched(entity, &drawn, acting.shared, acting.commands); }
    }
}
