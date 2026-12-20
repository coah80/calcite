use calcite_data::damage_type_ids::ON_FIRE;
use calcite_data::tags;
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;

use super::water::{Status, surroundings, water_level_above};
use super::{BUBBLE_TIME, PADDLES, set_paddles, state_mut};
use crate::game::entities::entity::{BURN_DAMAGE, Entity};
use crate::game::entities::leash::{Around, tick_held};
use crate::game::entities::tick::Effect;
use crate::game::entities::vehicle;
use crate::game::play::DamageSource;
use crate::game::play::body::{Footstep, Place, view_vector};
use crate::game::sounds::sound_id;
use crate::physics::{Fluids, no_collision, no_entity_collision};
use crate::world::World;

pub const TIME_TO_EJECT: f32 = 60.0;
pub(super) const GRAVITY: f64 = 0.04;
pub(super) const MOVEMENT_OFFSET: f32 = 0.500_001;
const WATER_SURFACE_OFFSET: f64 = 0.101;
const WATER_FRICTION: f32 = 0.9;
const UNDER_WATER_FRICTION: f32 = 0.45;
const AIR_FRICTION: f32 = 0.9;
const FLOWING_SINK: f64 = -7.0e-4;
const UNDER_WATER_BUOYANCY: f32 = 0.01;
const BUOYANCY_SCALE: f64 = 0.65;
const BUOYANCY_DAMPING: f64 = 0.75;
const BUBBLE_TICKS: i32 = 60;
const CLIENT_SPLASH_DRAWS: usize = 3;
const DRAG_DOWN_EVENT: u8 = 71;
const PUSH_UP_EVENT: u8 = 72;
const DRAG_DOWN_IMPULSE: f64 = -0.7;
const PUSH_UP_SPEED: f64 = 0.6;
const PADDLE_SPEED: f32 = std::f32::consts::PI / 8.0;
const PADDLE_SOUND_TIME: f32 = std::f32::consts::PI / 4.0;
const FULL_TURN: f32 = std::f32::consts::TAU;
const NEUTRAL: i32 = 6;
const PADDLE_WATER: &str = "minecraft:entity.boat.paddle_water";
const PADDLE_LAND: &str = "minecraft:entity.boat.paddle_land";

pub fn begin(entity: &mut Entity, world: &World, level: usize) -> bool {
    let area = entity.bounding_box();
    let around = surroundings(world, level, &area);
    let boat = state_mut(entity).expect("only boats begin a boat tick");
    boat.old_status = boat.status;
    boat.status = Some(around.status);
    boat.water_level = around.water_level;
    if let Some(friction) = around.land_friction {
        boat.land_friction = friction;
    }
    if around.status.under_water() {
        boat.out_of_control_ticks += 1.0;
    } else {
        boat.out_of_control_ticks = 0.0;
    }
    boat.out_of_control()
}

pub fn tick(entity: &mut Entity, around: &Around, effects: &mut Vec<Effect>) {
    let (world, level) = (around.world, around.level);
    let old_position = entity.body.position;
    let controlled = super::state(entity).is_some_and(|boat| boat.controlled);
    vehicle::heal(entity);
    let burning = entity.start_burning(&world.levels[level], effects);
    if burning == Some(true) {
        vehicle::environmental_hit(entity, &DamageSource::of(ON_FIRE.get()), BURN_DAMAGE, world, level, effects);
    }
    entity.end_base_tick(&world.levels[level], burning);
    tick_held(entity, around, effects);
    if controlled {
        entity.body.delta = [0.0; 3];
    } else {
        set_paddles(&mut entity.data, [false, false]);
        float_boat(entity, world, level);
        let size = entity.size();
        let physique = super::physique(entity);
        let delta = entity.body.delta;
        entity.body.move_by(&Place { world, level, size }, &physique, delta);
    }
    entity.apply_block_effects(world, level, old_position, effects);
    entity.apply_block_effects_without_fall(world, level, old_position, effects);
    tick_bubble_column(entity, effects);
    paddle(entity, world, level, effects);
}

fn float_boat(entity: &mut Entity, world: &World, level: usize) {
    let height = entity.size().height;
    let gravity = entity.gravity(GRAVITY);
    let boat = state_mut(entity).expect("only boats float");
    let Some(status) = boat.status else {
        return;
    };
    let entering = boat.old_status == Some(Status::InAir) && !matches!(status, Status::InAir | Status::OnLand);
    if entering {
        surface(entity, world, level);
        return;
    }
    let mut vertical = -gravity;
    let mut buoyancy = 0.0;
    let friction = match status {
        Status::InWater => {
            buoyancy = (boat.water_level - entity.body.position[1]) / f64::from(height);
            WATER_FRICTION
        }
        Status::UnderFlowingWater => {
            vertical = FLOWING_SINK;
            WATER_FRICTION
        }
        Status::UnderWater => {
            buoyancy = f64::from(UNDER_WATER_BUOYANCY);
            UNDER_WATER_FRICTION
        }
        Status::InAir => AIR_FRICTION,
        Status::OnLand => boat.land_friction,
    };
    let [x, y, z] = entity.body.delta;
    let friction = f64::from(friction);
    entity.body.delta = [x * friction, y + vertical, z * friction];
    if buoyancy > 0.0 {
        let [x, y, z] = entity.body.delta;
        entity.body.delta = [x, (y + buoyancy * (GRAVITY / BUOYANCY_SCALE)) * BUOYANCY_DAMPING, z];
    }
}

