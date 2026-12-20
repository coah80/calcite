use calcite_java::mth;
use calcite_random::RandomSource;

use super::bobbing::{sees_sky, sound};
use super::{set_biting, state_mut};
use crate::game::entities::entity::Entity;
use crate::game::entities::members::Member;
use crate::game::entities::tick::Effect;
use crate::world::Level;

const RAIN_CHANCE: f32 = 0.25;
const COVER_CHANCE: f32 = 0.5;
const ANGLE_SPREAD: f64 = 9.188;
const APPROACH: f32 = 0.1;
const BUBBLE_CHANCE: f32 = 0.15;
const WAKE_SPEED: f32 = 0.04;
const SPLASH_VOLUME: f32 = 0.25;
const SPLASH_PITCH_SPREAD: f32 = 0.4;
const NIBBLE: (i32, i32) = (20, 40);
const HOOK_TIME: (i32, i32) = (20, 80);
const LURE_TIME: (i32, i32) = (100, 600);
const TEASE_BASE: f32 = 0.15;
const TEASE_RANGES: [(i32, f32); 3] = [(20, 0.05), (40, 0.02), (60, 0.01)];
const TEASE_DISTANCE: (f32, f32) = (25.0, 60.0);
const FULL_TURN: f32 = 360.0;
const BITE_LIFT: f64 = 0.5;
const SPLASH_BASE: f32 = 1.0;
const SPLASH_PER_WIDTH: f32 = 20.0;
const SPLASH_SPEED: f32 = 0.2;
const RETRIEVED_ITEM: i32 = 3;
const RETRIEVED_ENTITY: i32 = 5;
const RETRIEVED_FISH: i32 = 1;
const RETRIEVED_GROUNDED: i32 = 2;
const PULL: f64 = 0.1;
const TEASE_SCALE: f64 = 0.1;

fn next_int(random: &mut impl RandomSource, (min, max): (i32, i32)) -> i32 {
    if min >= max { min } else { random.next_int_bounded(max - min + 1) + min }
}

fn next_float(random: &mut impl RandomSource, min: f32, max: f32) -> f32 {
    if min >= max { min } else { random.next_float() * (max - min) + min }
}

fn radians(degrees: f32) -> f32 {
    degrees * mth::DEG_TO_RAD
}

