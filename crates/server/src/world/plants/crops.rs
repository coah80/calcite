use calcite_data::{Block, BlockState};
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS};
use super::super::game_events::{BLOCK_CHANGE, Context};
use super::{AGE, known, number, with_number};

const MOISTURE: &str = "moisture";
const GROWTH_LIGHT: i32 = 9;
const GATE: i32 = 3;
const GROWTH_ODDS: f32 = 25.0;
const DRY_SPEED: f32 = 1.0;
const MOIST_SPEED: f32 = 3.0;
const NEIGHBOR_SHARE: f32 = 4.0;
const CROWDED: f32 = 2.0;
const WART_MAX_AGE: usize = 3;
const WART_ODDS: i32 = 10;
const BERRY_MAX_AGE: usize = 3;
const BERRY_ODDS: i32 = 5;
const COCOA_MAX_AGE: usize = 2;
const COCOA_ODDS: i32 = 5;

impl Level {
    pub(in crate::world) fn crop_random_tick(&mut self, state: BlockState, pos: Pos, gated: bool) {
        if gated && self.random.next_int_bounded(GATE) == 0 {
            return;
        }
        if self.raw_brightness(pos, 0) < GROWTH_LIGHT {
            return;
        }
        let block = state.block();
        let age = number(state, AGE);
        if age >= block.crop_max_age() {
            return;
        }
        if self.grows_now(block, pos)
            && let Some(grown) = block.crop_age_state(age + 1)
        {
            self.grow_block(pos, grown, UPDATE_CLIENTS);
        }
    }

    pub(in crate::world) fn grows_now(&mut self, block: Block, pos: Pos) -> bool {
        let speed = self.growth_speed(block, pos);
        self.random.next_int_bounded((GROWTH_ODDS / speed) as i32 + 1) == 0
    }

    fn growth_speed(&self, kind: Block, [x, y, z]: Pos) -> f32 {
        let mut speed = 1.0f32;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let soil = self.block([x + dx, y - 1, z + dz]);
                let mut soil_speed = 0.0f32;
                if known().grows_crops.contains(soil) {
                    soil_speed = if number(soil, MOISTURE) > 0 { MOIST_SPEED } else { DRY_SPEED };
                }
                if dx != 0 || dz != 0 {
                    soil_speed /= NEIGHBOR_SHARE;
                }
                speed += soil_speed;
            }
        }
        let same = |pos: Pos| self.block(pos).block() == kind;
        let horizontal = same([x - 1, y, z]) || same([x + 1, y, z]);
        let vertical = same([x, y, z - 1]) || same([x, y, z + 1]);
        let diagonal = || same([x - 1, y, z - 1]) || same([x + 1, y, z - 1]) || same([x + 1, y, z + 1]) || same([x - 1, y, z + 1]);
        if horizontal && vertical || diagonal() {
            speed /= CROWDED;
        }
        speed
    }

    pub(in crate::world) fn nether_wart_random_tick(&mut self, state: BlockState, pos: Pos) {
        let age = number(state, AGE);
        if age < WART_MAX_AGE && self.random.next_int_bounded(WART_ODDS) == 0 {
            self.grow_block(pos, with_number(state, AGE, age + 1), UPDATE_CLIENTS);
        }
    }

    pub(in crate::world) fn sweet_berry_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        let age = number(state, AGE);
        if age < BERRY_MAX_AGE
            && self.random.next_int_bounded(BERRY_ODDS) == 0
            && self.raw_brightness([x, y + 1, z], 0) >= GROWTH_LIGHT
        {
            let grown = with_number(state, AGE, age + 1);
            self.grow_with([x, y, z], grown, move |level, next| {
                level.set_block([x, y, z], next, UPDATE_CLIENTS);
                level.block_game_event(BLOCK_CHANGE, [x, y, z], Context::of(None, Some(next)));
            });
        }
    }

    pub(in crate::world) fn cocoa_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.random.next_int_bounded(COCOA_ODDS) == 0 {
            let age = number(state, AGE);
            if age < COCOA_MAX_AGE {
                self.grow_block(pos, with_number(state, AGE, age + 1), UPDATE_CLIENTS);
            }
        }
    }
}
