mod bubbles;
mod contact;
mod buckets;
mod containers;
mod flow;
mod walls;

use std::cell::RefCell;
use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, FluidState, FluidType, registry};

use super::Level;
use super::blocks::{Pos, UPDATE_ALL, named};
use super::interaction::is_true;
use walls::Occlusion;

const FLUIDS: &str = "minecraft:fluid";
const WATERLOGGED: &str = "waterlogged";
const LAVA_FIZZ: i32 = 1501;
const BUBBLE_COLUMN_DELAY: i32 = 20;
const POSSIBLE_FLOW_DIRECTIONS: [Direction; 5] = [
    Direction::Down,
    Direction::South,
    Direction::North,
    Direction::East,
    Direction::West,
];
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

static WATER: LazyLock<FluidType> = LazyLock::new(|| fluid_named("minecraft:water"));
static LAVA: LazyLock<FluidType> = LazyLock::new(|| fluid_named("minecraft:lava"));
static SOUL_SOIL: LazyLock<Block> = LazyLock::new(|| named("minecraft:soul_soil"));
static BLUE_ICE: LazyLock<Block> = LazyLock::new(|| named("minecraft:blue_ice"));
static OBSIDIAN: LazyLock<Block> = LazyLock::new(|| named("minecraft:obsidian"));
static COBBLESTONE: LazyLock<Block> = LazyLock::new(|| named("minecraft:cobblestone"));
static BASALT: LazyLock<Block> = LazyLock::new(|| named("minecraft:basalt"));
static BRITTLE_ICE: LazyLock<Block> = LazyLock::new(|| named("minecraft:brittle_ice"));

pub use buckets::{Emptying, FLUID_PICKUP, Poured};
pub use contact::{FluidContact, FluidMemo, FluidTag};

pub fn water() -> FluidType {
    *WATER
}

pub fn lava() -> FluidType {
    *LAVA
}

fn fluid_named(name: &str) -> FluidType {
    registry(FLUIDS)
        .and_then(|fluids| fluids.id_of(name))
        .and_then(|id| FluidType::from_id(id as u32))
        .unwrap_or_else(|| panic!("{name} is a vanilla fluid"))
}

#[derive(Default)]
pub struct LevelFluids {
    occlusion: RefCell<Occlusion>,
    water_conversion: bool,
    lava_conversion: bool,
}

impl Level {
    pub fn fluid(&self, pos: Pos) -> FluidState {
        self.block(pos).fluid_state()
    }

    pub fn set_source_conversion(&mut self, water: bool, lava: bool) {
        self.fluids.water_conversion = water;
        self.fluids.lava_conversion = lava;
    }

    fn can_convert_to_source(&self, kind: FluidType) -> bool {
        if kind == *WATER { self.fluids.water_conversion } else { self.fluids.lava_conversion }
    }

    pub fn fluid_tick_delay(&self, kind: FluidType) -> i32 {
        kind.tick_delay(self.dimension_flag(calcite_data::env_ids::FAST_LAVA))
    }

    pub(in crate::world) fn tick_held_water(&mut self, state: BlockState, pos: Pos) {
        if is_true(state, WATERLOGGED) {
            let water = state.fluid_state().kind();
            let delay = self.fluid_tick_delay(water);
            self.schedule_fluid_tick(pos, water, delay);
        }
    }

    pub(in crate::world) fn can_pass_through_wall(&self, direction: Direction, pos: Pos, source: BlockState, target: BlockState) -> bool {
        let source_shape = calcite_physics::block_collision_shape(source, self, pos);
        let target_shape = calcite_physics::block_collision_shape(target, self, direction.relative(pos));
        self.fluids.occlusion.borrow_mut().can_pass_through_wall(direction, (source, source_shape), (target, target_shape))
    }

    pub(in crate::world) fn tick_fluid(&mut self, pos: Pos, kind: FluidType) {
        let state = self.block(pos);
        let fluid = state.fluid_state();
        if fluid.kind() == kind {
            self.flow_tick(pos, state, fluid);
        }
    }

    pub(in crate::world) fn liquid_placed(&mut self, state: BlockState, pos: Pos) {
        self.liquid_neighbor_changed(state, pos);
    }

    pub(in crate::world) fn liquid_neighbor_changed(&mut self, state: BlockState, pos: Pos) {
        let fluid = state.fluid_state();
        if self.should_spread_liquid(fluid.kind(), pos) {
            let delay = self.fluid_tick_delay(fluid.kind());
            self.schedule_fluid_tick(pos, fluid.kind(), delay);
        }
        if bubble_column_occupies(fluid) {
            let below = self.block(Direction::Down.relative(pos));
            self.try_schedule_bubble_column(state, pos, below);
        }
    }

    pub(in crate::world) fn liquid_tick(&mut self, state: BlockState, pos: Pos) {
        if bubble_column_occupies(state.fluid_state()) {
            let below = self.block(Direction::Down.relative(pos));
            self.update_bubble_column(pos, below);
        }
    }

    fn try_schedule_bubble_column(&mut self, state: BlockState, pos: Pos, below: BlockState) {
        let block = below.block();
        if block.enables_bubble_column_drag_down() || block.enables_bubble_column_push_up() {
            self.schedule_tick(pos, state.block(), BUBBLE_COLUMN_DELAY);
        }
    }

    fn should_spread_liquid(&mut self, kind: FluidType, pos: Pos) -> bool {
        if kind.is_water() {
            return self.water_stays_liquid(pos);
        }
        if !kind.is_lava() {
            return true;
        }
        let over_soul_soil = self.block(Direction::Down.relative(pos)).block() == *SOUL_SOIL;
        for direction in POSSIBLE_FLOW_DIRECTIONS {
            let neighbour = direction.opposite().relative(pos);
            if self.fluid(neighbour).kind().is_water() {
                let convert = if self.fluid(pos).is_source() { *OBSIDIAN } else { *COBBLESTONE };
                self.form_with(pos, convert.default_state(), move |level, next| {
                    level.set_block(pos, next, UPDATE_ALL);
                    level.fizz(pos);
                });
                return false;
            }
            if over_soul_soil && self.block(neighbour).block() == *BLUE_ICE {
                self.form_with(pos, BASALT.default_state(), move |level, next| {
                    level.set_block(pos, next, UPDATE_ALL);
                    level.fizz(pos);
                });
                return false;
            }
        }
        true
    }

    fn water_stays_liquid(&mut self, pos: Pos) -> bool {
        if HORIZONTAL.iter().any(|direction| self.block(direction.opposite().relative(pos)).block() == *BLUE_ICE) {
            self.form_block(pos, BRITTLE_ICE.default_state(), UPDATE_ALL);
            return false;
        }
        true
    }

    fn fizz(&mut self, pos: Pos) {
        self.level_event(LAVA_FIZZ, pos, 0);
    }
}

fn bubble_column_occupies(fluid: FluidState) -> bool {
    fluid.kind().bubble_column_can_occupy() && fluid.is_source() && fluid.is_full()
}
