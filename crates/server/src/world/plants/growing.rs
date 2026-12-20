use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::interaction::with_bool;
use super::{AGE, known, number, with_number};

const MAX_AGE: usize = 25;
const BERRIES: &str = "berries";
const BERRY_CHANCE: f32 = 0.11;
const NETHER_VINE_DECAY: f64 = 0.826;

fn can_grow_into(head: Block, target: BlockState) -> bool {
    if head.grows_into_water() { target.block() == known().water } else { target.is_air() }
}

impl Level {
    pub(in crate::world) fn growing_plant_random_tick(&mut self, state: BlockState, pos: Pos) {
        let block = state.block();
        let age = number(state, AGE);
        if age >= MAX_AGE || self.random.next_double() >= block.random_tick_chance() {
            return;
        }
        let Some(direction) = block.growth_direction() else {
            return;
        };
        let growth = direction.relative(pos);
        if can_grow_into(block, self.block(growth)) {
            let mut grown = with_number(state, AGE, (age + 1) % (MAX_AGE + 1));
            if state.block().property(BERRIES).is_some() {
                grown = with_bool(grown, BERRIES, self.random.next_float() < BERRY_CHANCE);
            }
            self.spread_block(pos, growth, grown, UPDATE_ALL);
        }
    }

    pub(super) fn plant_head_can_grow(&self, state: BlockState, pos: Pos) -> bool {
        let Some(direction) = state.block().growth_direction() else {
            return false;
        };
        let growth = direction.relative(pos);
        can_grow_into(state.block(), self.block(growth)) && self.is_inside_build_height(growth[1])
    }

    pub(super) fn grow_plant_head(&mut self, state: BlockState, pos: Pos) {
        let block = state.block();
        let Some(direction) = block.growth_direction() else {
            return;
        };
        let mut forward = direction.relative(pos);
        let mut age = (number(state, AGE) + 1).min(MAX_AGE);
        let count = self.blocks_to_grow(block);
        let mut grown = 0;
        while grown < count && can_grow_into(block, self.block(forward)) && self.is_inside_build_height(forward[1]) {
            self.spread_block(pos, forward, with_number(state, AGE, age), UPDATE_ALL);
            forward = direction.relative(forward);
            age = (age + 1).min(MAX_AGE);
            grown += 1;
        }
    }

    fn blocks_to_grow(&mut self, head: Block) -> i32 {
        if !head.grows_like_nether_vines() {
            return 1;
        }
        let mut probability = 1.0;
        let mut count = 0;
        while self.random.next_double() < probability {
            probability *= NETHER_VINE_DECAY;
            count += 1;
        }
        count
    }

    pub(super) fn plant_body_can_grow(&self, state: BlockState, pos: Pos) -> bool {
        let Some((head, direction)) = self.plant_head(state, pos) else {
            return false;
        };
        let growth = direction.relative(head);
        can_grow_into(state.block().plant_parts().0, self.block(growth)) && self.is_inside_build_height(growth[1])
    }

    pub(super) fn grow_plant_body(&mut self, state: BlockState, pos: Pos) {
        if let Some((head, _)) = self.plant_head(state, pos) {
            let head_state = self.block(head);
            self.grow_plant_head(head_state, head);
        }
    }

    fn plant_head(&self, state: BlockState, pos: Pos) -> Option<(Pos, Direction)> {
        let body = state.block();
        let direction = body.growth_direction()?;
        let mut forward = direction.relative(pos);
        while self.block(forward).block() == body {
            forward = direction.relative(forward);
        }
        (self.block(forward).block() == body.plant_parts().0).then_some((forward, direction))
    }
}
