use std::sync::LazyLock;

use calcite_data::{Direction, ProjectileHitRule};
use calcite_loot::EntityParams;
use calcite_random::RandomSource;

use super::Level;
use super::blocks::{Pos, UPDATE_ALL_IMMEDIATE, UPDATE_INVISIBLE, UPDATE_LIMIT, UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS, sound_event};
use super::dripleaf::FULL;
use super::game_events::{Context, Source};
use super::interaction::{is_true, with_bool};
use super::tnt::PRIME_FUSE;

const LIT: &str = "lit";
const WATERLOGGED: &str = "waterlogged";
const CRACKED: &str = "cracked";
const CHIME_PITCH: f32 = 0.5;
const CHIME_SPREAD: f32 = 1.2;
const POT_FLAGS: u32 = UPDATE_INVISIBLE | UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS;

static CHIME: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.amethyst_block.chime"));

pub struct ProjectileStrike {
    pub pos: Pos,
    pub face: Direction,
    pub location: [f64; 3],
    pub on_fire: bool,
    pub may_interact: bool,
    pub may_break: bool,
    pub fast_trident: bool,
    pub arrow: bool,
    pub projectile: Source,
    pub owner: Option<Source>,
    pub player_owner: Option<Source>,
    pub may_prime: bool,
    pub breaker: Option<EntityParams>,
}

pub enum Struck {
    Nothing,
    Rang,
    Target(i32),
}

impl Level {
    pub fn projectile_hit(&mut self, strike: &ProjectileStrike) -> Struck {
        let pos = strike.pos;
        let state = self.block(pos);
        match state.block().projectile_hit_rule() {
            ProjectileHitRule::Nothing => {}
            ProjectileHitRule::Candle => {
                if strike.on_fire && !is_true(state, LIT) && !is_true(state, WATERLOGGED) {
                    self.set_block(pos, with_bool(state, LIT, true), UPDATE_ALL_IMMEDIATE);
                }
            }
            ProjectileHitRule::Amethyst => {
                let pitch = CHIME_PITCH + self.random.next_float() * CHIME_SPREAD;
                self.play_sound(*CHIME, pos, 1.0, pitch);
            }
            ProjectileHitRule::Bell => {
                let height = strike.location[1] - f64::from(pos[1]);
                if self.hit_bell(state, pos, strike.face, height, strike.player_owner) == Some(true) {
                    return Struck::Rang;
                }
            }
            ProjectileHitRule::BigDripleaf => self.tilt_dripleaf(state, pos, FULL, true),
            ProjectileHitRule::Campfire => {
                if strike.on_fire && strike.may_interact && !is_true(state, LIT) && !is_true(state, WATERLOGGED) {
                    self.set_block(pos, with_bool(state, LIT, true), UPDATE_ALL_IMMEDIATE);
                }
            }
            ProjectileHitRule::ChorusFlower => {
                if strike.may_interact && strike.may_break {
                    self.destroy_block_by(pos, strike.projectile, strike.breaker.as_ref());
                }
            }
            ProjectileHitRule::DecoratedPot => {
                if strike.may_interact && strike.may_break {
                    self.set_block(pos, with_bool(state, CRACKED, true), POT_FLAGS);
                    self.destroy_block_by(pos, strike.projectile, strike.breaker.as_ref());
                }
            }
            ProjectileHitRule::Speleothem => {
                if strike.may_interact && strike.may_break && strike.fast_trident {
                    self.destroy_block(pos, true, UPDATE_LIMIT);
                }
            }
            ProjectileHitRule::Target => return Struck::Target(self.target_hit(state, pos, (strike.face, strike.location), strike.arrow)),
            ProjectileHitRule::Tnt => {
                if strike.on_fire && strike.may_interact && strike.may_prime {
                    let owner = strike.owner;
                    self.with_prime(pos, "PROJECTILE", None, Some(strike.projectile.uuid), move |level| {
                        if level.prime_by_projectile(pos, owner) { level.remove_block(pos); }
                    });
                }
            }
        }
        Struck::Nothing
    }

    fn prime_by_projectile(&mut self, pos: Pos, owner: Option<Source>) -> bool {
        if !self.spawn_primed_tnt(pos, owner.map(|owner| owner.uuid)) {
            return false;
        }
        self.block_game_event(PRIME_FUSE, pos, Context::of(owner, None));
        true
    }
}
