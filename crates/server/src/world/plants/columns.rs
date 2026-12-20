use calcite_data::BlockState;
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::can_survive;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS};
use super::{AGE, known, number, with_number};

const UPDATE_INVISIBLE: u32 = 4;
const QUIET: u32 = UPDATE_INVISIBLE | UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
const MAX_HEIGHT: i32 = 3;
const MAX_AGE: usize = 15;
const FLOWER_AGE: usize = 8;
const TALL_FLOWER_CHANCE: f64 = 0.25;
const FLOWER_CHANCE: f64 = 0.1;

impl Level {
    pub(in crate::world) fn sugar_cane_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        let above = [x, y + 1, z];
        if !self.is_empty_block(above) {
            return;
        }
        let height = self.column_height(state, [x, y, z], i32::MAX, false);
        if height >= MAX_HEIGHT {
            return;
        }
        let age = number(state, AGE);
        if age == MAX_AGE {
            self.grow_with(above, state.block().default_state(), move |level, next| {
                level.set_block(above, next, UPDATE_ALL);
                level.set_block([x, y, z], with_number(state, AGE, 0), QUIET);
            });
        } else {
            self.set_block([x, y, z], with_number(state, AGE, age + 1), QUIET);
        }
    }

    pub(in crate::world) fn cactus_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        let above = [x, y + 1, z];
        if !self.is_empty_block(above) {
            return;
        }
        let age = number(state, AGE);
        let height = self.column_height(state, [x, y, z], MAX_HEIGHT, age == MAX_AGE);
        if height < 0 {
            return;
        }
        let block = state.block();
        if age == FLOWER_AGE && can_survive(block.default_state(), self, above) {
            let chance = if height >= MAX_HEIGHT { TALL_FLOWER_CHANCE } else { FLOWER_CHANCE };
            if self.random.next_double() <= chance {
                self.grow_block(above, known().cactus_flower, UPDATE_ALL);
            }
        } else if age == MAX_AGE && height < MAX_HEIGHT {
            self.grow_with(above, block.default_state(), move |level, next| {
                level.set_block(above, next, UPDATE_ALL);
                let young = with_number(state, AGE, 0);
                level.set_block([x, y, z], young, QUIET);
                level.neighbor_changed(young, above, block);
            });
        }
        if age < MAX_AGE {
            self.set_block([x, y, z], with_number(state, AGE, age + 1), QUIET);
        }
    }

    fn column_height(&self, state: BlockState, [x, y, z]: Pos, give_up_at: i32, give_up: bool) -> i32 {
        let mut height = 1;
        while self.block([x, y - height, z]).block() == state.block() {
            height += 1;
            if give_up && height == give_up_at {
                return -1;
            }
        }
        height
    }
}
