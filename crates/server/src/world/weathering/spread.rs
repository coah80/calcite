use calcite_data::BlockState;
use calcite_lighting::light_dampening_into;
use calcite_lighting::pos::Direction;
use calcite_random::RandomSource;

use super::super::{Level, LightReader};
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::interaction::{value, with_bool};
use super::known;

const SNOWY: &str = "snowy";
const LAYERS: &str = "layers";
const THIN_SNOW: &str = "1";
const SPREAD_LIGHT: i32 = 9;
const ATTEMPTS: usize = 4;
const FULL_FLUID: u8 = 8;
const OPAQUE: u8 = 15;

impl Level {
    pub(in crate::world) fn spreading_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        let block = state.block();
        let Some(base) = block.base_block() else {
            return;
        };
        if !self.can_stay_alive(state, [x, y, z]) {
            self.set_block([x, y, z], base.default_state(), UPDATE_ALL);
            return;
        }
        if self.max_local_raw_brightness([x, y + 1, z]) < SPREAD_LIGHT {
            return;
        }
        let spread = block.default_state();
        for _ in 0..ATTEMPTS {
            let target = [
                x + self.random.next_int_bounded(3) - 1,
                y + self.random.next_int_bounded(5) - 3,
                z + self.random.next_int_bounded(3) - 1,
            ];
            if self.block(target).block() == base && self.can_propagate(spread, target) {
                let snowy = self.block([target[0], target[1] + 1, target[2]]).in_snow();
                self.spread_block([x, y, z], target, with_bool(spread, SNOWY, snowy), UPDATE_ALL);
            }
        }
    }

    pub(in crate::world) fn nylium_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        if light_dampening_into(state, self.block([x, y + 1, z]), Direction::Up) >= OPAQUE {
            self.set_block([x, y, z], known().netherrack.default_state(), UPDATE_ALL);
        }
    }

    fn can_stay_alive(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        let above = self.block([x, y + 1, z]);
        if above.block() == known().snow && value(above, LAYERS) == Some(THIN_SNOW) {
            return true;
        }
        if above.fluid().amount() == FULL_FLUID {
            return false;
        }
        light_dampening_into(state, above, Direction::Up) < OPAQUE
    }

    fn can_propagate(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        self.can_stay_alive(state, [x, y, z]) && !known().water.contains_fluid(self.block([x, y + 1, z]))
    }
}
