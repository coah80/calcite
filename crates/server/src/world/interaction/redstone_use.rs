use std::sync::LazyLock;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::shape::wire::connection_state;
use calcite_worldgen::feature::LevelReader;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS, sound_event};
use super::super::redstone::with_front;
use super::using::{BlockUse, Hand, Outcome};
use super::{Effect, block_center, cycle, is_true, value, with, within_border};

const DELAY: &str = "delay";
const MODE: &str = "mode";
const SUBTRACT: &str = "subtract";
const POWER: &str = "power";
const LIT: &str = "lit";
const NONE: &str = "none";
const SIDE: &str = "side";
const CLICK_VOLUME: f32 = 0.3;
const SUBTRACT_PITCH: f32 = 0.55;
const COMPARE_PITCH: f32 = 0.5;
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];
const EGG_TRIES: usize = 1000;
const EGG_REACH: i32 = 16;
const EGG_HEIGHT: i32 = 8;
const EGG_EVENT: i32 = 2015;
const PACKED_MASK: i32 = 0xFF;

static COMPARATOR_CLICK: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.comparator.click"));

fn used(level: &mut Level, effects: &mut Vec<Effect>) -> BlockUse {
    level.drain_events(effects);
    BlockUse::Used(Outcome::default())
}

pub fn cycle_repeater(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !hand.may_build {
        return BlockUse::Pass;
    }
    level.set_block(pos, cycle(state, DELAY), UPDATE_ALL);
    used(level, effects)
}

pub fn switch_comparator(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !hand.may_build {
        return BlockUse::Pass;
    }
    let switched = cycle(state, MODE);
    let pitch = if value(switched, MODE) == Some(SUBTRACT) { SUBTRACT_PITCH } else { COMPARE_PITCH };
    level.play_sound_at(*COMPARATOR_CLICK, block_center(pos), CLICK_VOLUME, pitch, true);
    level.set_block(pos, switched, UPDATE_CLIENTS);
    if level.block(pos).block() == state.block() {
        level.refresh_comparator(switched, pos);
    }
    used(level, effects)
}

fn connected(state: BlockState, direction: Direction) -> bool {
    value(state, direction.name()).is_some_and(|side| side != NONE)
}

pub fn toggle_wire(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !hand.may_build {
        return BlockUse::Pass;
    }
    let sides = HORIZONTAL.map(|direction| connected(state, direction));
    let cross = sides.iter().all(|side| *side);
    if !cross && sides.iter().any(|side| *side) {
        return BlockUse::Pass;
    }
    let base = if cross {
        state.block().default_state()
    } else {
        HORIZONTAL.iter().fold(state.block().default_state(), |cross, side| with(cross, side.name(), SIDE))
    };
    let toggled = connection_state(level, with(base, POWER, value(state, POWER).unwrap_or("0")), pos);
    if toggled == state {
        return BlockUse::Pass;
    }
    level.set_block(pos, toggled, UPDATE_ALL);
    let orientation = level.initial_orientation(None, Some(Direction::Up));
    for direction in HORIZONTAL {
        let neighbor = direction.relative(pos);
        if connected(state, direction) != connected(toggled, direction) && level.redstone_conductor(level.block(neighbor), neighbor) {
            level.update_neighbors_except(neighbor, toggled.block(), Some(direction.opposite()), with_front(orientation, direction));
        }
    }
    used(level, effects)
}

pub fn light_ore(level: &mut Level, state: BlockState, pos: Pos) {
    for direction in Direction::ALL {
        if level.block(direction.relative(pos)).is_solid_render() {
            continue;
        }
        for axis in 0..3 {
            if axis != direction.axis() {
                level.random.next_float();
            }
        }
    }
    if !is_true(state, LIT) {
        level.set_block(pos, with(state, LIT, "true"), UPDATE_ALL);
    }
}

pub fn teleport_egg(level: &mut Level, state: BlockState, pos: Pos) {
    for _ in 0..EGG_TRIES {
        let random = &mut level.random;
        let dx = random.next_int_bounded(EGG_REACH) - random.next_int_bounded(EGG_REACH);
        let dy = random.next_int_bounded(EGG_HEIGHT) - random.next_int_bounded(EGG_HEIGHT);
        let dz = random.next_int_bounded(EGG_REACH) - random.next_int_bounded(EGG_REACH);
        let target = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
        let below = Direction::Down.relative(target);
        if level.block(target).is_air()
            && !level.block(below).is_air()
            && within_border(&level.border, target)
            && level.is_inside_build_height(target[1])
        {
            let packed = ((dx + EGG_REACH) & PACKED_MASK) << 16 | ((dy + EGG_HEIGHT) & PACKED_MASK) << 8 | (dz + EGG_REACH) & PACKED_MASK;
            let teleport = move |level: &mut Level| {
                if !level.block(target).is_air() { return; }
                level.level_event(EGG_EVENT, pos, packed);
                level.set_block(target, state, UPDATE_CLIENTS);
                level.remove_block(pos);
            };
            if level.plugin_events.flow {
                level.protected_change(pos, calcite_plugins::world_events::BlockAction::Flow(target), teleport);
            } else { teleport(level); }
            return;
        }
    }
}
