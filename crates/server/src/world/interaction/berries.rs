use std::sync::LazyLock;

use calcite_data::BlockState;
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS, item_named, sound_event};
use super::super::game_events::{BLOCK_CHANGE, Context, Source};
use super::using::{BlockUse, Hand, Outcome};
use super::{Effect, is_true, value, with};

const BERRIES: &str = "berries";
const AGE: &str = "age";
const MAX_AGE: i32 = 3;
const PICKED_AGE: &str = "1";
const CAVE_VINE: &str = "minecraft:harvest/cave_vine";
const SWEET_BERRY_BUSH: &str = "minecraft:harvest/sweet_berry_bush";
const LOW_PITCH: f32 = 0.8;
const PITCH_SPREAD: f32 = 0.4;
const NO_ITEM: u32 = 0;

static CAVE_VINES_PICK: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.cave_vines.pick_berries"));
static BUSH_PICK: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.sweet_berry_bush.pick_berries"));
static BONE_MEAL: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:bone_meal"));

fn age(state: BlockState) -> i32 {
    value(state, AGE).and_then(|age| age.parse().ok()).unwrap_or(0)
}

fn harvest(level: &mut Level, table: &str, state: BlockState, pos: Pos, source: Option<Source>, main: Option<bool>) {
    let tool = ItemStack::new(NO_ITEM, 0, Patch::default());
    let drops = level.interact_loot(table, state, pos, &tool);
    let cave = table == CAVE_VINE;
    if level.plugin_events.smp.harvest && let (Some(main), Some(actor)) = (main, source) {
        return level.harvest_with(actor.uuid, pos, state, main, drops, move |level, drops| finish_harvest(level, state, pos, source, cave, drops));
    }
    finish_harvest(level, state, pos, source, cave, drops);
}

fn finish_harvest(level: &mut Level, state: BlockState, pos: Pos, source: Option<Source>, cave: bool, drops: Vec<ItemStack>) {
    for drop in drops { level.pop_resource(pos, drop); }
    let (sound, range, picked) = if cave {
        (*CAVE_VINES_PICK, 1.2 - LOW_PITCH, with(state, BERRIES, "false"))
    } else {
        (*BUSH_PICK, PITCH_SPREAD, with(state, AGE, PICKED_AGE))
    };
    let pitch = LOW_PITCH + level.random.next_float() * range;
    level.play_sound(sound, pos, 1.0, pitch);
    level.set_block(pos, picked, UPDATE_CLIENTS);
    level.block_game_event(BLOCK_CHANGE, pos, Context::of(source, Some(picked)));
}

pub fn use_cave_vines(level: &mut Level, state: BlockState, pos: Pos, source: Option<Source>) {
    harvest(level, CAVE_VINE, state, pos, source, None);
}

pub fn pick_glow_berries(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !is_true(state, BERRIES) {
        return BlockUse::Pass;
    }
    harvest(level, CAVE_VINE, state, pos, hand.source, Some(hand.main));
    level.drain_events(effects);
    BlockUse::Used(Outcome::default())
}

pub fn bush_refuses_bone_meal(state: BlockState, hand: &Hand) -> bool {
    age(state) != MAX_AGE && hand.held.is_some_and(|stack| stack.item == *BONE_MEAL)
}

pub fn pick_sweet_berries(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if age(state) <= 1 {
        return BlockUse::Pass;
    }
    harvest(level, SWEET_BERRY_BUSH, state, pos, hand.source, Some(hand.main));
    level.drain_events(effects);
    BlockUse::Used(Outcome::default())
}
