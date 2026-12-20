use calcite_data::{BlockState, StepRule};
use calcite_random::RandomSource;

use super::Game;
use super::play::body::Footstep;
use super::sounds::sound_id;
use crate::world::blocks::{UPDATE_ALL, UPDATE_CLIENTS, UPDATE_LIMIT};
use crate::world::game_events::{BLOCK_CHANGE, BLOCK_DESTROY, Context};
use crate::world::interaction::{value, with};
use crate::world::destroy_event::DESTROY_BLOCK;

const BLOCKS: i32 = 4;
const EGGS: &str = "eggs";
const EGG_BREAK_SOUND: &str = "minecraft:entity.turtle.egg_break";
const EGG_BREAK_VOLUME: f32 = 0.7;
const EGG_BREAK_PITCH: f32 = 0.9;
const EGG_BREAK_SPREAD: f32 = 0.2;
const STAMP_CHANCE: i32 = 100;

#[derive(Clone, Copy)]
pub struct Trampled {
    pub pos: [i32; 3],
    pub trampler: u128,
    pub lifted: bool,
}

impl Game {
    pub(in crate::game) fn cancelled_physical(&mut self, uuid: u128, level: usize, pos: [i32; 3], state: BlockState) -> bool {
        if !self.shared.block_hooks.interacting || self.player_by_uuid(uuid).is_none() { return false; }
        self.with_plugins(|vm, game| vm.cancel_physical(game, uuid, level, pos))
            || self.shared.world.levels[level].block(pos) != state
    }

    pub(in crate::game) fn trample_farmland(&mut self, level: usize, trampled: Trampled) {
        let pos = trampled.pos;
        if self.cancel_entity_interact(level, trampled.trampler, pos) { return; }
        let state = self.shared.world.levels[level].block(pos);
        let Some(base) = state.block().base_block().map(|block| block.default_state()) else {
            return;
        };
        if self.cancelled_physical(trampled.trampler, level, pos, state) { return; }
        if let Some(grown) = self.shared.world.levels[level].grown_shape(state, base, pos) {
            let lifted = trampled.lifted.then(|| self.player_by_uuid(trampled.trampler)).flatten();
            self.push_entities_up_except(level, &grown, lifted);
        }
        self.shared.world.levels[level].set_block(pos, base, UPDATE_ALL);
        let source = self.source_of(level, trampled.trampler);
        let context = self.with_online_player(Context::of(source, Some(base)));
        self.shared.world.levels[level].block_game_event(BLOCK_CHANGE, pos, context);
    }

    pub(in crate::game) fn stamp_turtle_egg(&mut self, level: usize, pos: [i32; 3]) {
        let world = &mut self.shared.world.levels[level];
        let broke = world.random.next_int_bounded(STAMP_CHANCE) == 0;
        let state = world.block(pos);
        if broke && state.block().step_rule() == StepRule::TurtleEgg {
            self.crack_turtle_egg(level, pos, state);
        }
    }

    pub(in crate::game) fn crack_turtle_egg(&mut self, level: usize, pos: [i32; 3], state: BlockState) {
        let world = &mut self.shared.world.levels[level];
        let pitch = EGG_BREAK_PITCH + world.random.next_float() * EGG_BREAK_SPREAD;
        let position = pos.map(|axis| f64::from(axis) + 0.5);
        let sound = Footstep { sound: sound_id(EGG_BREAK_SOUND).into(), volume: EGG_BREAK_VOLUME, pitch, position };
        self.play_footstep(level, &sound, BLOCKS, None);
        let eggs: i32 = value(state, EGGS).and_then(|eggs| eggs.parse().ok()).unwrap_or(1);
        let world = &mut self.shared.world.levels[level];
        if eggs <= 1 {
            world.destroy_block(pos, false, UPDATE_LIMIT);
        } else {
            world.set_block(pos, with(state, EGGS, &(eggs - 1).to_string()), UPDATE_CLIENTS);
            world.block_game_event(BLOCK_DESTROY, pos, Context::of(None, Some(state)));
            world.level_event(DESTROY_BLOCK, pos, i32::from(state.id()));
        }
        self.send_level_events(level);
    }
}
