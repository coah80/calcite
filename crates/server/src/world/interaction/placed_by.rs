use std::sync::LazyLock;

use calcite_data::{BlockState, Direction, PlacedByRule};
use calcite_items::ItemStack;

use super::super::Level;
use super::super::block_entities::{item_data_contains, item_data_present};
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS, sound_event};
use super::placement::upper_half;
use calcite_random::RandomSource;
use calcite_worldgen::feature::pale_moss_topper;

use super::{Effect, NotPorted, facing, is_true, with, with_bool};

const HALF: &str = "half";
const PART: &str = "part";
const RECORD_ITEM: &str = "RecordItem";
const CRAFTER_DELAY: i32 = 4;
const DIODE_DELAY: i32 = 1;
const NO_WIRE_SOURCE: i32 = -1;

pub struct Placer<'a> {
    pub stack: &'a ItemStack,
    pub peaceful: bool,
    pub command_feedback: bool,
    pub name: &'a str,
}

static DRIED_GHAST_PLACE: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.dried_ghast.place"));
static DRIED_GHAST_PLACE_IN_WATER: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.dried_ghast.place_in_water"));

pub fn set_placed_by(level: &mut Level, pos: Pos, state: BlockState, placer: &Placer, effects: &mut Vec<Effect>) -> Result<(), NotPorted> {
    let stack = placer.stack;
    match state.block().placed_by_rule() {
        PlacedByRule::Nothing | PlacedByRule::Sign => {}
        PlacedByRule::Door | PlacedByRule::Bed | PlacedByRule::DoublePlant | PlacedByRule::SmallDripleaf => {
            let (other, next) = placement_partner(level, pos, state).ok_or(NotPorted)?;
            place_partner(level, other, next, effects);
        }
        PlacedByRule::Crafter => {
            if is_true(state, "triggered") {
                level.schedule_tick(pos, state.block(), CRAFTER_DELAY);
            }
        }
        PlacedByRule::Jukebox => {
            if item_data_contains(stack, RECORD_ITEM) {
                level.set_block(pos, with_bool(state, "has_record", true), UPDATE_CLIENTS);
                level.drain_events(effects);
            }
        }
        PlacedByRule::DriedGhast => {
            let sound = if is_true(state, "waterlogged") { *DRIED_GHAST_PLACE_IN_WATER } else { *DRIED_GHAST_PLACE };
            level.play_sound(sound, pos, 1.0, 1.0);
            level.drain_events(effects);
        }

        PlacedByRule::Piston => {
            level.check_if_extend(state, pos);
            level.drain_events(effects);
        }
        PlacedByRule::Diode => {
            if level.diode_should_turn_on(state, pos) {
                level.schedule_tick(pos, state.block(), DIODE_DELAY);
            }
        }
        PlacedByRule::TripwireHook => {
            level.calculate_hook(pos, state, false, false, NO_WIRE_SOURCE, None);
            level.drain_events(effects);
        }
        PlacedByRule::PaleMossCarpet => {
            let topper = pale_moss_topper(level, pos, |level| level.random.next_boolean());
            if !topper.is_air() {
                place_partner(level, Direction::Up.relative(pos), topper, effects);
            }
        }
        PlacedByRule::WitherSkull => {
            level.wither_skull_placed(pos, placer.peaceful);
            level.drain_events(effects);
        }
        PlacedByRule::CommandBlock => {
            level.command_block_placed(pos, state, item_data_present(stack), placer.command_feedback);
            level.drain_events(effects);
        }
        PlacedByRule::StructureBlock => level.structure_block_placed(pos, placer.name),
    }
    Ok(())
}

pub(crate) fn placement_partner(level: &Level, pos: Pos, state: BlockState) -> Option<(Pos, BlockState)> {
    let above = Direction::Up.relative(pos);
    match state.block().placed_by_rule() {
        PlacedByRule::Door => Some((above, with(state, HALF, "upper"))),
        PlacedByRule::Bed => Some((facing(state)?.relative(pos), with(state, PART, "head"))),
        PlacedByRule::DoublePlant | PlacedByRule::SmallDripleaf => Some((above, upper_half(level, above, state))),
        _ => None,
    }
}

fn place_partner(level: &mut Level, partner: Pos, partner_state: BlockState, effects: &mut Vec<Effect>) {
    level.set_block(partner, partner_state, UPDATE_ALL);
    level.drain_events(effects);
}
