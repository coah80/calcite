use std::sync::LazyLock;

use calcite_data::{BlockState, Direction, FluidType, LiquidContainer, PickupRule};
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_ALL_IMMEDIATE, UPDATE_LIMIT, sound_event};
use super::super::game_events::{Context, Source};
use super::super::interaction::{Effect, ParticleEffect, can_survive, is_true, with_bool};
use super::containers::can_place_liquid;
use super::{LAVA, WATER, WATERLOGGED};
use crate::world::destroy_event::DESTROY_BLOCK;

const FLUID_PLACE: &str = "minecraft:fluid_place";
pub const FLUID_PICKUP: &str = "minecraft:fluid_pickup";
const EVAPORATE_VOLUME: f32 = 0.5;
const EVAPORATE_PITCH: f32 = 2.6;
const EVAPORATE_PITCH_SPREAD: f32 = 0.8;
const EVAPORATE_SPREAD: f32 = 1.0;
const EVAPORATE_SMOKE: i32 = 8;

static EMPTY: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:item.bucket.empty"));
static EMPTY_LAVA: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:item.bucket.empty_lava"));
static EVAPORATE: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.fire.extinguish"));
static LARGE_SMOKE: LazyLock<i32> = LazyLock::new(|| calcite_data::particle_id("minecraft:large_smoke"));

fn evaporation_smoke(pos: Pos) -> ParticleEffect {
    ParticleEffect { kind: *LARGE_SMOKE, position: pos.map(f64::from), spread: [EVAPORATE_SPREAD; 3], speed: 0.0, count: EVAPORATE_SMOKE }
}

pub struct Emptying {
    pub fluid: FluidType,
    pub shift: bool,
    pub creative: bool,
    pub source: Option<Source>,
    pub quiet: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Poured {
    Evaporated,
    Placed,
}

impl Level {
    pub(crate) fn bucket_target(&self, emptying: &Emptying, pos: Pos, hit: Option<(Pos, Direction)>) -> Option<Pos> {
        let fluid = emptying.fluid;
        if fluid.is_empty() { return None; }
        let state = self.block(pos);
        let place = state.can_be_replaced_by_fluid() || state.block().liquid_container() != LiquidContainer::None
            && can_place_liquid(state, fluid.source_state(), emptying.creative);
        if state.is_air() || place && (!emptying.shift || hit.is_none()) { return Some(pos); }
        let (clicked, direction) = hit?;
        self.bucket_target(emptying, direction.relative(clicked), None)
    }

    pub fn empty_bucket(&mut self, emptying: &Emptying, pos: Pos, hit: Option<(Pos, Direction)>, effects: &mut Vec<Effect>) -> Option<Poured> {
        let pos = self.bucket_target(emptying, pos, hit)?;
        let fluid = emptying.fluid;
        let state = self.block(pos);
        let container = state.block().liquid_container();
        let may_replace = state.can_be_replaced_by_fluid();
        if self.block_flag(calcite_data::env_ids::WATER_EVAPORATES, pos) && fluid == *WATER {
            if !self.is_in_valid_bounds(pos) {
                self.drain_events(effects);
                return None;
            }
            let spread = (self.random.next_float() - self.random.next_float()) * EVAPORATE_PITCH_SPREAD;
            self.drain_events(effects);
            effects.push(self.sound_effect(*EVAPORATE, pos, EVAPORATE_VOLUME, EVAPORATE_PITCH + spread));
            effects.push(Effect::AlternativeParticle(evaporation_smoke(pos)));
            return Some(Poured::Evaporated);
        }
        if container != LiquidContainer::None && fluid == *WATER {
            self.place_liquid(pos, state, fluid.source_state());
        } else {
            if may_replace && !state.is_liquid() {
                self.destroy_block(pos, true, UPDATE_LIMIT);
            }
            let placed = self.set_block(pos, fluid.source_state().legacy_block(), UPDATE_ALL_IMMEDIATE);
            if !placed && !state.fluid_state().is_source() {
                self.drain_events(effects);
                return None;
            }
        }
        self.drain_events(effects);
        if emptying.quiet {
            return Some(Poured::Placed);
        }
        let sound = if fluid == *LAVA { *EMPTY_LAVA } else { *EMPTY };
        effects.push(self.sound_effect(sound, pos, 1.0, 1.0));
        self.block_game_event(FLUID_PLACE, pos, Context::of(emptying.source, None));
        Some(Poured::Placed)
    }

    pub(crate) fn bucket_contents(state: BlockState, creative: bool) -> Option<u32> {
        let pickup = state.block().bucket_pickup()?;
        match pickup.rule {
            PickupRule::None => None,
            PickupRule::Liquid if !state.fluid_state().is_source() => None,
            PickupRule::Barrier if !creative => None,
            PickupRule::Waterlogged | PickupRule::Barrier if !is_true(state, WATERLOGGED) => None,
            _ => Some(pickup.item),
        }
    }

    pub fn pickup_block(&mut self, pos: Pos, state: BlockState, creative: bool) -> Option<u32> {
        let item = Self::bucket_contents(state, creative)?;
        match state.block().bucket_pickup()?.rule {
            PickupRule::None => None,
            PickupRule::Liquid | PickupRule::BubbleColumn => {
                self.set_block(pos, BlockState::AIR, UPDATE_ALL_IMMEDIATE);
                Some(item)
            }
            PickupRule::Waterlogged | PickupRule::Barrier => {
                self.set_block(pos, with_bool(state, WATERLOGGED, false), UPDATE_ALL);
                if !can_survive(self, state, pos).unwrap_or(true) {
                    self.destroy_block(pos, true, UPDATE_LIMIT);
                }
                Some(item)
            }
            PickupRule::PowderSnow => {
                self.set_block(pos, BlockState::AIR, UPDATE_ALL_IMMEDIATE);
                self.level_event(DESTROY_BLOCK, pos, i32::from(state.id()));
                Some(item)
            }
        }
    }
}
