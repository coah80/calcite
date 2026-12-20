use calcite_data::{Block, BlockState, GameEvent, ShapeRule, tagged};
use calcite_items::{ItemStack, Patch};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, EntityValue};
use calcite_worldgen::feature::survive::can_survive;

use super::data::{SILENT, SynchedData};
use super::entity::{Behavior, Entity};
use super::sections::block_of;
use super::load_codecs::compound_tag;
use super::states::{block_state, encode_state};
use crate::game::value_input::Input;
use super::tick::Effect;
use super::vibrations::vibration_source;
use super::falling_land::{Crack, Hurting, land};
use crate::world::game_events::Context;
use crate::game::play::body::{Landing, Place};
use crate::game::play::pack_block_position;
use crate::physics::length_squared;
use crate::world::clip::ClipFluid;
use crate::world::interaction::solidified_powder;
use crate::world::{Level, World};
use calcite_physics::ClipBlock;
use crate::world::falling::{Fall, is_free};
use crate::world::portal_kind::END;
use crate::world::blocks::UPDATE_ALL;
use crate::world::destroy_event::destroyed_by;

const GRAVITY: f64 = 0.04;
const AIR_DRAG: f32 = 0.98;
const MOVEMENT_OFFSET: f32 = 0.500_001;
const LANDING_DAMPING: [f64; 3] = [0.7, -0.5, 0.7];
const LOST_AFTER: i32 = 100;
const DROPPED_AFTER: i32 = 600;
const DEFAULT_FALL_DAMAGE_MAX: i32 = 40;
const MAX_VINE_FACES: usize = 5;
const VINE_FACES: [&str; 5] = ["up", "north", "east", "south", "west"];
const ANVIL_TAG: &str = "minecraft:anvil";
const MOVING_PISTON: &str = "minecraft:moving_piston";
const SAND: &str = "minecraft:sand";
const BLOCK_REGISTRY: &str = "minecraft:block";
const START_POS: u8 = 8;
const CENTER: f64 = 0.5;
const BLOCK_DESTROY: &str = "minecraft:block_destroy";
const WATERLOGGED: &str = "waterlogged";
const ANVIL_LANDS: i32 = 1031;
const ANVIL_BREAKS: i32 = 1029;

pub struct FallingState {
    pub state: BlockState,
    time: i32,
    drop_item: bool,
    cancel_drop: bool,
    hurt_entities: bool,
    fall_damage_per_distance: f32,
    fall_damage_max: i32,
    block_data: Option<Compound>,
    requires_precise_position: bool,
}

impl FallingState {
    pub fn new() -> (FallingState, SynchedData) {
        let mut data = SynchedData::base();
        data.define(EntityValue::BlockPos(0));
        let state = FallingState {
            state: sand(),
            time: 0,
            drop_item: true,
            cancel_drop: false,
            hurt_entities: false,
            fall_damage_per_distance: 0.0,
            fall_damage_max: DEFAULT_FALL_DAMAGE_MAX,
            block_data: None,
            requires_precise_position: false,
        };
        (state, data)
    }

    pub fn load(&mut self, input: &mut Input) {
        self.state = input.read("BlockState", block_state).unwrap_or_else(sand);
        self.time = input.int_or("Time", 0);
        let anvil = is_anvil(self.state.block());
        self.hurt_entities = input.boolean_or("HurtEntities", anvil);
        self.fall_damage_per_distance = input.float_or("FallHurtAmount", 0.0);
        self.fall_damage_max = input.int_or("FallHurtMax", DEFAULT_FALL_DAMAGE_MAX);
        self.drop_item = input.boolean_or("DropItem", true);
        self.block_data = input.read("TileEntityData", compound_tag);
        self.cancel_drop = input.boolean_or("CancelDrop", false);
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put("BlockState", encode_state(self.state));
        put("Time", Tag::Int(self.time));
        put("DropItem", Tag::Byte(i8::from(self.drop_item)));
        put("HurtEntities", Tag::Byte(i8::from(self.hurt_entities)));
        put("FallHurtAmount", Tag::Float(self.fall_damage_per_distance));
        put("FallHurtMax", Tag::Int(self.fall_damage_max));
        if let Some(data) = &self.block_data {
            put("TileEntityData", Tag::Compound(data.clone()));
        }
        put("CancelDrop", Tag::Byte(i8::from(self.cancel_drop)));
    }

    pub fn requires_precise_position(&self) -> bool {
        self.requires_precise_position
    }
}

