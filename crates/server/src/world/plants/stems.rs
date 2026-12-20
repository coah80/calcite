use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS};
use super::super::interaction::with;
use super::{AGE, HORIZONTAL, block_tag, number, with_number};

const GROWTH_LIGHT: i32 = 9;
const MAX_AGE: usize = 7;
const FACING: &str = "facing";

impl Level {
    pub(in crate::world) fn stem_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.raw_brightness(pos, 0) < GROWTH_LIGHT {
            return;
        }
        let block = state.block();
        if !self.grows_now(block, pos) {
            return;
        }
        let age = number(state, AGE);
        if age < MAX_AGE {
            self.grow_block(pos, with_number(state, AGE, age + 1), UPDATE_CLIENTS);
            return;
        }
        let direction = HORIZONTAL[self.random.next_int_bounded(HORIZONTAL.len() as i32) as usize];
        let beside = direction.relative(pos);
        let below = self.block(Direction::Down.relative(beside));
        let (Some(fruit), Some(attached)) = (block.stem_fruit(), block.stem_partner()) else {
            return;
        };
        if self.block(beside).is_air() && block_tag(block.random_tick_name()).contains(below) {
            self.grow_with(beside, fruit.default_state(), move |level, next| {
                level.set_block(beside, next, UPDATE_ALL);
                level.set_block(pos, with(attached.default_state(), FACING, direction.name()), UPDATE_ALL);
            });
        }
    }
}
