use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::attaches_to;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS};
use super::super::interaction::{is_true, with_bool};
use super::HORIZONTAL;

const ODDS: i32 = 4;
const UP_CHANCE: f32 = 0.05;
const SPREAD_LIMIT: usize = 4;
const UP: &str = "up";

fn face(direction: Direction) -> &'static str {
    direction.name()
}

fn has_horizontal_connection(state: BlockState) -> bool {
    HORIZONTAL.iter().any(|&direction| is_true(state, face(direction)))
}

impl Level {
    pub(in crate::world) fn vine_random_tick(&mut self, state: BlockState, pos: Pos, spreads: bool) {
        if !spreads || self.random.next_int_bounded(ODDS) != 0 {
            return;
        }
        let direction = Direction::ALL[self.random.next_int_bounded(Direction::ALL.len() as i32) as usize];
        if direction.is_horizontal() && !is_true(state, face(direction)) {
            if self.vines_can_spread(state, pos) {
                self.spread_vine_sideways(state, pos, direction);
            }
            return;
        }
        let [x, y, z] = pos;
        let above = [x, y + 1, z];
        if direction == Direction::Up && y < self.max_y() {
            if self.vine_can_attach(above, Direction::Up) {
                self.spread_block(pos, pos, with_bool(state, UP, true), UPDATE_CLIENTS);
                return;
            }
            if self.is_empty_block(above) {
                if !self.vines_can_spread(state, pos) {
                    return;
                }
                let mut grown = state;
                for side in HORIZONTAL {
                    if self.random.next_boolean() || !self.vine_can_attach(side.relative(above), side) {
                        grown = with_bool(grown, face(side), false);
                    }
                }
                if has_horizontal_connection(grown) {
                    self.spread_block(pos, above, grown, UPDATE_CLIENTS);
                }
                return;
            }
        }
        if y > self.min_y() {
            let below = [x, y - 1, z];
            let below_state = self.block(below);
            if below_state.is_air() || below_state.block() == state.block() {
                let before = if below_state.is_air() { state.block().default_state() } else { below_state };
                let mut after = before;
                for side in HORIZONTAL {
                    if self.random.next_boolean() && is_true(state, face(side)) {
                        after = with_bool(after, face(side), true);
                    }
                }
                if before != after && has_horizontal_connection(after) {
                    self.spread_block(pos, below, after, UPDATE_CLIENTS);
                }
            }
        }
    }

    fn spread_vine_sideways(&mut self, state: BlockState, pos: Pos, direction: Direction) {
        let target = direction.relative(pos);
        if !self.block(target).is_air() {
            if self.vine_can_attach(target, direction) {
                self.spread_block(pos, pos, with_bool(state, face(direction), true), UPDATE_CLIENTS);
            }
            return;
        }
        let default = state.block().default_state();
        let (clockwise, counter) = (direction.clockwise(), direction.counter_clockwise());
        let clockwise_faces = is_true(state, face(clockwise));
        let counter_faces = is_true(state, face(counter));
        let (clockwise_target, counter_target) = (clockwise.relative(target), counter.relative(target));
        let opposite = direction.opposite();
        if clockwise_faces && self.vine_can_attach(clockwise_target, clockwise) {
            self.spread_block(pos, target, with_bool(default, face(clockwise), true), UPDATE_CLIENTS);
        } else if counter_faces && self.vine_can_attach(counter_target, counter) {
            self.spread_block(pos, target, with_bool(default, face(counter), true), UPDATE_CLIENTS);
        } else if clockwise_faces && self.is_empty_block(clockwise_target) && self.vine_can_attach(clockwise.relative(pos), opposite) {
            self.spread_block(pos, clockwise_target, with_bool(default, face(opposite), true), UPDATE_CLIENTS);
        } else if counter_faces && self.is_empty_block(counter_target) && self.vine_can_attach(counter.relative(pos), opposite) {
            self.spread_block(pos, counter_target, with_bool(default, face(opposite), true), UPDATE_CLIENTS);
        } else if self.random.next_float() < UP_CHANCE && self.vine_can_attach(Direction::Up.relative(target), Direction::Up) {
            self.spread_block(pos, target, with_bool(default, UP, true), UPDATE_CLIENTS);
        }
    }

    fn vine_can_attach(&self, neighbor: Pos, direction: Direction) -> bool {
        attaches_to(self, direction, neighbor, self.block(neighbor))
    }

    fn vines_can_spread(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        let mut count = 0;
        for dy in -1..=1 {
            for dz in -4..=4 {
                for dx in -4..=4 {
                    if self.block([x + dx, y + dy, z + dz]).block() == state.block() {
                        count += 1;
                        if count > SPREAD_LIMIT {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
}