pub fn start_falling(entity: &mut Entity, fall: &Fall) {
    let [x, y, z] = fall.pos;
    entity.body.position = [f64::from(x) + CENTER, f64::from(y), f64::from(z) + CENTER];
    entity.data.set(START_POS, EntityValue::BlockPos(pack_block_position(x, y, z)));
    let falling = state(entity);
    falling.state = fall.state;
    falling.cancel_drop = !fall.drops;
    if let Some((per_distance, max)) = fall.hurts {
        falling.hurt_entities = true;
        falling.fall_damage_per_distance = per_distance;
        falling.fall_damage_max = max;
    }
}

fn sand() -> BlockState {
    Block::from_name(SAND).expect("vanilla has sand").default_state()
}

pub fn is_anvil(block: Block) -> bool {
    in_block_tag(ANVIL_TAG, block)
}

fn in_block_tag(name: &str, block: Block) -> bool {
    tagged(BLOCK_REGISTRY, name, u32::from(block.id()))
}

fn state(entity: &mut Entity) -> &mut FallingState {
    match &mut entity.behavior {
        Behavior::Falling(falling) => falling,
        _ => unreachable!("only falling blocks tick as falling blocks"),
    }
}

pub fn tick(entity: &mut Entity, world: &mut World, level: usize, entity_drops: bool) -> Vec<Effect> {
    let mut effects = Vec::new();
    if state(entity).state.is_air() {
        entity.removed = true;
        return effects;
    }
    state(entity).time += 1;
    let block = state(entity).state.block();
    let old_position = entity.body.position;
    entity.apply_gravity(entity.gravity(GRAVITY));
    let size = entity.size();
    let physique = physique(entity);
    let delta = entity.body.delta;
    entity.body.move_by(&Place { world, level, size }, &physique, delta);
    entity.apply_block_effects(world, level, old_position, &mut effects);
    let crossed = entity.handle_portal(world, level, &mut effects);
    let duplicated = crossed.is_some_and(|to| [level, to].iter().any(|&end| world.levels[end].name == END));
    if !entity.removed || duplicated {
        settle(entity, (world, level), (old_position, block), entity_drops, &mut effects);
    }
    entity.body.delta = entity.body.delta.map(|value| value * f64::from(AIR_DRAG));
    let [vertical, horizontal] = entity.body.collisions();
    state(entity).requires_precise_position = horizontal || vertical;
    effects
}

fn stuck_in_water(entity: &Entity, place: &Level, old_position: [f64; 3]) -> Option<[i32; 3]> {
    let pos = block_of(entity.body.position);
    let stuck = place.block(pos).fluid().is_water().then_some(pos);
    if length_squared(entity.body.delta) <= 1.0 {
        return stuck;
    }
    let hit = place.clip_for(old_position, entity.body.position, (ClipBlock::Collider, ClipFluid::SourceOnly), &entity.collision_context());
    if !hit.miss && place.block(hit.pos).fluid().is_water() { Some(hit.pos) } else { stuck }
}

pub(super) fn land_falling(entity: &mut Entity, (world, level): (&World, usize), landing: &Landing, effects: &mut Vec<Effect>) {
    let falling = state(entity);
    let hurting = falling.hurt_entities.then_some(Hurting { per_distance: falling.fall_damage_per_distance, max: falling.fall_damage_max });
    let current = falling.state;
    match land(entity, (world, level), (current, landing), hurting, effects) {
        Crack::Kept => {}
        Crack::Into(next) => state(entity).state = next,
        Crack::Broken => state(entity).cancel_drop = true,
    }
}

fn settle(entity: &mut Entity, (world, level): (&mut World, usize), (old_position, block): ([f64; 3], Block), entity_drops: bool, effects: &mut Vec<Effect>) {
    let concrete = state(entity).state.block().shape_rule() == ShapeRule::ConcretePowder;
    let stuck = if concrete { stuck_in_water(entity, &world.levels[level], old_position) } else { None };
    let pos = stuck.unwrap_or_else(|| block_of(entity.body.position));
    let on_ground = entity.body.on_ground;
    let falling = state(entity);
    let time = falling.time;
    let dropping = falling.drop_item && entity_drops;
    let world_level = &mut world.levels[level];
    if !on_ground && stuck.is_none() {
        let outside = pos[1] <= world_level.min_y() || pos[1] > world_level.max_y();
        if time > LOST_AFTER && outside || time > DROPPED_AFTER {
            if dropping {
                effects.push(Effect::Drop(ItemStack::new(block.item(), 1, Patch::default())));
            }
            effects.push(Effect::Discard);
        }
        return;
    }
    let current = world_level.block(pos);
    entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] * LANDING_DAMPING[axis]);
    if current.block().name() == MOVING_PISTON {
        return;
    }
    if state(entity).cancel_drop {
        effects.push(Effect::Discard);
        effects.extend(broken_after_fall(entity, block, pos));
        return;
    }
    let below = world_level.block([pos[0], pos[1] - 1, pos[2]]);
    let settled = !is_free(below) || stuck.is_some();
    let survives = settled && can_survive(state(entity).state, world_level, pos);
    if replaceable_by_falling(current) && survives {
        let mut placing = state(entity).state;
        if current.fluid().is_water_source() {
            placing = placing.with_named(WATERLOGGED, "true").unwrap_or(placing);
            state(entity).state = placing;
        }
        if world_level.plugin_events.change {
            effects.push(Effect::LandBlock(pos, placing, dropping));
        } else {
            place_fallen(entity, world_level, pos, placing, dropping, effects);
        }
    } else {
        effects.push(Effect::Discard);
        if dropping {
            effects.extend(broken_after_fall(entity, block, pos));
            effects.push(Effect::Drop(ItemStack::new(block.item(), 1, Patch::default())));
        }
    }
}

