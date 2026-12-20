mod moving;
mod pushing;
mod resolver;

pub use pushing::{PistonStep, Stuck};

use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, PushReaction};
use calcite_java::{BlockPosKey, JavaHashMap};
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::can_survive;

use super::Level;
use super::game_events::{BLOCK_DESTROY, Context};
use super::block_entities::{BlockEntity, Data, MovingPiston};
use super::blocks::{Pos, UPDATE_CLIENTS, named, sound_event};
use super::interaction::{facing, is_true, with, with_bool};
use super::redstone::{Orientation, with_front};
use resolver::{Resolver, is_piston, is_pushable};


const EXTENDED: &str = "extended";
const FACING: &str = "facing";
const TYPE: &str = "type";
const STICKY: &str = "sticky";
const EXTEND: u8 = 0;
const CONTRACT: u8 = 1;
const DROP: u8 = 2;
const HALF_DONE: f32 = 0.5;
const EXTENDED_FLAGS: u32 = 67;
const SET_MOVING_FLAGS: u32 = 324;
const RETRACT_FLAGS: u32 = 276;
const CLEAR_FLAGS: u32 = 82;
const DESTROY_FLAGS: u32 = 18;
const SHAPE_LIMIT: i32 = 512;
const SOUND_VOLUME: f32 = 0.5;
const SOUND_PITCH: f32 = 0.6;
const EXTEND_PITCH_SPREAD: f32 = 0.25;
const CONTRACT_PITCH_SPREAD: f32 = 0.15;

static STICKY_PISTON: LazyLock<Block> = LazyLock::new(|| named("minecraft:sticky_piston"));
static PISTON_HEAD: LazyLock<Block> = LazyLock::new(|| named("minecraft:piston_head"));
static MOVING_PISTON: LazyLock<Block> = LazyLock::new(|| named("minecraft:moving_piston"));
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const BLOCK_DEACTIVATE: &str = "minecraft:block_deactivate";
static EXTEND_SOUND: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.piston.extend"));
static CONTRACT_SOUND: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.piston.contract"));


impl Level {
    pub(crate) fn piston_move(&self, state: BlockState, event: super::block_events::BlockEvent) -> Option<(bool, bool, Direction, Vec<Pos>)> {
        let extending = event.b0 == EXTEND;
        let direction = facing(state)?;
        let pos = event.pos;
        if self.piston_signal(pos, direction) != extending { return None; }
        let sticky = is_sticky_piston(state);
        let mut resolver = Resolver::new(self, pos, direction, extending);
        let blocks = if (extending || sticky && self.can_pull(pos, direction, event.b0)) && resolver.resolve() {
            resolver.to_push.extend(resolver.to_destroy);
            resolver.to_push
        } else if extending { return None } else { Vec::new() };
        Some((extending, sticky, direction, blocks))
    }

    fn can_pull(&self, pos: Pos, direction: Direction, b0: u8) -> bool {
        let two = step(pos, direction, 2);
        let state = self.block(two);
        b0 == CONTRACT && !state.is_air() && is_pushable(self, state, two, direction.opposite(), false, direction)
            && (state.block().push_reaction() == PushReaction::PushPull || is_piston(state))
    }
}

fn is_sticky_piston(state: BlockState) -> bool {
    state.block() == *STICKY_PISTON
}

fn kind_of(sticky: bool) -> &'static str {
    if sticky { STICKY } else { "normal" }
}

fn moving_state(direction: Direction, sticky: bool) -> BlockState {
    with(with(MOVING_PISTON.default_state(), FACING, direction.name()), TYPE, kind_of(sticky))
}

fn step(pos: Pos, direction: Direction, distance: i32) -> Pos {
    let [x, y, z] = pos;
    let [dx, dy, dz] = direction.offset();
    [x + dx * distance, y + dy * distance, z + dz * distance]
}

impl Level {
    pub(in crate::world) fn piston_neighbor_changed(&mut self, state: BlockState, pos: Pos) {
        self.check_if_extend(state, pos);
    }

    pub(in crate::world) fn piston_placed(&mut self, state: BlockState, pos: Pos) {
        if self.block_entity(pos).is_none() {
            self.check_if_extend(state, pos);
        }
    }

    pub(in crate::world) fn head_neighbor_changed(&mut self, state: BlockState, pos: Pos, source: Block, orientation: Option<Orientation>) {
        if can_survive(state, self, pos)
            && let Some(facing) = facing(state)
        {
            let base = facing.opposite();
            self.neighbor_changed_at(base.relative(pos), source, with_front(orientation, base));
        }
    }

    pub(in crate::world) fn head_removed(&mut self, state: BlockState, pos: Pos) {
        self.destroy_fitting_base(state, pos, true);
    }