pub(super) fn catching_fish(entity: &mut Entity, level: &Level, block: [i32; 3], effects: &mut Vec<Effect>) {
    let mut speed = 1;
    let above = [block[0], block[1] + 1, block[2]];
    if entity.random.next_float() < RAIN_CHANCE && level.is_raining_at(above) {
        speed += 1;
    }
    if entity.random.next_float() < COVER_CHANCE && !sees_sky(level, above) {
        speed -= 1;
    }
    let [x, y, z] = entity.body.position;
    let width = entity.size().width;
    let hook = state_mut(entity);
    if hook.nibble > 0 {
        hook.nibble -= 1;
        if hook.nibble <= 0 {
            hook.time_until_lured = 0;
            hook.time_until_hooked = 0;
            set_biting(entity, false);
            if level.plugin_events.fish { effects.push(Effect::Fishing("FAILED_ATTEMPT")); }
        }
    } else if hook.time_until_hooked > 0 {
        hook.time_until_hooked -= speed;
        if hook.time_until_hooked > 0 {
            let turn = entity.random.triangle(0.0, ANGLE_SPREAD) as f32;
            let hook = state_mut(entity);
            hook.fish_angle += turn;
            let angle = radians(hook.fish_angle);
            let (sin, cos) = (mth::sin(f64::from(angle)), mth::cos(f64::from(angle)));
            let remaining = hook.time_until_hooked as f32;
            let fish = [x + f64::from(sin * remaining * APPROACH), f64::from(mth::floor(y) as f32 + 1.0), z + f64::from(cos * remaining * APPROACH)];
            let below = [fish[0], fish[1] - 1.0, fish[2]].map(mth::floor);
            if level.fluid(below).kind().is_water() {
                if entity.random.next_float() < BUBBLE_CHANCE {
                    let at = [fish[0], fish[1] - f64::from(APPROACH), fish[2]];
                    effects.push(Effect::particles("minecraft:bubble", at, 1, [sin, 0.1, cos], 0.0));
                }
                let (wake_x, wake_z) = (sin * WAKE_SPEED, cos * WAKE_SPEED);
                effects.push(Effect::particles("minecraft:fishing", fish, 0, [wake_z, 0.01, -wake_x], 1.0));
                effects.push(Effect::particles("minecraft:fishing", fish, 0, [-wake_z, 0.01, wake_x], 1.0));
            }
        } else {
            if level.plugin_events.fish { effects.push(Effect::Fishing("BITE")); }
            let pitch = SPLASH_BASE + (entity.random.next_float() - entity.random.next_float()) * SPLASH_PITCH_SPREAD;
            effects.push(sound("minecraft:entity.fishing_bobber.splash", [x, y, z], SPLASH_VOLUME, pitch));
            let lifted = [x, y + BITE_LIFT, z];
            let count = (SPLASH_BASE + width * SPLASH_PER_WIDTH) as i32;
            effects.push(Effect::particles("minecraft:bubble", lifted, count, [width, 0.0, width], SPLASH_SPEED));
            effects.push(Effect::particles("minecraft:fishing", lifted, count, [width, 0.0, width], SPLASH_SPEED));
            let nibble = next_int(&mut entity.random, NIBBLE);
            state_mut(entity).nibble = nibble;
            set_biting(entity, true);
        }
    } else if hook.time_until_lured > 0 {
        hook.time_until_lured -= speed;
        let lured = hook.time_until_lured;
        let mut tease = TEASE_BASE;
        if let Some(&(limit, per_tick)) = TEASE_RANGES.iter().find(|(limit, _)| lured < *limit) {
            tease += (limit - lured) as f32 * per_tick;
        }
        if entity.random.next_float() < tease {
            let angle = radians(next_float(&mut entity.random, 0.0, FULL_TURN));
            let distance = next_float(&mut entity.random, TEASE_DISTANCE.0, TEASE_DISTANCE.1);
            let fish = [
                x + f64::from(mth::sin(f64::from(angle)) * distance) * TEASE_SCALE,
                f64::from(mth::floor(y) as f32 + 1.0),
                z + f64::from(mth::cos(f64::from(angle)) * distance) * TEASE_SCALE,
            ];
            let below = [fish[0], fish[1] - 1.0, fish[2]].map(mth::floor);
            if level.fluid(below).kind().is_water() {
                let count = 2 + entity.random.next_int_bounded(2);
                effects.push(Effect::particles("minecraft:splash", fish, count, [APPROACH, 0.0, APPROACH], 0.0));
            }
        }
        if state_mut(entity).time_until_lured <= 0 {
            let angle = next_float(&mut entity.random, 0.0, FULL_TURN);
            let hooked = next_int(&mut entity.random, HOOK_TIME);
            let hook = state_mut(entity);
            hook.fish_angle = angle;
            hook.time_until_hooked = hooked;
            if level.plugin_events.fish { effects.push(Effect::Fishing("LURED")); }
        }
    } else {
        let lured = next_int(&mut entity.random, LURE_TIME);
        let hook = state_mut(entity);
        hook.time_until_lured = lured - hook.lure;
    }
}

pub enum Reeled {
    Entity { hooked: Member, pull: [f64; 3] },
    Catch,
    Nothing,
}

pub fn retrieve(entity: &mut Entity, owner_position: [f64; 3], hooked_is_item: bool) -> (Reeled, i32) {
    let hook = state_mut(entity);
    let (reeled, mut damage) = match hook.hooked {
        Some(hooked) => {
            let [x, y, z] = entity.body.position;
            let pull = [owner_position[0] - x, owner_position[1] - y, owner_position[2] - z].map(|axis| axis * PULL);
            (Reeled::Entity { hooked, pull }, if hooked_is_item { RETRIEVED_ITEM } else { RETRIEVED_ENTITY })
        }
        None if hook.nibble > 0 => (Reeled::Catch, RETRIEVED_FISH),
        None => (Reeled::Nothing, 0),
    };
    if entity.body.on_ground {
        damage = RETRIEVED_GROUNDED;
    }
    (reeled, damage)
}
