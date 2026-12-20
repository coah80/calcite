mod blocks;
mod positions;
mod loot;
mod triggers;
#[cfg(test)]
mod parity;

use std::sync::LazyLock;

use calcite_data::{Block, BlockState, HolderSet};
use calcite_java::GrowingHashSet;
use calcite_java::mth::floor;
use calcite_physics::CollisionContext;
use calcite_random::RandomSource;

use super::rails::in_rails_tag;
use super::Level;
use super::block_entities::BlockPosKey;
use super::blocks::{Pos, named};
use super::fluids::water;
use super::tags::{BLOCK_REGISTRY, Tag};
use crate::physics::Aabb;

pub use blocks::{BlastDrops, BlastRules, BlastSpawns};
pub use positions::BlastPositions;

const GRID: i32 = 16;
const GRID_EDGE: i32 = GRID - 1;
const GRID_STEPS: f32 = 15.0;
const MIN_POWER: f32 = 0.7;
const POWER_SPREAD: f32 = 0.6;
const STEP: f32 = 0.3;
const RESISTANCE_OFFSET: f32 = 0.3;
const STEP_DECAY: f32 = 0.225_000_01;
const LARGE_RADIUS: f32 = 2.0;
const IMMUNE_RESISTANCE: f32 = 3_600_000.0;
const WIND_IMMUNE: &str = "minecraft:blocks_wind_charge_explosions";

static NETHER_PORTAL: LazyLock<Block> = LazyLock::new(|| named("minecraft:nether_portal"));
static RAYS: LazyLock<Vec<[f64; 3]>> = LazyLock::new(rays);
const DANGEROUS_SKULL_RESISTANCE: f32 = 0.8;
static WIND_IMMUNE_BLOCKS: LazyLock<Tag> = LazyLock::new(|| Tag::load(BLOCK_REGISTRY, WIND_IMMUNE));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockInteraction {
    Keep,
    Destroy,
    DestroyWithDecay,
    TriggerBlock,
}

