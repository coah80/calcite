use std::collections::HashMap;
use std::sync::LazyLock;

use calcite_data::{Block, BlockState, RedstoneRule, waxed_block};
use calcite_random::RandomSource;

use super::Level;
use super::blocks::{Pos, UPDATE_ALL};

const SPARK_EVENT: i32 = 3002;
const NO_AXIS: i32 = -1;
const MIN_STRIKES: i32 = 3;
const EXTRA_STRIKES: i32 = 3;
const MAX_STEPS: i32 = 8;
const CUBE_TRIES: usize = 10;
const CUBE_WIDTH: i32 = 3;

struct Copper {
    previous: HashMap<Block, Block>,
    waxed: Vec<Block>,
}

fn copper() -> &'static Copper {
    static COPPER: LazyLock<Copper> = LazyLock::new(|| {
        let blocks = (0..=u16::MAX).map_while(Block::from_id);
        let mut copper = Copper { previous: HashMap::new(), waxed: Vec::new() };
        for block in blocks {
            if let Some(next) = block.weathers_into() {
                copper.previous.insert(next, block);
            }
            if let Some(waxed) = waxed_block(block) {
                copper.waxed.push(waxed);
            }
        }
        copper
    });
    &COPPER
}

fn is_weathering(block: Block) -> bool {
    block.weathering_age().is_some()
}

fn previous(state: BlockState) -> Option<BlockState> {
    copper().previous.get(&state.block()).map(|block| block.default_state().with_properties_of(state))
}

fn first(state: BlockState) -> BlockState {
    let mut block = state.block();
    while let Some(&earlier) = copper().previous.get(&block) {
        block = earlier;
    }
    block.default_state().with_properties_of(state)
}

impl Level {
    pub fn place_lightning_fire(&mut self, pos: Pos, bolt: u128) -> bool {
        let fire = self.fire_state(pos);
        if !self.block(pos).is_air() || !self.fire_can_survive(fire, pos) {
            return false;
        }
        self.ignite_block_from(pos, fire, "LIGHTNING", None, Some(bolt));
        true
    }

    pub fn lightning_struck(&mut self, pos: Pos) {
        let state = self.block(pos);
        if state.block().redstone_rule() == RedstoneRule::LightningRod {
            self.strike_lightning_rod(state, pos);
        }
        self.clear_copper_on_strike(pos);
    }

    fn clear_copper_on_strike(&mut self, pos: Pos) {
        let state = self.block(pos);
        let weathering = is_weathering(state.block());
        if !weathering && !copper().waxed.contains(&state.block()) {
            return;
        }
        if weathering {
            self.set_block(pos, first(self.block(pos)), UPDATE_ALL);
        }
        let strikes = self.random.next_int_bounded(EXTRA_STRIKES) + MIN_STRIKES;
        for _ in 0..strikes {
            let steps = self.random.next_int_bounded(MAX_STEPS) + 1;
            self.walk_cleaning_copper(pos, steps);
        }
    }

    fn walk_cleaning_copper(&mut self, origin: Pos, steps: i32) {
        let mut at = origin;
        for _ in 0..steps {
            let Some(next) = self.step_cleaning_copper(at) else {
                break;
            };
            at = next;
        }
    }

    fn step_cleaning_copper(&mut self, [x, y, z]: Pos) -> Option<Pos> {
        for _ in 0..CUBE_TRIES {
            let candidate = [
                x - 1 + self.random.next_int_bounded(CUBE_WIDTH),
                y - 1 + self.random.next_int_bounded(CUBE_WIDTH),
                z - 1 + self.random.next_int_bounded(CUBE_WIDTH),
            ];
            let state = self.block(candidate);
            if is_weathering(state.block()) {
                if let Some(earlier) = previous(state) {
                    self.set_block(candidate, earlier, UPDATE_ALL);
                }
                self.level_event(SPARK_EVENT, candidate, NO_AXIS);
                return Some(candidate);
            }
        }
        None
    }
}
