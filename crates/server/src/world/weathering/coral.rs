use calcite_data::{BlockState, ShapeRule};
use calcite_random::RandomSource;
use calcite_worldgen::feature::shape::coral_has_water;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS};
use super::super::interaction::{facing, with, with_bool};

const WATERLOGGED: &str = "waterlogged";
const FACING: &str = "facing";
const DIE_DELAY: i32 = 60;
const DIE_SPREAD: i32 = 40;

impl Level {
    pub(in crate::world) fn coral_placed(&mut self, state: BlockState, pos: Pos) {
        if matches!(state.block().shape_rule(), ShapeRule::CoralPlant | ShapeRule::CoralWallFan) {
            self.schedule_coral_death(state, pos);
        }
    }

    pub(in crate::world) fn coral_tick(&mut self, state: BlockState, pos: Pos) {
        if coral_has_water(self, state, pos) {
            return;
        }
        let Some(dead) = state.block().base_block() else {
            return;
        };
        let mut died = dead.default_state();
        if state.block().shape_rule() != ShapeRule::Coral {
            died = with_bool(died, WATERLOGGED, false);
        }
        if let Some(facing) = facing(state) {
            died = with(died, FACING, facing.name());
        }
        self.fade_block(pos, died, move |level, next| { level.set_block(pos, next, UPDATE_CLIENTS); });
    }

    fn schedule_coral_death(&mut self, state: BlockState, pos: Pos) {
        if !coral_has_water(self, state, pos) {
            let delay = DIE_DELAY + self.random.next_int_bounded(DIE_SPREAD);
            self.schedule_tick(pos, state.block(), delay);
        }
    }
}
