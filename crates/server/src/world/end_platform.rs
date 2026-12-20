use std::sync::LazyLock;

use calcite_data::Block;

use super::World;
use super::blocks::{Pos, UPDATE_ALL, UPDATE_LIMIT, named};

pub const END_SPAWN_POINT: Pos = [100, 50, 0];
const REACH: i32 = 2;
const FLOOR: i32 = -1;
const HEADROOM: i32 = 3;

static OBSIDIAN: LazyLock<Block> = LazyLock::new(|| named("minecraft:obsidian"));
static AIR: LazyLock<Block> = LazyLock::new(|| named("minecraft:air"));

impl World {
    pub fn create_end_platform(&mut self, level: usize, origin: Pos) {
        self.end_platform_blocks(level, origin, |level, pos, state| {
            level.destroy_block(pos, true, UPDATE_LIMIT);
            level.set_block(pos, state, UPDATE_ALL);
        });
    }

    pub(crate) fn end_platform_blocks(&mut self, level: usize, origin: Pos, mut write: impl FnMut(&mut super::Level, Pos, calcite_data::BlockState)) {
        let low = [(origin[0] - REACH) >> 4, (origin[2] - REACH) >> 4];
        let high = [(origin[0] + REACH) >> 4, (origin[2] + REACH) >> 4];
        let chunks: Vec<(i32, i32)> = (low[0]..=high[0]).flat_map(|x| (low[1]..=high[1]).map(move |z| (x, z))).collect();
        self.load_full_now(level, &chunks);
        let level = &mut self.levels[level];
        for dz in -REACH..=REACH {
            for dx in -REACH..=REACH {
                for dy in FLOOR..HEADROOM {
                    let pos = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    let block = if dy == FLOOR { *OBSIDIAN } else { *AIR };
                    if level.block(pos).block() != block {
                        write(level, pos, block.default_state());
                    }
                }
            }
        }
    }
}