    pub(in crate::world) fn destroy_fitting_base(&mut self, state: BlockState, pos: Pos, drop: bool) {
        let Some(facing) = facing(state) else {
            return;
        };
        let base = facing.opposite().relative(pos);
        let base_state = self.block(base);
        if is_piston(base_state)
            && is_sticky_piston(base_state) == (super::interaction::value(state, TYPE) == Some(STICKY))
            && is_true(base_state, EXTENDED)
            && super::interaction::facing(base_state) == Some(facing)
        {
            self.destroy_block(base, drop, SHAPE_LIMIT);
        }
    }

    pub fn remove_extended_base(&mut self, state: BlockState, pos: Pos) {
        let Some(facing) = facing(state) else {
            return;
        };
        let base = facing.opposite().relative(pos);
        let base_state = self.block(base);
        if is_piston(base_state) && is_true(base_state, EXTENDED) {
            self.remove_block(base);
        }
    }

    pub(in crate::world) fn moved_state(&self, pos: Pos) -> Option<BlockState> {
        match self.block_entity(pos).map(|entity| &entity.data) {
            Some(Data::MovingPiston(piston)) => Some(piston.moved),
            _ => None,
        }
    }

    pub(in crate::world) fn check_if_extend(&mut self, state: BlockState, pos: Pos) {
        let Some(direction) = facing(state) else {
            return;
        };
        let extend = self.piston_signal(pos, direction);
        let extended = is_true(state, EXTENDED);
        if extend && !extended {
            if Resolver::new(self, pos, direction, true).resolve() {
                self.block_event(pos, state.block(), EXTEND, direction as u8);
            }
        } else if !extend && extended {
            let pushed = step(pos, direction, 2);
            let pushed_state = self.block(pushed);
            let racing = pushed_state.block() == *MOVING_PISTON
                && facing(pushed_state) == Some(direction)
                && self.moving_piston(pushed).is_some_and(|moving| {
                    moving.extending
                        && (moving.progress_o < HALF_DONE || self.game_time() == moving.last_ticked || self.handling_tick)
                });
            self.block_event(pos, state.block(), if racing { DROP } else { CONTRACT }, direction as u8);
        }
    }

    fn piston_signal(&self, pos: Pos, push: Direction) -> bool {
        if Direction::ALL
            .into_iter()
            .any(|direction| direction != push && self.has_signal(direction.relative(pos), direction))
        {
            return true;
        }
        if self.has_signal(pos, Direction::Down) {
            return true;
        }
        let above = Direction::Up.relative(pos);
        Direction::ALL
            .into_iter()
            .any(|direction| direction != Direction::Down && self.has_signal(direction.relative(above), direction))
    }

    pub(in crate::world) fn piston_triggered(&mut self, state: BlockState, pos: Pos, b0: u8, b1: u8) -> bool {
        let Some(direction) = facing(state) else {
            return false;
        };
        let extended_state = with_bool(state, EXTENDED, true);
        let extend = self.piston_signal(pos, direction);
        if extend && (b0 == CONTRACT || b0 == DROP) {
            self.set_block(pos, extended_state, UPDATE_CLIENTS);
            return false;
        }
        if !extend && b0 == EXTEND {
            return false;
        }
        let sticky = is_sticky_piston(state);
        if b0 == EXTEND {
            if !self.move_blocks(pos, direction, true, sticky) {
                return false;
            }
            self.set_block(pos, extended_state, EXTENDED_FLAGS);
            let pitch = self.random.next_float() * EXTEND_PITCH_SPREAD + SOUND_PITCH;
            self.play_sound(*EXTEND_SOUND, pos, SOUND_VOLUME, pitch);
            self.block_game_event(BLOCK_ACTIVATE, pos, Context::of(None, Some(extended_state)));
            return true;
        }
        let arm = direction.relative(pos);
        if self.moving_piston(arm).is_some() {
            self.finish_moving_piston(arm);
        }
        let moving = moving_state(direction, sticky);
        self.set_block(pos, moving, RETRACT_FLAGS);
        let base_facing = Direction::ALL[usize::from(b1 & 7) % Direction::ALL.len()];
        let base = with(state.block().default_state(), FACING, base_facing.name());
        self.place_moving(pos, base, direction, false, true);
        self.update_neighbors_at(pos, *MOVING_PISTON);
        self.update_neighbour_shapes(moving, pos, UPDATE_CLIENTS, SHAPE_LIMIT);
        if sticky {
            self.pull_sticky(pos, direction, b0);
        } else {
            self.remove_block(arm);
        }
        let pitch = self.random.next_float() * CONTRACT_PITCH_SPREAD + SOUND_PITCH;
        self.play_sound(*CONTRACT_SOUND, pos, SOUND_VOLUME, pitch);
        self.block_game_event(BLOCK_DEACTIVATE, pos, Context::of(None, Some(moving)));
        true
    }

