use calcite_data::{ChargingSounds, SoundHolder, enchantment_attributes};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::super::PlayListener;
use super::super::body::view_vector;
use super::super::wear::Wear;
use super::ammo::{Held, is_rocket};
use super::sounds::{holder_ref, registered};
use super::{UseContext, UseOrigin, UseResult, use_duration};
use crate::game::enchanted::weapon_value;
use calcite_data::{ValueScene, without_loot};
use calcite_random::LegacyRandom;
use crate::game::Shared;
use crate::game::entities::projectile::rocket::{new_rocket, shot_at_angle};
use crate::game::entities::projectile::{Spread, shoot};
use crate::game::entities::{Behavior, Entity};

const PLAYERS: i32 = 7;
const CHARGE_SECONDS: f32 = 1.25;
const TICKS_PER_SECOND: f32 = 20.0;
const START_PERCENT: f32 = 0.2;
const MID_PERCENT: f32 = 0.5;
const CHARGE_VOLUME: f32 = 0.5;
const ARROW_POWER: f32 = 3.15;
const ROCKET_POWER: f32 = 1.6;
const UNCERTAINTY: f32 = 1.0;
const ARROW_WEAR: i32 = 1;
const ROCKET_WEAR: i32 = 3;
const ROCKET_DROP: f32 = 0.15;
const UP_TILT: f32 = 90.0;
const SHOT_PITCH_SPREAD: f32 = 0.5;
const SHOT_PITCH_BASE: f32 = 1.8;
const HIGH_PITCH: f32 = 0.63;
const LOW_PITCH: f32 = 0.43;
const LOADED_PITCH_SPREAD: f32 = 0.5;
const LOADED_PITCH_BASE: f32 = 1.0;
const LOADED_PITCH_LIFT: f32 = 0.2;
const SHOOT_SOUND: &str = "minecraft:item.crossbow.shoot";
const HIT_SOUND: &str = "minecraft:item.crossbow.hit";
const DEFAULT_SOUNDS: ChargingSounds = ChargingSounds {
    start: Some(SoundHolder::Registered("minecraft:item.crossbow.loading_start")),
    mid: Some(SoundHolder::Registered("minecraft:item.crossbow.loading_middle")),
    end: Some(SoundHolder::Registered("minecraft:item.crossbow.loading_end")),
};

pub fn charge_duration(crossbow: &ItemStack, random: &mut LegacyRandom) -> i32 {
    let seconds = weapon_value(crossbow, "minecraft:crossbow_charge_time", &ValueScene::default(), &mut without_loot(random), CHARGE_SECONDS).max(0.0);
    (seconds * TICKS_PER_SECOND).floor() as i32
}

pub(in crate::game) fn charging_sounds(crossbow: &ItemStack) -> &'static ChargingSounds {
    let mut found: Option<(&'static [ChargingSounds], i32)> = None;
    for (enchantment, level) in crossbow.enchantments() {
        let sounds = enchantment_attributes(enchantment).charging_sounds;
        if found.is_none_or(|(_, best)| best < level) && !sounds.is_empty() {
            found = Some((sounds, level));
        }
    }
    match found {
        Some((sounds, level)) => &sounds[(level as usize).min(sounds.len()) - 1],
        None => &DEFAULT_SOUNDS,
    }
}

pub(in crate::game) fn shot_pitch(index: usize, random: &mut impl RandomSource) -> f32 {
    if index == 0 {
        return 1.0;
    }
    let range = if index & 1 == 1 { HIGH_PITCH } else { LOW_PITCH };
    1.0 / (random.next_float() * SHOT_PITCH_SPREAD + SHOT_PITCH_BASE) + range
}

fn cos_from_sin(sin: f64, angle: f64) -> f64 {
    let cos = (1.0 - sin * sin).sqrt();
    let turned = angle + std::f64::consts::FRAC_PI_2;
    let mut wrapped = turned - f64::from((turned / std::f64::consts::TAU) as i32) * std::f64::consts::TAU;
    if wrapped < 0.0 {
        wrapped += std::f64::consts::TAU;
    }
    if wrapped >= std::f64::consts::PI { -cos } else { cos }
}

