use calcite_data::BlockState;
use calcite_worldgen::feature::survive::can_survive;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS, named};
use super::super::game_events::{BLOCK_CHANGE, Context};
use super::super::interaction::{value, with};
use super::super::random_ticks::Precipitation;
use super::known;

const MOISTURE: &str = "moisture";
const DIRT: &str = "minecraft:dirt";
const WET: usize = 7;
const WATER_REACH: i32 = 4;

impl Level {
    pub(in crate::world) fn farmland_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        let moisture: usize = value(state, MOISTURE).and_then(|moisture| moisture.parse().ok()).unwrap_or(0);
        if self.near_water([x, y, z]) || self.is_raining_at([x, y + 1, z]) {
            if moisture < WET {
                self.set_block([x, y, z], with(state, MOISTURE, &WET.to_string()), UPDATE_CLIENTS);
            }
        } else if moisture > 0 {
            self.set_block([x, y, z], with(state, MOISTURE, &(moisture - 1).to_string()), UPDATE_CLIENTS);
        } else if !known().maintains_farmland.contains(self.block([x, y + 1, z])) {
            if let Some(base) = state.block().base_block() {
                let pos = [x, y, z];
                self.fade_block(pos, base.default_state(), move |level, next| level.turn_into(state, pos, next));
            }
        }
    }

    pub(in crate::world) fn farmland_tick(&mut self, state: BlockState, pos: Pos) {
        if !can_survive(state, self, pos) {
            self.turn_to_base_block(state, pos);
        }
    }

    fn turn_to_base_block(&mut self, state: BlockState, pos: Pos) {
        if let Some(base) = state.block().base_block() {
            self.turn_into(state, pos, base.default_state());
        }
    }

    pub(in crate::world) fn turn_path_to_dirt(&mut self, state: BlockState, pos: Pos) {
        self.turn_into(state, pos, named(DIRT).default_state());
    }

    fn turn_into(&mut self, state: BlockState, pos: Pos, base: BlockState) {
        self.push_entities_up(state, base, pos);
        self.set_block(pos, base, UPDATE_ALL);
        self.block_game_event(BLOCK_CHANGE, pos, Context::of(None, Some(base)));
    }

    fn near_water(&self, [x, y, z]: Pos) -> bool {
        let water = &known().water;
        (y..=y + 1).any(|ty| {
            (z - WATER_REACH..=z + WATER_REACH)
                .any(|tz| (x - WATER_REACH..=x + WATER_REACH).any(|tx| water.contains_fluid(self.block([tx, ty, tz]))))
        })
    }

    pub fn is_raining_at(&self, pos: Pos) -> bool {
        self.precipitation_at(pos) == Precipitation::Rain
    }
}
