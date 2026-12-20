use std::sync::LazyLock;

use calcite_data::{Block, Direction, env_ids};
use calcite_random::RandomSource;
use calcite_worldgen::feature::shape::portal::step;
pub use calcite_worldgen::feature::shape::portal::{PortalShape, X, Z, find_any_shape, is_frame, portal_axis};

use super::Level;
use super::blocks::{Pos, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE, named};
use super::interaction::{Effect, with};

const AXIS: &str = "axis";
const PORTAL_FLAGS: u32 = UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE;
const PIGLIN_SPAWN_ODDS: i32 = 2000;

pub static PORTAL: LazyLock<Block> = LazyLock::new(|| named("minecraft:nether_portal"));

pub fn create_portal_blocks(shape: &PortalShape, level: &mut Level) {
    let state = with(PORTAL.default_state(), AXIS, axis_name(shape.axis));
    let far = step(step(shape.bottom_left, Direction::Up, shape.height - 1), shape.right, shape.width - 1);
    let low = [0, 1, 2].map(|axis| shape.bottom_left[axis].min(far[axis]));
    let high = [0, 1, 2].map(|axis| shape.bottom_left[axis].max(far[axis]));
    let mut changes = Vec::new();
    for z in low[2]..=high[2] {
        for y in low[1]..=high[1] {
            for x in low[0]..=high[0] {
                if level.plugin_events.smp.create { changes.push(([x, y, z], state, PORTAL_FLAGS)); }
                else { level.set_block([x, y, z], state, PORTAL_FLAGS); }
            }
        }
    }
    if !changes.is_empty() { level.fire_portal_event(changes); }
}

pub fn axis_name(axis: usize) -> &'static str {
    if axis == X { "x" } else { "z" }
}

pub fn find_empty_portal_shape(level: &Level, pos: Pos, preferred_axis: usize) -> Option<PortalShape> {
    let empty = |shape: &PortalShape| shape.is_valid() && shape.portal_blocks == 0;
    let first = find_any_shape(level, pos, preferred_axis);
    if empty(&first) {
        return Some(first);
    }
    let other = find_any_shape(level, pos, if preferred_axis == X { Z } else { X });
    empty(&other).then_some(other)
}

impl Level {
    pub(in crate::world) fn nether_portal_random_tick(&mut self, [x, y, z]: Pos, spawning_monsters: bool) {
        let difficulty = i32::from(self.world_hazard.get().difficulty());
        if !spawning_monsters || difficulty == 0 || !self.block_attribute(env_ids::NETHER_PORTAL_SPAWNS_PIGLIN, [x, y, z]).boolean() {
            return;
        }
        if self.random.next_int_bounded(PIGLIN_SPAWN_ODDS) >= difficulty {
            return;
        }
        let mut below = y;
        while self.block([x, below, z]).block() == *PORTAL {
            below -= 1;
        }
        self.queue_effect(Effect::PortalSpawn([x, below, z]));
    }
}