pub(in crate::game) fn rotated(vector: [f64; 3], axis: [f64; 3], degrees: f32) -> [f32; 3] {
    let half = f64::from(degrees * calcite_java::mth::DEG_TO_RAD) * 0.5;
    let sin = calcite_math::sin(half);
    let [x, y, z] = axis.map(|part| (part * sin) as f32);
    let w = cos_from_sin(sin, half) as f32;
    let [vx, vy, vz] = vector.map(|part| part as f32);
    let (xx, yy, zz, ww) = (x * x, y * y, z * z, w * w);
    let (xy, xz, yz, xw, zw, yw) = (x * y, x * z, y * z, x * w, z * w, y * w);
    let k = 1.0 / (xx + yy + zz + ww);
    [
        (xx - yy - zz + ww) * k * vx + (2.0 * (xy - zw) * k * vy + 2.0 * (xz + yw) * k * vz),
        2.0 * (xy + zw) * k * vx + ((yy - xx - zz + ww) * k * vy + 2.0 * (yz - xw) * k * vz),
        2.0 * (xz - yw) * k * vx + (2.0 * (yz + xw) * k * vy + (zz - xx - yy + ww) * k * vz),
    ]
}

impl PlayListener {
    pub(super) fn use_crossbow(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        if !stack.charged_projectiles().is_empty() {
            self.shoot_crossbow(stack, slot, origin);
            return UseResult::CONSUME;
        }
        if self.find_ammo(Held::ArrowsOrRockets).is_none() {
            return UseResult::Fail;
        }
        origin.shared.crossbow_charging = Default::default();
        self.start_using_item(slot, stack);
        UseResult::CONSUME
    }

    pub(super) fn charge_crossbow(&mut self, stack: &ItemStack, remaining: i32, context: &mut UseContext) {
        let sounds = charging_sounds(stack);
        let percent = (use_duration(stack) - remaining) as f32 / charge_duration(stack, &mut self.random) as f32;
        let charging = &mut context.shared.crossbow_charging;
        if percent < START_PERCENT {
            *charging = Default::default();
        }
        let start = percent >= START_PERCENT && !charging.start_played;
        charging.start_played |= start;
        let mid = percent >= MID_PERCENT && !charging.mid_played;
        charging.mid_played |= mid;
        for sound in [sounds.start.filter(|_| start), sounds.mid.filter(|_| mid)].into_iter().flatten() {
            self.sound_for_all(holder_ref(sound), PLAYERS, CHARGE_VOLUME, 1.0, context);
        }
        if percent < 1.0 || !stack.charged_projectiles().is_empty() || !self.load_crossbow(stack, context.shared) {
            return;
        }
        if let Some(sound) = sounds.end {
            let roll = context.shared.world.levels[self.level].random.next_float();
            let pitch = 1.0 / (roll * LOADED_PITCH_SPREAD + LOADED_PITCH_BASE) + LOADED_PITCH_LIFT;
            self.sound_for_all(holder_ref(sound), PLAYERS, 1.0, pitch, context);
        }
    }

    pub(super) fn crossbow_released(&mut self, stack: &ItemStack, remaining: i32) -> bool {
        let power = (use_duration(stack) - remaining) as f32 / charge_duration(stack, &mut self.random) as f32;
        power >= 1.0 && !stack.charged_projectiles().is_empty()
    }

    fn load_crossbow(&mut self, stack: &ItemStack, shared: &Shared) -> bool {
        let Some((slot, ammo)) = self.find_ammo(Held::ArrowsOrRockets) else {
            return false;
        };
        let drawn = self.draw(stack, slot, ammo, shared, false);
        if drawn.is_empty() {
            return false;
        }
        let hand = self.used_item_hand();
        let Some(mut held) = self.inventory.item_by_slot(hand).cloned() else {
            return false;
        };
        held.set_charged_projectiles(&drawn);
        self.inventory.set_item_by_slot(hand, Some(held));
        true
    }

