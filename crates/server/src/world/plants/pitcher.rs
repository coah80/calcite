use calcite_data::BlockState;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS};
use super::super::interaction::{value, with};
use super::{AGE, known, number, with_number};

const MAX_AGE: usize = 4;
const DOUBLE_FROM: usize = 3;
const GROWTH_LIGHT: i32 = 8;
const HALF: &str = "half";
const LOWER: &str = "lower";
const UPPER: &str = "upper";

fn is_lower(state: BlockState) -> bool {
    state.block() == known().pitcher_crop && value(state, HALF) == Some(LOWER)
}

impl Level {
    pub(in crate::world) fn pitcher_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.grows_now(state.block(), pos) {
            self.grow_pitcher(state, pos);
        }
    }

    pub(super) fn pitcher_can_grow(&self, state: BlockState, pos: Pos) -> bool {
        self.pitcher_lower_half(state, pos)
            .is_some_and(|(lower, lower_state)| self.pitcher_room(lower, lower_state, number(lower_state, AGE) + 1))
    }

    pub(super) fn pitcher_bonemeal(&mut self, state: BlockState, pos: Pos) {
        if let Some((lower, lower_state)) = self.pitcher_lower_half(state, pos) {
            self.grow_pitcher(lower_state, lower);
        }
    }

    fn grow_pitcher(&mut self, lower_state: BlockState, [x, y, z]: Pos) {
        let age = (number(lower_state, AGE) + 1).min(MAX_AGE);
        if !self.pitcher_room([x, y, z], lower_state, age) {
            return;
        }
        let grown = with_number(lower_state, AGE, age);
        self.grow_with([x, y, z], grown, move |level, grown| {
            level.set_block([x, y, z], grown, UPDATE_CLIENTS);
            if age >= DOUBLE_FROM && grown.block() == lower_state.block() {
                level.set_block([x, y + 1, z], with(grown, HALF, UPPER), UPDATE_ALL);
            }
        });
    }

    fn pitcher_room(&self, [x, y, z]: Pos, lower_state: BlockState, age: usize) -> bool {
        let above = self.block([x, y + 1, z]);
        number(lower_state, AGE) < MAX_AGE
            && self.raw_brightness([x, y, z], 0) >= GROWTH_LIGHT
            && self.is_inside_build_height(y + 1)
            && (age < DOUBLE_FROM || above.is_air() || above.block() == known().pitcher_crop)
    }

    fn pitcher_lower_half(&self, state: BlockState, [x, y, z]: Pos) -> Option<(Pos, BlockState)> {
        if is_lower(state) {
            return Some(([x, y, z], state));
        }
        let below = self.block([x, y - 1, z]);
        is_lower(below).then_some(([x, y - 1, z], below))
    }
}
