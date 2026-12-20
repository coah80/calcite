use calcite_random::{LegacyRandom, RandomSource};

use super::vibration_source;
use crate::world::game_events::Context;
use calcite_data::GameEvent;
use super::data::SynchedData;
use super::entity::{Behavior, Entity};
use super::members::Member;
use super::tick::Effect;
use crate::physics::Aabb;
use crate::world::World;

const LIGHTNING_STRIKE: &str = "minecraft:lightning_strike";
const START_LIFE: i32 = 2;
const FLASH_ROLL: i32 = 3;
const FLASH_DELAY_ROLL: i32 = 10;
const FIRE_SOURCES: i32 = 4;
const NORMAL: u8 = 2;
const DAMAGE_RADIUS: f64 = 3.0;
const BOLT_HEIGHT: f64 = 6.0;
const STRIKE_DEPTH: f64 = 1.0e-6;
const VIEW_RADIUS: f64 = 15.0;

pub struct LightningState {
    life: i32,
    flashes: i32,
    pub visual_only: bool,
    pub cause: Option<u128>,
    pub blocks_set_on_fire: i32,
    pub hit: Vec<Member>,
}

pub struct ThunderHit {
    pub bolt: u128,
    pub area: Aabb,
    pub cause: Option<u128>,
}

impl LightningState {
    pub fn new() -> (LightningState, SynchedData) {
        (LightningState { life: START_LIFE, flashes: 0, visual_only: false, cause: None, blocks_set_on_fire: 0, hit: Vec::new() }, SynchedData::base())
    }

    pub fn construct(&mut self, random: &mut LegacyRandom) {
        random.next_long();
        self.flashes = random.next_int_bounded(FLASH_ROLL) + 1;
    }
}

fn state(entity: &mut Entity) -> &mut LightningState {
    match &mut entity.behavior {
        Behavior::Lightning(bolt) => bolt,
        _ => unreachable!("only lightning bolts tick as lightning"),
    }
}

pub fn bolt_record(entity: &Entity) -> Option<(i32, &[Member])> {
    match &entity.behavior {
        Behavior::Lightning(bolt) => Some((bolt.blocks_set_on_fire, &bolt.hit)),
        _ => None,
    }
}

pub fn record_hits(entity: &mut Entity, hits: &[Member]) {
    if let Behavior::Lightning(bolt) = &mut entity.behavior {
        for hit in hits {
            if !bolt.hit.contains(hit) {
                bolt.hit.push(*hit);
            }
        }
    }
}

fn block_of([x, y, z]: [f64; 3]) -> [i32; 3] {
    [x.floor() as i32, y.floor() as i32, z.floor() as i32]
}

fn spawn_fire(entity: &mut Entity, world: &mut World, level: usize, sources: i32) {
    if state(entity).visual_only {
        return;
    }
    let here = &mut world.levels[level];
    let pos = block_of(entity.body.position);
    if !here.can_spread_fire_around(pos) {
        return;
    }
    let mut placed = i32::from(here.place_lightning_fire(pos, entity.uuid));
    for _ in 0..sources {
        let random = &mut entity.random;
        let offset = [0; 3].map(|_| random.next_int_bounded(FLASH_ROLL) - 1);
        placed += i32::from(here.place_lightning_fire([pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]], entity.uuid));
    }
    state(entity).blocks_set_on_fire += placed;
}

fn strike(entity: &mut Entity, world: &mut World, level: usize) {
    if world.difficulty >= NORMAL {
        spawn_fire(entity, world, level, FIRE_SOURCES);
    }
    let [x, y, z] = entity.body.position;
    world.levels[level].lightning_struck(block_of([x, y - STRIKE_DEPTH, z]));
    let context = Context::of(Some(vibration_source(entity)), None);
    world.levels[level].game_event(GameEvent::named(LIGHTNING_STRIKE), entity.body.position, context);
}

fn flash(entity: &mut Entity, world: &mut World, level: usize) -> bool {
    let bolt = state(entity);
    if bolt.flashes == 0 {
        return false;
    }
    let delay = entity.random.next_int_bounded(FLASH_DELAY_ROLL);
    let bolt = state(entity);
    if bolt.life < -delay {
        bolt.flashes -= 1;
        bolt.life = 1;
        entity.random.next_long();
        spawn_fire(entity, world, level, 0);
    }
    true
}

fn damage_area([x, y, z]: [f64; 3]) -> Aabb {
    Aabb {
        min: [x - DAMAGE_RADIUS, y - DAMAGE_RADIUS, z - DAMAGE_RADIUS],
        max: [x + DAMAGE_RADIUS, y + BOLT_HEIGHT + DAMAGE_RADIUS, z + DAMAGE_RADIUS],
    }
}

pub fn view_area([x, y, z]: [f64; 3]) -> Aabb {
    Aabb {
        min: [x - VIEW_RADIUS, y - VIEW_RADIUS, z - VIEW_RADIUS],
        max: [x + VIEW_RADIUS, y + BOLT_HEIGHT + VIEW_RADIUS, z + VIEW_RADIUS],
    }
}

pub fn tick(entity: &mut Entity, world: &mut World, level: usize) -> Vec<Effect> {
    let mut effects = Vec::new();
    entity.base_tick(&world.levels[level], &mut effects);
    if state(entity).life == START_LIFE {
        strike(entity, world, level);
        effects.push(Effect::FlushLevelEvents);
    }
    state(entity).life -= 1;
    if state(entity).life < 0 && !flash(entity, world, level) {
        effects.push(Effect::LightningSeen);
        entity.removed = true;
        return effects;
    }
    let bolt = state(entity);
    if bolt.life >= 0 && !bolt.visual_only {
        let cause = bolt.cause;
        effects.push(Effect::ThunderHit(Box::new(ThunderHit { bolt: entity.uuid, area: damage_area(entity.body.position), cause })));
    }
    effects
}