    fn pull_sticky(&mut self, pos: Pos, direction: Direction, b0: u8) {
        let two = step(pos, direction, 2);
        let state = self.block(two);
        if state.block() == *MOVING_PISTON
            && let Some(moving) = self.moving_piston(two)
            && moving.direction == direction
            && moving.extending
        {
            self.finish_moving_piston(two);
            return;
        }
        if !self.can_pull(pos, direction, b0) {
            self.remove_block(direction.relative(pos));
        } else {
            self.move_blocks(pos, direction, false, true);
        }
    }

    fn place_moving(&mut self, pos: Pos, moved: BlockState, direction: Direction, extending: bool, source: bool) {
        let Some(kind) = self.block(pos).block_entity_type() else {
            return;
        };
        let mut entity = BlockEntity::new(kind, pos, self.block(pos));
        entity.data = Data::MovingPiston(MovingPiston {
            moved,
            direction,
            extending,
            source,
            ..MovingPiston::default()
        });
        self.set_block_entity(entity);
    }

    fn move_blocks(&mut self, pos: Pos, direction: Direction, extending: bool, sticky: bool) -> bool {
        let arm = direction.relative(pos);
        if !extending && self.block(arm).block() == *PISTON_HEAD {
            self.set_block(arm, BlockState::AIR, RETRACT_FLAGS);
        }
        let mut resolver = Resolver::new(self, pos, direction, extending);
        if !resolver.resolve() {
            return false;
        }
        let (to_push, to_destroy, push_direction) = (resolver.to_push, resolver.to_destroy, resolver.push_direction);
        let shapes: Vec<BlockState> = to_push.iter().map(|&pushed| self.block(pushed)).collect();
        let mut delete: JavaHashMap<BlockPosKey, BlockState> = JavaHashMap::default();
        for (&pushed, &shape) in to_push.iter().zip(&shapes) {
            delete.insert(BlockPosKey(pushed), shape);
        }
        let mut updated = Vec::with_capacity(to_push.len() + to_destroy.len());
        for &destroyed in to_destroy.iter().rev() {
            let state = self.block(destroyed);
            self.drop_resources(state, destroyed);
            self.set_block(destroyed, BlockState::AIR, DESTROY_FLAGS);
            self.block_game_event(BLOCK_DESTROY, destroyed, Context::of(None, Some(state)));
            updated.push(state);
        }
        for (index, &pushed) in to_push.iter().enumerate().rev() {
            let state = self.block(pushed);
            let target = push_direction.relative(pushed);
            delete.remove(&BlockPosKey(target));
            self.set_block(target, moving_state(direction, false), SET_MOVING_FLAGS);
            self.place_moving(target, shapes[index], direction, extending, false);
            updated.push(state);
        }
        if extending {
            let head = with(with(PISTON_HEAD.default_state(), FACING, direction.name()), TYPE, kind_of(sticky));
            delete.remove(&BlockPosKey(arm));
            self.set_block(arm, moving_state(direction, sticky), SET_MOVING_FLAGS);
            self.place_moving(arm, head, direction, true, true);
        }
        let delete: Vec<(Pos, BlockState)> = delete.iter().map(|(key, &old)| (key.0, old)).collect();
        for &(cleared, _) in &delete {
            self.set_block(cleared, BlockState::AIR, CLEAR_FLAGS);
        }
        for &(cleared, old) in &delete {
            self.update_indirect_neighbour_shapes(old, cleared, UPDATE_CLIENTS, SHAPE_LIMIT);
            self.update_neighbour_shapes(BlockState::AIR, cleared, UPDATE_CLIENTS, SHAPE_LIMIT);
        }
        let orientation = self.initial_orientation(Some(push_direction), None);
        let mut updated = updated.into_iter();
        for &destroyed in to_destroy.iter().rev() {
            let state = updated.next().expect("one state per destroyed block");
            self.affect_neighbors_after_removal(state, destroyed, false);
            self.update_indirect_neighbour_shapes(state, destroyed, UPDATE_CLIENTS, SHAPE_LIMIT);
            self.update_neighbors_oriented(destroyed, state.block(), orientation);
        }
        for &pushed in to_push.iter().rev() {
            let state = updated.next().expect("one state per pushed block");
            self.update_neighbors_oriented(pushed, state.block(), orientation);
        }
        if extending {
            self.update_neighbors_oriented(arm, *PISTON_HEAD, orientation);
        }
        true
    }
}
