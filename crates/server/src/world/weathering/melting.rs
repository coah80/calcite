use calcite_data::{BlockState, Direction};
use calcite_lighting::LightLayer;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::game_events::{BLOCK_DESTROY, Context};

const SNOW_MELT_LIGHT: i32 = 11;
const ICE_MELT_LIGHT: i32 = 11;
const MELTS_WHEN_DESTROYED_ABOVE: &str = "minecraft:ice_melts_when_destroyed_above";

impl Level {
    pub(in crate::world) fn snow_layer_random_tick(&mut self, pos: Pos) {
        if self.brightness(LightLayer::Block, pos) > SNOW_MELT_LIGHT {
            let state = self.block(pos);
            self.fade_block(pos, BlockState::AIR, move |level, next| {
                level.drop_resources(state, pos);
                if next.is_air() { level.remove_block(pos); } else { level.set_block(pos, next, UPDATE_ALL); }
                level.block_game_event(BLOCK_DESTROY, pos, Context::of(None, Some(state)));
            });
        }
    }

    pub(in crate::world) fn ice_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.brightness(LightLayer::Block, pos) > ICE_MELT_LIGHT - i32::from(state.light().dampening()) {
            self.melt_ice(state, pos);
        }
    }

    pub(super) fn melt_ice(&mut self, state: BlockState, pos: Pos) {
        let melted = if self.block_flag(calcite_data::env_ids::WATER_EVAPORATES, pos) {
            BlockState::AIR
        } else { state.block().melts_into().expect("an ice block melts into a state") };
        self.fade_block(pos, melted, move |level, next| {
            level.block_game_event(BLOCK_DESTROY, pos, Context::of(None, Some(state)));
            if next.is_air() { level.remove_block(pos); } else {
                level.set_block(pos, next, UPDATE_ALL);
                level.neighbor_changed_at(pos, next.block(), None);
            }
        });
    }

    pub fn melt_broken_ice(&mut self, pos: Pos, melted: BlockState) {
        if self.block_flag(calcite_data::env_ids::WATER_EVAPORATES, pos) {
            self.remove_block(pos);
            return;
        }
        let below = self.block(Direction::Down.relative(pos));
        if below.is_in_tag(MELTS_WHEN_DESTROYED_ABOVE) || below.is_liquid_block() {
            self.set_block(pos, melted, UPDATE_ALL);
        }
    }
}
