use std::collections::VecDeque;

use calcite_data::{Block, RedstoneRule, UseRule};

use super::block_entities::type_id;
use super::potent_sulfur::is_potent_sulfur;
use super::blocks::Pos;
use super::Level;

const END_GATEWAY: &str = "minecraft:end_gateway";
const MOB_SPAWNER: &str = "minecraft:mob_spawner";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockEvent {
    pub pos: Pos,
    pub block: Block,
    pub b0: u8,
    pub b1: u8,
}

pub enum SoundName {
    Registered(u32),
    Direct(String),
}

pub struct EventSound {
    pub event: SoundName,
    pub volume: f32,
    pub pitch: f32,
    pub seed: i64,
}

pub struct Fired {
    pub event: BlockEvent,
    pub sound: Option<EventSound>,
    pub effects: Vec<super::interaction::Effect>,
}

#[derive(Default)]
pub struct BlockEvents {
    queued: VecDeque<BlockEvent>,
}

impl BlockEvents {
    fn add(&mut self, event: BlockEvent) {
        if !self.queued.contains(&event) {
            self.queued.push_back(event);
        }
    }
}

impl Level {
    pub(crate) fn pop_block_event(&mut self) -> Option<BlockEvent> { self.block_events.queued.pop_front() }
    pub fn block_event(&mut self, pos: Pos, block: Block, b0: u8, b1: u8) {
        self.block_events.add(BlockEvent { pos, block, b0, b1 });
    }

    pub fn clear_block_events_in(&mut self, min: Pos, max: Pos) {
        let inside = |[x, y, z]: Pos| {
            (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y) && (min[2]..=max[2]).contains(&z)
        };
        self.block_events.queued.retain(|event| !inside(event.pos));
    }

    pub(crate) fn fire_block_event(&mut self, state: calcite_data::BlockState, event: BlockEvent, fired: &mut Vec<Fired>) {
            let triggered = match state.block().redstone_rule() {
                RedstoneRule::Note => self.note_triggered(state, event.pos).map(Some),
                RedstoneRule::Piston => self.piston_triggered(state, event.pos, event.b0, event.b1).then_some(None),
                RedstoneRule::Bell => self.bell_triggered(event.pos, event.b0).then_some(None),
                _ if state.block().use_rule() == UseRule::DecoratedPot => self.pot_triggered(event.pos, event.b0, event.b1).then_some(None),
                _ if state.block_entity_type() == type_id(END_GATEWAY) => self.gateway_triggered(event.pos, event.b0).then_some(None),
                _ if is_potent_sulfur(state.block()) => Some(None),
                _ if state.block_entity_type() == type_id(MOB_SPAWNER) => self.spawner_triggered(event.b0).then_some(None),
                _ => self.trigger_event(&event).then_some(None),
            };
            if let Some(sound) = triggered {
                let effects = self.release();
                fired.push(Fired { event, sound, effects });
            }
    }
}
