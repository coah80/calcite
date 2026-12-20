use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::interaction::{value, with};
use super::{AGE, known, number, with_number};

const LEAVES: &str = "leaves";
const STAGE: &str = "stage";
const NONE: &str = "none";
const SMALL: &str = "small";
const LARGE: &str = "large";
const GROWTH_LIGHT: i32 = 9;
const ODDS: i32 = 3;
const MAX_HEIGHT: i32 = 16;
const FINAL_FROM: i32 = 11;
const FINAL_CHANCE: f32 = 0.25;
const LAST_HEIGHT: i32 = 15;

impl Level {
    pub(in crate::world) fn bamboo_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        if number(state, STAGE) != 0 {
            return;
        }
        let above = [x, y + 1, z];
        if self.random.next_int_bounded(ODDS) == 0 && self.is_empty_block(above) && self.raw_brightness(above, 0) >= GROWTH_LIGHT {
            let height = self.bamboo_below([x, y, z]) + 1;
            if height < MAX_HEIGHT {
                self.grow_bamboo(state, [x, y, z], height);
            }
        }
    }

    pub(in crate::world) fn bamboo_sapling_random_tick(&mut self, [x, y, z]: Pos) {
        let above = [x, y + 1, z];
        if self.random.next_int_bounded(ODDS) == 0 && self.is_empty_block(above) && self.raw_brightness(above, 0) >= GROWTH_LIGHT {
            self.grow_bamboo_sapling([x, y, z]);
        }
    }

    pub(super) fn grow_bamboo_sapling(&mut self, [x, y, z]: Pos) {
        self.spread_block([x, y, z], [x, y + 1, z], with(known().bamboo, LEAVES, SMALL), UPDATE_ALL);
    }

    pub(super) fn bamboo_can_grow(&self, [x, y, z]: Pos) -> bool {
        let above = self.bamboo_above([x, y, z]);
        let below = self.bamboo_below([x, y, z]);
        let growth = [x, y + above + 1, z];
        above + below + 1 < MAX_HEIGHT
            && number(self.block([x, y + above, z]), STAGE) != 1
            && self.is_inside_build_height(growth[1])
            && self.is_empty_block(growth)
    }

    pub(super) fn bamboo_bonemeal(&mut self, [x, y, z]: Pos) {
        let above = self.bamboo_above([x, y, z]);
        let total = above + self.bamboo_below([x, y, z]) + 1;
        let count = 1 + self.random.next_int_bounded(2);
        for step in 0..count {
            let top = [x, y + above + step, z];
            let top_state = self.block(top);
            let growth = [x, top[1] + 1, z];
            if total + step >= MAX_HEIGHT || number(top_state, STAGE) == 1 || !self.is_empty_block(growth) || !self.is_inside_build_height(growth[1]) {
                return;
            }
            self.grow_bamboo(top_state, top, total + step);
        }
    }

    fn bamboo_above(&self, [x, y, z]: Pos) -> i32 {
        let bamboo = known().bamboo.block();
        let mut height = 0;
        while height < MAX_HEIGHT && self.block([x, y + height + 1, z]).block() == bamboo {
            height += 1;
        }
        height
    }

    fn bamboo_below(&self, [x, y, z]: Pos) -> i32 {
        let bamboo = known().bamboo.block();
        let mut height = 0;
        while height < MAX_HEIGHT && self.block([x, y - height - 1, z]).block() == bamboo {
            height += 1;
        }
        height
    }

    fn grow_bamboo(&mut self, state: BlockState, [x, y, z]: Pos, height: i32) {
        let bamboo = known().bamboo;
        let below = self.block([x, y - 1, z]);
        let two_below_pos = [x, y - 2, z];
        let two_below = self.block(two_below_pos);
        let below_is_bamboo = below.block() == bamboo.block();
        let mut leaves = NONE;
        if height >= 1 {
            if !below_is_bamboo || value(below, LEAVES) == Some(NONE) {
                leaves = SMALL;
            } else {
                leaves = LARGE;

            }
        }
        let age = if number(state, AGE) != 1 && two_below.block() != bamboo.block() { 0 } else { 1 };
        let stage = if (height < FINAL_FROM || self.random.next_float() >= FINAL_CHANCE) && height != LAST_HEIGHT { 0 } else { 1 };
        let grown = with_number(with_number(with(bamboo, LEAVES, leaves), AGE, age), STAGE, stage);
        self.spread_with([x, y, z], [x, y + 1, z], grown, move |level, grown| {
            if leaves == LARGE && two_below.block() == bamboo.block() {
                level.set_block([x, y - 1, z], with(below, LEAVES, SMALL), UPDATE_ALL);
                level.set_block(two_below_pos, with(two_below, LEAVES, NONE), UPDATE_ALL);
            }
            level.set_block([x, y + 1, z], grown, UPDATE_ALL);
        });
    }
}