    fn shoot_crossbow(&mut self, weapon: &mut ItemStack, hand: EquipmentSlot, origin: &mut UseOrigin) {
        let projectiles = weapon.charged_projectiles();
        weapon.set_charged_projectiles(&[]);
        let power = if projectiles.iter().any(is_rocket) { ROCKET_POWER } else { ARROW_POWER };
        let spread = self.wielder_value(weapon, "minecraft:projectile_spread", origin.shared, 0.0).max(0.0);
        let mut angles = Spread::new(projectiles.len(), spread);
        for (index, projectile) in projectiles.iter().enumerate().filter(|(_, projectile)| !projectile.is_empty()) {
            let angle = angles.next_angle(index);
            let wear = if is_rocket(projectile) { ROCKET_WEAR } else { ARROW_WEAR };
            let events = &origin.shared.world.levels[self.level].plugin_events;
            let defer = events.launch || events.shoot;
            self.loose_bolt(weapon, projectile, index, power, angle, origin, defer.then_some((hand, wear)));
            if defer { continue; }
            self.hurt_and_break(weapon, wear, hand, &mut Wear { shared: origin.shared, commands: origin.commands, scores: origin.scores });
            if weapon.is_empty() {
                break;
            }
        }
        let (advancements, mut rewards) = self.rewards(origin.commands, origin.shared, origin.scores.board, origin.announcements);
        let shot_with = if weapon.is_empty() { ItemStack::empty() } else { weapon.clone() };
        advancements.shot_crossbow(&shot_with, &mut rewards);
        self.award_item_used(weapon.type_item(), origin.commands, origin.scores);
    }

    fn crossbow_rocket(&self, projectile: &ItemStack, shared: &Shared) -> Option<Entity> {
        let [x, y, z] = self.movement.body.position;
        let position = [x, y + self.eye_height(shared) - f64::from(ROCKET_DROP), z];
        let mut entity = new_rocket(shared.next_entity_id(), position, projectile, Some((self.uuid(), self.entity_id)))?;
        shot_at_angle(&mut entity);
        Some(entity)
    }

    fn crossbow_bolt(&self, weapon: &ItemStack, projectile: &ItemStack, shared: &Shared) -> Option<Entity> {
        if is_rocket(projectile) {
            return self.crossbow_rocket(projectile, shared);
        }
        let mut entity = self.create_arrow(weapon, projectile, true, shared)?;
        if let Behavior::Arrow(state) = &mut entity.behavior {
            state.hit_sound = HIT_SOUND.to_owned();
        }
        Some(entity)
    }

    fn loose_bolt(&mut self, weapon: &ItemStack, projectile: &ItemStack, index: usize, power: f32, angle: f32, origin: &mut UseOrigin, deferred: Option<(EquipmentSlot, i32)>) {
        let Some(mut entity) = self.crossbow_bolt(weapon, projectile, origin.shared) else {
            return;
        };
        let [y_rot, x_rot] = self.movement.body.rotation;
        let up = view_vector(x_rot - UP_TILT, y_rot);
        let shot = rotated(view_vector(x_rot, y_rot), up, angle).map(f64::from);
        shoot(&mut entity, shot, power, UNCERTAINTY);
        let pitch = shot_pitch(index, &mut self.random);
        self.sound_for_all(registered(SHOOT_SOUND), PLAYERS, 1.0, pitch, &mut origin.context());
        if let Some((hand, wear)) = deferred {
            let shot = super::BowShot { weapon: weapon.clone(), projectile: projectile.clone(), hand, power, wear, crossbow: true };
            self.signal(super::super::sight::Signal::Shot(Box::new(entity), Box::new(shot)));
        } else { self.spawn_launched(entity, projectile, origin.shared, origin.commands); }
    }
}
