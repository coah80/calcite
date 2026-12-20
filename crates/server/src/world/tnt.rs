use std::sync::LazyLock;

use super::game_events::Context;
use calcite_data::{Block, BlockState};
use calcite_random::RandomSource;

use super::Level;
use super::blocks::{Pos, named};
use super::interaction::{Effect, is_true};

const FULL_TURN: f32 = (std::f64::consts::PI * 2.0) as f32;
const DRIFT: f64 = 0.02;
const LIFT: f32 = 0.2;
const CENTER: f64 = 0.5;
pub const DEFAULT_FUSE: i32 = 80;

const UNSTABLE: &str = "unstable";
pub const PRIME_FUSE: &str = "minecraft:prime_fuse";

static TNT: LazyLock<Block> = LazyLock::new(|| named("minecraft:tnt"));

pub struct Primed {
    pub position: [f64; 3],
    pub delta: [f64; 3],
    pub fuse: i32,
    pub owner: Option<u128>,
    pub sound_seed: Option<i64>,
}

pub fn is_tnt(block: Block) -> bool {
    block == *TNT
}

pub fn short_fuse(fuse: i32, random: &mut impl RandomSource) -> i32 {
    random.next_int_bounded((fuse / 4).max(1)) + fuse / 8
}

impl Level {
    pub fn primed_at(&mut self, [x, y, z]: Pos, owner: Option<u128>) -> Primed {
        let turn = self.random.next_double() * f64::from(FULL_TURN);
        Primed {
            position: [f64::from(x) + CENTER, f64::from(y), f64::from(z) + CENTER],
            delta: [-calcite_math::sin(turn) * DRIFT, f64::from(LIFT), -calcite_math::cos(turn) * DRIFT],
            fuse: DEFAULT_FUSE,
            owner,
            sound_seed: None,
        }
    }

    pub(in crate::world) fn prime_tnt(&mut self, pos: Pos) -> bool {
        if !self.spawn_primed_tnt(pos, None) {
            return false;
        }
        self.block_game_event(PRIME_FUSE, pos, Context::default());
        true
    }

    pub(in crate::world) fn prime_powered_tnt(&mut self, pos: Pos) {
        if self.has_neighbor_signal(pos) {
            self.with_prime(pos, "REDSTONE", None, None, move |level| {
                if level.prime_tnt(pos) { level.remove_block(pos); }
            });
        }
    }

    pub(in crate::world) fn tnt_will_destroy(&mut self, state: BlockState, pos: Pos, instabuild: bool, actor: Option<u128>) {
        if !instabuild && is_true(state, UNSTABLE) {
            self.with_prime(pos, "BLOCK_BREAK", None, actor, move |level| { level.prime_tnt(pos); });
        }
    }

    pub(in crate::world) fn spawn_primed_tnt(&mut self, pos: Pos, owner: Option<u128>) -> bool {
        if !self.fire.tnt_explodes {
            return false;
        }
        let mut primed = self.primed_at(pos, owner);
        primed.sound_seed = Some(self.sound_seeds.borrow_mut().next_long());
        self.queue_effect(Effect::Primed(primed));
        true
    }

    pub(in crate::world) fn exploded_tnt(&mut self, pos: Pos, owner: Option<u128>) -> Primed {
        let mut primed = self.primed_at(pos, owner);
        primed.fuse = short_fuse(primed.fuse, &mut self.random);
        primed
    }
}