pub(super) fn place_fallen(entity: &mut Entity, world_level: &mut Level, pos: [i32; 3], placing: BlockState, dropping: bool, effects: &mut Vec<Effect>) {
    let current = world_level.block(pos);
    let block = placing.block();
    let concrete = block.shape_rule() == ShapeRule::ConcretePowder;
    if world_level.set_block(pos, placing, UPDATE_ALL) {
            let packed = pack_block_position(pos[0], pos[1], pos[2]);
            let placed = i32::from(world_level.block(pos).id());
            effects.push(Effect::ToTrackers(play::block_update(packed, placed)));
            effects.push(Effect::ToTrackers(play::add_transient_block(packed, placed)));
            effects.push(Effect::Discard);
            effects.extend(on_land(entity, block, pos));
            let falling = state(entity);
            if let Some(data) = &falling.block_data
                && falling.state.block_entity_type().is_some()
            {
                world_level.merge_falling_data(pos, data);
            }
            if let Some(concrete) = solidified_powder(world_level, placing, current, pos).filter(|_| concrete) {
                world_level.set_block(pos, concrete, UPDATE_ALL);
            }
        } else if dropping {
            effects.push(Effect::Discard);
            effects.extend(broken_after_fall(entity, block, pos));
            effects.push(Effect::Drop(ItemStack::new(block.item(), 1, Patch::default())));
        }
}

fn on_land(entity: &Entity, block: Block, pos: [i32; 3]) -> Vec<Effect> {
    if is_anvil(block) && !entity.data.boolean(SILENT) {
        return vec![Effect::LevelEvent(ANVIL_LANDS, pos, 0)];
    }
    Vec::new()
}

fn broken_after_fall(entity: &mut Entity, block: Block, pos: [i32; 3]) -> Vec<Effect> {
    let falling = state(entity).state;
    let silent = entity.data.boolean(SILENT);
    if is_anvil(block) {
        return if silent { Vec::new() } else { vec![Effect::LevelEvent(ANVIL_BREAKS, pos, 0)] };
    }
    if let Some(event) = block.speleothem_landing_event() {
        return if silent { Vec::new() } else { vec![Effect::LevelEvent(event, pos, 0)] };
    }
    if block.shape_rule() != ShapeRule::Brushable {
        return Vec::new();
    }
    let area = entity.bounding_box();
    let center = [0, 1, 2].map(|axis| (area.min[axis] + area.max[axis]) * CENTER);
    let context = Context::of(Some(vibration_source(entity)), None);
    vec![
        Effect::LevelEvent(destroyed_by(silent), center.map(|axis| axis.floor() as i32), i32::from(falling.id())),
        Effect::GameEvent(GameEvent::named(BLOCK_DESTROY), center, context),
    ]
}

fn replaceable_by_falling(state: BlockState) -> bool {
    match state.block().name() {
        "minecraft:pitcher_crop" | "minecraft:scaffolding" => false,
        "minecraft:snow" => state.with_named("layers", "1") == Some(state),
        "minecraft:vine" => {
            let faces = VINE_FACES
                .iter()
                .filter(|face| state.with_named(face, "true") == Some(state))
                .count();
            faces < MAX_VINE_FACES
        }
        _ => state.is_multiface() || state.block().is_replaceable(),
    }
}

pub fn physique(entity: &Entity) -> crate::game::play::body::Physique {
    super::landing::inert_physique(entity, GRAVITY, MOVEMENT_OFFSET)
}
