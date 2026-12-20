use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, WillDestroyRule};

use super::super::game_events::{BLOCK_DESTROY, Context, Source};
use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_SUPPRESS_DROPS};
use super::{Effect, NotPorted, facing, value, with_bool};
use crate::world::destroy_event::DESTROY_BLOCK;

const HALF: &str = "half";
const PART: &str = "part";
const WATER_NAME: &str = "minecraft:water";
const CRACKED: &str = "cracked";
const DISARMED: &str = "disarmed";
const QUIET_FLAGS: u32 = 260;
const EXTINGUISH_EVENT: i32 = 1009;
const SHEAR: &str = "minecraft:shear";

static WATER: LazyLock<BlockState> = LazyLock::new(|| {
    Block::from_name(WATER_NAME)
        .unwrap_or_else(|| panic!("{WATER_NAME} is a vanilla block"))
        .default_state()
});

pub struct Breaker {
    pub source: Option<Source>,
    pub prevents_drops: bool,
    pub correct_tool: bool,
    pub shatters_pots: bool,
    pub keeps_bees: bool,
    pub block_drops: bool,
    pub shears: bool,
}

pub fn will_destroy(
    level: &mut Level,
    pos: Pos,
    state: BlockState,
    breaker: &Breaker,
    effects: &mut Vec<Effect>,
) -> Result<BlockState, NotPorted> {
    match state.block().will_destroy_rule() {
        WillDestroyRule::Plain => {}
        WillDestroyRule::Door => {
            if breaker.prevents_drops || !breaker.correct_tool {
                remove_lower_half(level, pos, state, effects);
            }
        }
        WillDestroyRule::Bed => {
            if breaker.prevents_drops {
                remove_head(level, pos, state, effects)?;
            }
        }
        WillDestroyRule::DecoratedPot if breaker.shatters_pots => {
            let cracked = with_bool(state, CRACKED, true);
            level.set_block(pos, cracked, QUIET_FLAGS);
            level.drain_events(effects);
            return will_destroy_plain(level, pos, cracked, breaker, effects);
        }
        WillDestroyRule::DecoratedPot => {}
        WillDestroyRule::Beehive => level.beehive_will_destroy(pos, state, breaker)?,
        WillDestroyRule::ShulkerBox => level.shulker_box_will_destroy(pos, state, breaker),
        WillDestroyRule::CreakingHeart => level.creaking_heart_will_destroy(state, pos, breaker.source.as_ref().map(|source| source.uuid), breaker.prevents_drops, breaker.block_drops),
        WillDestroyRule::Tnt => level.tnt_will_destroy(state, pos, breaker.prevents_drops, breaker.source.map(|s| s.uuid)),
        WillDestroyRule::DoublePlant => {
            if breaker.prevents_drops {
                remove_lower_half(level, pos, state, effects);
            }
        }
        WillDestroyRule::PistonHead => {
            if breaker.prevents_drops {
                level.destroy_fitting_base(state, pos, false);
                level.drain_events(effects);
            }
        }
        WillDestroyRule::Fire => {
            level.level_event(EXTINGUISH_EVENT, pos, 0);
            level.drain_events(effects);
        }
        WillDestroyRule::Tripwire => {
            if breaker.shears {
                level.set_block(pos, with_bool(state, DISARMED, true), QUIET_FLAGS);
                level.block_game_event(SHEAR, pos, Context::of(breaker.source, None));
                level.drain_events(effects);
            }
        }
    }
    will_destroy_plain(level, pos, state, breaker, effects)
}

fn will_destroy_plain(level: &mut Level, pos: Pos, state: BlockState, breaker: &Breaker, effects: &mut Vec<Effect>) -> Result<BlockState, NotPorted> {
    if let Some(kind) = state.block().destroy_event() {
        effects.push(Effect::Event {
            kind,
            pos,
            data: i32::from(state.id()),
            from_actor: true,
        });
    }
    level.block_game_event(BLOCK_DESTROY, pos, Context::of(breaker.source, Some(state)));
    level.drain_events(effects);
    Ok(state)
}

fn remove_lower_half(level: &mut Level, pos: Pos, state: BlockState, effects: &mut Vec<Effect>) {
    if value(state, HALF) != Some("upper") {
        return;
    }
    let below = Direction::Down.relative(pos);
    let below_state = level.block(below);
    if below_state.block() != state.block() || value(below_state, HALF) != Some("lower") {
        return;
    }
    let replacement = if below_state.fluid().is_water_source() { *WATER } else { BlockState::AIR };
    level.set_block(below, replacement, UPDATE_ALL | UPDATE_SUPPRESS_DROPS);
    level.drain_events(effects);
    effects.push(destroy_event(below, below_state));
}

fn remove_head(level: &mut Level, pos: Pos, state: BlockState, effects: &mut Vec<Effect>) -> Result<(), NotPorted> {
    if value(state, PART) != Some("foot") {
        return Ok(());
    }
    let head = facing(state).ok_or(NotPorted)?.relative(pos);
    let head_state = level.block(head);
    if head_state.block() != state.block() || value(head_state, PART) != Some("head") {
        return Ok(());
    }
    level.set_block(head, BlockState::AIR, UPDATE_ALL | UPDATE_SUPPRESS_DROPS);
    level.drain_events(effects);
    effects.push(destroy_event(head, head_state));
    Ok(())
}

fn destroy_event(pos: Pos, state: BlockState) -> Effect {
    Effect::Event {
        kind: DESTROY_BLOCK,
        pos,
        data: i32::from(state.id()),
        from_actor: true,
    }
}