impl BlockInteraction {
    fn affects_blocklike_entities(self) -> bool {
        matches!(self, BlockInteraction::Destroy | BlockInteraction::DestroyWithDecay)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Calculator {
    Default,
    UsedPortal,
    Anchor { pos: Pos, in_water: bool },
    WindCharge,
    PrimedCart,
    DangerousSkull,
    Simple { explodes_blocks: bool, immune: Option<HolderSet> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Player(u128),
    Mob(u128),
}

impl Cause {
    pub fn uuid(self) -> u128 {
        match self {
            Cause::Player(uuid) | Cause::Mob(uuid) => uuid,
        }
    }
}

pub struct Blast {
    pub center: [f64; 3],
    pub radius: f32,
    pub fire: bool,
    pub interaction: BlockInteraction,
    pub calculator: Calculator,
    pub source_kind: Option<usize>,
    pub source_facts: Option<calcite_loot::EntityParams>,
    pub wind_charge: bool,
    pub thrown_wind_charge: bool,
    pub triggers_blocks: bool,
    pub mob_caused: bool,
    pub cause: Option<Cause>,
    pub player_gathers: bool,
}

impl Blast {
    pub fn loot_breaker(&self) -> crate::world::drops::LootBreaker<'_> {
        use crate::world::drops::LootBreaker;
        match (&self.source_facts, self.source_kind.is_some()) {
            (Some(facts), _) => LootBreaker::Known(facts),
            (None, true) => LootBreaker::Unseen,
            (None, false) => LootBreaker::Nobody,
        }
    }

    pub fn interacts_with_blocks(&self) -> bool {
        self.interaction != BlockInteraction::Keep
    }

    pub fn is_small(&self) -> bool {
        self.radius < LARGE_RADIUS || !self.interacts_with_blocks()
    }

    pub fn affects_blocklike_entities(&self, mob_griefing: bool) -> bool {
        let not_wind_charge = !self.wind_charge;
        if mob_griefing { not_wind_charge } else { self.interaction.affects_blocklike_entities() && not_wind_charge }
    }

    fn resistance(&self, state: BlockState, pos: Pos) -> Option<f32> {
        if self.calculator == Calculator::UsedPortal && state.block() == *NETHER_PORTAL {
            return None;
        }
        if self.calculator == (Calculator::Anchor { pos, in_water: true }) {
            return Some(water().explosion_resistance());
        }
        if self.calculator == Calculator::WindCharge {
            return WIND_IMMUNE_BLOCKS.contains(state).then_some(IMMUNE_RESISTANCE);
        }
        if let Calculator::Simple { immune: Some(immune), .. } = self.calculator {
            return immune.contains(BLOCK_REGISTRY, u32::from(state.block().id())).then_some(IMMUNE_RESISTANCE);
        }
        let fluid = state.fluid_state();
        if state.is_air() && fluid.is_empty() {
            return None;
        }
        let resistance = state.block().explosion_resistance().max(fluid.kind().explosion_resistance());
        if self.calculator == Calculator::DangerousSkull && super::wither_breaking::wither_can_destroy(state) {
            return Some(resistance.min(DANGEROUS_SKULL_RESISTANCE));
        }
        Some(resistance)
    }

    fn should_block_explode(&self, state: BlockState) -> bool {
        match self.calculator {
            Calculator::Simple { explodes_blocks, .. } => explodes_blocks,
            Calculator::UsedPortal => state.block() != *NETHER_PORTAL,
            _ => true,
        }
    }
}

fn rays() -> Vec<[f64; 3]> {
    let mut rays = Vec::new();
    for x in 0..GRID {
        for y in 0..GRID {
            for z in 0..GRID {
                let edge = |value: i32| value == 0 || value == GRID_EDGE;
                if !(edge(x) || edge(y) || edge(z)) {
                    continue;
                }
                let axis = |value: i32| f64::from(value as f32 / GRID_STEPS * 2.0 - 1.0);
                let [dx, dy, dz] = [axis(x), axis(y), axis(z)];
                let length = (dx * dx + dy * dy + dz * dz).sqrt();
                rays.push([dx, dy, dz].map(|axis| axis / length * f64::from(STEP)));
            }
        }
    }
    rays
}

impl Level {
    fn trace_blast(&mut self, blast: &Blast) -> Vec<Pos> {
        let mut exploded = GrowingHashSet::default();
        for direction in RAYS.iter() {
            let mut power = blast.radius * (MIN_POWER + self.random.next_float() * POWER_SPREAD);
            let mut at = blast.center;
            while power > 0.0 {
                let pos = at.map(floor);
                let state = self.block(pos);
                if !self.is_in_world_bounds(pos) {
                    break;
                }
                let spared = blast.calculator == Calculator::PrimedCart && (in_rails_tag(state) || in_rails_tag(self.block([pos[0], pos[1] + 1, pos[2]])));
                if let Some(resistance) = blast.resistance(state, pos) {
                    power -= (if spared { 0.0 } else { resistance } + RESISTANCE_OFFSET) * STEP;
                }
                if power > 0.0 && !spared && blast.should_block_explode(state) {
                    exploded.insert(BlockPosKey(pos));
                }
                at = [0, 1, 2].map(|axis| at[axis] + direction[axis]);
                power -= STEP_DECAY;
            }
        }
        exploded.into_ordered().into_iter().map(|BlockPosKey(pos)| pos).collect()
    }

    pub fn seen_percent(&self, center: [f64; 3], area: &Aabb, context: &CollisionContext) -> f32 {
        let steps = [0, 1, 2].map(|axis| 1.0 / ((area.max[axis] - area.min[axis]) * 2.0 + 1.0));
        let offset = |step: f64| (1.0 - (1.0 / step).floor() * step) / 2.0;
        let (x_offset, z_offset) = (offset(steps[0]), offset(steps[2]));
        if steps.iter().any(|&step| step < 0.0) {
            return 0.0;
        }
        let lerp = |delta: f64, axis: usize| area.min[axis] + delta * (area.max[axis] - area.min[axis]);
        let first = [area.min[0] + x_offset, area.min[1], area.min[2] + z_offset];
        let last = [lerp(1.0, 0) + x_offset, lerp(1.0, 1), lerp(1.0, 2) + z_offset];
        if self.clear_exposure(first, last, center) {
            return 1.0;
        }
        let (mut hits, mut count) = (0, 0);
        let mut xx = 0.0;
        while xx <= 1.0 {
            let mut yy = 0.0;
            while yy <= 1.0 {
                let mut zz = 0.0;
                while zz <= 1.0 {
                    let from = [lerp(xx, 0) + x_offset, lerp(yy, 1), lerp(zz, 2) + z_offset];
                    if self.clear_line(from, center, context) {
                        hits += 1;
                    }
                    count += 1;
                    zz += steps[2];
                }
                yy += steps[1];
            }
            xx += steps[0];
        }
        hits as f32 / count as f32
    }
}