fn surface(entity: &mut Entity, world: &World, level: usize) {
    let height = entity.size().height;
    let area = entity.bounding_box();
    let last_yd = state_mut(entity).expect("only boats surface").last_yd;
    state_mut(entity).expect("only boats surface").water_level = entity.body.position[1] + f64::from(height);
    let above = water_level_above(&world.levels[level], &area, last_yd);
    let target = f64::from(above - height) + WATER_SURFACE_OFFSET;
    let [x, y, z] = entity.body.position;
    let surfaced = area.moved([0.0, target - y, 0.0]);
    if no_collision(world, level, surfaced, Fluids::Pass) && no_entity_collision(&surfaced, &entity.body.colliders) {
        entity.body.set_position([x, target, z]);
        entity.body.delta[1] = 0.0;
        state_mut(entity).expect("only boats surface").last_yd = 0.0;
    }
    state_mut(entity).expect("only boats surface").status = Some(Status::InWater);
}

pub fn above_bubble_column(entity: &mut Entity, drag_down: bool) -> Option<bool> {
    let boat = state_mut(entity)?;
    boat.above_bubble_column = true;
    boat.bubble_down = drag_down;
    let under_water = boat.under_water();
    if entity.data.int(BUBBLE_TIME) == 0 {
        entity.data.set(BUBBLE_TIME, EntityValue::Int(BUBBLE_TICKS));
    }
    let splashes = !under_water && entity.random.next_int_bounded(100) == 0;
    if splashes {
        for _ in 0..CLIENT_SPLASH_DRAWS {
            entity.random.next_float();
        }
    }
    Some(splashes)
}

fn tick_bubble_column(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let boat = state_mut(entity).expect("only boats bubble");
    let (above, down) = (boat.above_bubble_column, boat.bubble_down);
    if !above {
        entity.data.set(BUBBLE_TIME, EntityValue::Int(0));
    }
    let bubble_time = entity.data.int(BUBBLE_TIME);
    if bubble_time <= 0 {
        return;
    }
    let left = bubble_time - 1;
    entity.data.set(BUBBLE_TIME, EntityValue::Int(left));
    if BUBBLE_TICKS - left - 1 > 0 && left == 0 {
        entity.data.set(BUBBLE_TIME, EntityValue::Int(0));
        if down {
            state_mut(entity).expect("only boats bubble").controlled = false;
            effects.push(Effect::Eject);
        }
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, if down { DRAG_DOWN_EVENT } else { PUSH_UP_EVENT })));
        bubble_effect(entity, down);
    }
    state_mut(entity).expect("only boats bubble").above_bubble_column = false;
}

fn bubble_effect(entity: &mut Entity, down: bool) {
    if super::state(entity).is_some_and(|boat| boat.controlled) {
        return;
    }
    let [x, y, z] = entity.body.delta;
    entity.body.delta = if down { [x, y + DRAG_DOWN_IMPULSE, z] } else { [x, PUSH_UP_SPEED, z] };
}

fn paddle(entity: &mut Entity, world: &World, level: usize, effects: &mut Vec<Effect>) {
    let controlled = super::state(entity).is_some_and(|boat| boat.controlled);
    for (side, slot) in PADDLES.into_iter().enumerate() {
        let paddling = entity.data.boolean(slot) && controlled;
        let position = super::state(entity).expect("only boats paddle").paddle_positions[side];
        if !paddling {
            state_mut(entity).expect("only boats paddle").paddle_positions[side] = 0.0;
            continue;
        }
        let sounds = !entity.silent() && position % FULL_TURN <= PADDLE_SOUND_TIME && (position + PADDLE_SPEED) % FULL_TURN >= PADDLE_SOUND_TIME;
        if sounds && let Some(sound) = paddle_sound(entity, world, level) {
            let [view_x, _, view_z] = view_vector(entity.body.rotation[1], entity.body.rotation[0]);
            let (dx, dz) = if side == 1 { (-view_z, view_x) } else { (view_z, -view_x) };
            let pitch = 0.8 + 0.4 * entity.random.next_float();
            let [x, y, z] = entity.body.position;
            effects.push(Effect::Sound(Footstep { sound: sound_id(sound).into(), volume: 1.0, pitch, position: [x + dx, y, z + dz] }, NEUTRAL));
        }
        state_mut(entity).expect("only boats paddle").paddle_positions[side] = position + PADDLE_SPEED;
    }
}

fn paddle_sound(entity: &Entity, world: &World, level: usize) -> Option<&'static str> {
    match surroundings(world, level, &entity.bounding_box()).status {
        Status::InWater | Status::UnderWater | Status::UnderFlowingWater => Some(PADDLE_WATER),
        Status::OnLand => Some(PADDLE_LAND),
        Status::InAir => None,
    }
}

pub fn cannot_be_pushed_onto(kind: usize) -> bool {
    tags().get("minecraft:entity_type", "minecraft:cannot_be_pushed_onto_boats").is_some_and(|types| types.contains(&(kind as u32)))
}
