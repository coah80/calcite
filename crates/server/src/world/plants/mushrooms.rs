use calcite_data::BlockState;
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::mushroom_can_spread_to;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS};

const SPREAD_ODDS: i32 = 25;
const CROWD_REACH: i32 = 4;
const CROWD_LIMIT: usize = 4;
const HOPS: usize = 4;

impl Level {
    pub(in crate::world) fn mushroom_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.random.next_int_bounded(SPREAD_ODDS) != 0 || self.mushrooms_around(state, pos) > CROWD_LIMIT {
            return;
        }
        let mut origin = pos;
        let mut target = self.mushroom_hop(origin);
        for _ in 0..HOPS {
            if mushroom_can_spread_to(&*self, target) {
                origin = target;
            }
            target = self.mushroom_hop(origin);
        }
        if mushroom_can_spread_to(&*self, target) {
            self.spread_block(pos, target, state, UPDATE_CLIENTS);
        }
    }

    fn mushroom_hop(&mut self, [x, y, z]: Pos) -> Pos {
        let dx = self.random.next_int_bounded(3) - 1;
        let dy = self.random.next_int_bounded(2) - self.random.next_int_bounded(2);
        let dz = self.random.next_int_bounded(3) - 1;
        [x + dx, y + dy, z + dz]
    }

    fn mushrooms_around(&self, state: BlockState, [x, y, z]: Pos) -> usize {
        let mut count = 0;
        for dx in -CROWD_REACH..=CROWD_REACH {
            for dy in -1..=1 {
                for dz in -CROWD_REACH..=CROWD_REACH {
                    let at = [x + dx, y + dy, z + dz];
                    if self.is_inside_build_height(at[1]) && self.block(at).block() == state.block() {
                        count += 1;
                    }
                }
            }
        }
        count
    }
}
