use std::sync::LazyLock;

use calcite_data::{Block, BlockState, CauldronKind, Direction, FluidType};
use calcite_physics::{BooleanOp, block_collision_shape, join_is_not_empty, shape_fields::DRIP_SPACE};
use calcite_random::RandomSource;

use super::Level;
use super::blocks::{Pos, UPDATE_ALL, named};
use super::fluids::water;
use super::game_events::{BLOCK_CHANGE, Context};
use super::interaction::value;
use super::speleothem::{find_root, find_tip, find_vertical, is_free_hanging_stalactite, is_stalactite, is_stalactite_start};

const MINIMUM_TRANSFER: f32 = 0.175_781_25;
const MAX_DRIP_SEARCH: i32 = 11;
const DRIP_EVENT: i32 = 1504;
const WATER_INTO_CAULDRON: i32 = 1047;
const LAVA_INTO_CAULDRON: i32 = 1046;
const CAULDRON_DELAY: i32 = 50;
const LEVEL: &str = "level";
const FULL_CAULDRON: i32 = 3;

static MUD: LazyLock<Block> = LazyLock::new(|| named("minecraft:mud"));
static CLAY: LazyLock<Block> = LazyLock::new(|| named("minecraft:clay"));
static WATER_CAULDRON: LazyLock<Block> = LazyLock::new(|| named("minecraft:water_cauldron"));
static LAVA_CAULDRON: LazyLock<Block> = LazyLock::new(|| named("minecraft:lava_cauldron"));

struct FluidAbove {
    pos: Pos,
    fluid: FluidType,
    source: bool,
    state: BlockState,
}


fn receives_drip(state: BlockState, fluid: FluidType) -> bool {
    match state.block().cauldron() {
        CauldronKind::Empty => true,
        CauldronKind::Water => fluid == water(),
        _ => false,
    }
}

impl Level {
    pub(in crate::world) fn pointed_dripstone_random_tick(&mut self, state: BlockState, pos: Pos) {
        let roll = self.random.next_float();
        self.transfer_fluid(state, pos, roll);
        self.speleothem_random_tick(state, pos);
    }

    fn transfer_fluid(&mut self, state: BlockState, pos: Pos, roll: f32) {
        if roll > MINIMUM_TRANSFER || !is_stalactite_start(self, state, pos) {
            return;
        }
        let Some(above) = self.fluid_above_stalactite(state, pos).filter(|above| above.source) else {
            return;
        };
        let Some(chance) = above.fluid.dripstone_transfer_probability() else {
            return;
        };
        if f64::from(roll) >= chance {
            return;
        }
        let Some(tip) = find_tip(self, state, pos, MAX_DRIP_SEARCH, false) else {
            return;
        };
        if above.state.block() == *MUD && above.fluid == water() {
            self.dry_mud(above.state, above.pos, tip);
        } else if let Some(cauldron) = self.fillable_cauldron_below(tip, above.fluid) {
            self.level_event(DRIP_EVENT, tip, 0);
            let block = self.block(cauldron).block();
            self.schedule_tick(cauldron, block, CAULDRON_DELAY + tip[1] - cauldron[1]);
        }
    }

    fn dry_mud(&mut self, mud: BlockState, pos: Pos, tip: Pos) {
        let clay = CLAY.default_state();
        self.set_block(pos, clay, UPDATE_ALL);
        self.push_entities_up(mud, clay, pos);
        self.block_game_event(BLOCK_CHANGE, pos, Context::of(None, Some(clay)));
        self.level_event(DRIP_EVENT, tip, 0);
    }

    fn fluid_above_stalactite(&self, state: BlockState, pos: Pos) -> Option<FluidAbove> {
        if !is_stalactite(state) {
            return None;
        }
        let root = find_root(self, state, pos, MAX_DRIP_SEARCH)?;
        let above = Direction::Up.relative(root);
        let above_state = self.block(above);
        let (fluid, source) = if above_state.block() == *MUD && !self.block_flag(calcite_data::env_ids::WATER_EVAPORATES, above) {
            (water(), true)
        } else {
            let fluid = self.fluid(above);
            (fluid.kind(), fluid.is_source())
        };
        Some(FluidAbove { pos: above, fluid, source, state: above_state })
    }

    fn fillable_cauldron_below(&self, tip: Pos, fluid: FluidType) -> Option<Pos> {
        let path = |at: Pos, state: BlockState| self.can_drip_through(at, state);
        find_vertical(self, tip, Direction::Down, path, |state| receives_drip(state, fluid), MAX_DRIP_SEARCH)
    }

    pub(in crate::world) fn can_drip_through(&self, pos: Pos, state: BlockState) -> bool {
        if state.is_air() {
            return true;
        }
        if state.is_solid_render() || !state.fluid_state().is_empty() {
            return false;
        }
        !join_is_not_empty(&DRIP_SPACE.get(), &block_collision_shape(state, self, pos), BooleanOp::AND)
    }

    pub(in crate::world) fn cauldron_drip_tick(&mut self, state: BlockState, pos: Pos) {
        let path = |at: Pos, candidate: BlockState| self.can_drip_through(at, candidate);
        let Some(stalactite) = find_vertical(self, pos, Direction::Up, path, is_free_hanging_stalactite, MAX_DRIP_SEARCH) else {
            return;
        };
        let Some(fluid) = self
            .fluid_above_stalactite(self.block(stalactite), stalactite)
            .filter(|above| above.source)
            .map(|above| above.fluid)
        else {
            return;
        };
        if receives_drip(state, fluid) {
            self.receive_drip(state, pos, fluid);
        }
    }

    fn receive_drip(&mut self, state: BlockState, pos: Pos, fluid: FluidType) {
        let (filled, event) = match state.block().cauldron() {
            CauldronKind::Empty if fluid == water() => (WATER_CAULDRON.default_state(), WATER_INTO_CAULDRON),
            CauldronKind::Empty => (LAVA_CAULDRON.default_state(), LAVA_INTO_CAULDRON),
            _ => {
                let level: i32 = value(state, LEVEL).and_then(|level| level.parse().ok()).unwrap_or(FULL_CAULDRON);
                if level >= FULL_CAULDRON {
                    return;
                }
                (state.with_named(LEVEL, &(level + 1).to_string()).unwrap_or(state), WATER_INTO_CAULDRON)
            }
        };
        self.set_block(pos, filled, UPDATE_ALL);
        self.block_game_event(BLOCK_CHANGE, pos, Context::of(None, Some(filled)));
        self.level_event(event, pos, 0);
    }
}
