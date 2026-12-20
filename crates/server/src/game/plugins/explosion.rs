use crate::game::{Game, explosion::Source};
use crate::world::explosion::{Blast, BlastPositions, BlockInteraction};
use calcite_plugins::{Change, Location, world_events::{BLOCK_EXPLODE, ENTITY_EXPLODE}};

impl Game {
    pub(in crate::game) fn explode_block(&mut self, level: usize, state: calcite_data::BlockState, explosion: crate::game::explosion::Explosion) {
        let previous = self.shared.world.levels[level].plugin_events.exploded.replace((explosion.center, state));
        self.explode(level, explosion);
        self.shared.world.levels[level].plugin_events.exploded = previous;
    }

    pub(in crate::game) fn plugin_explosion(&mut self, level: usize, blast: &mut Blast, source: Option<&Source>, positions: &mut BlastPositions) {
        let class = if source.is_some() { ENTITY_EXPLODE } else { BLOCK_EXPLODE };
        if !self.listens_for(class) { return; }
        let (result, yield_) = match blast.interaction {
            BlockInteraction::Destroy => ("DESTROY", 1.),
            BlockInteraction::DestroyWithDecay => ("DESTROY_WITH_DECAY", blast.radius.recip()),
            BlockInteraction::TriggerBlock => ("TRIGGER_BLOCK", 0.),
            BlockInteraction::Keep => return,
        };
        let location = Location { world: level, position: blast.center, rotation: [0.; 2] };
        let place = &self.shared.world.levels[level];
        let mut blocks: Vec<[i32; 3]> = positions.iter().filter(|&pos| !place.block(pos).is_air()).collect();
        let before = blocks.clone();
        let original = place.plugin_events.exploded.filter(|(at, _)| *at == blast.center && source.is_none()).map(|(_, state)| super::worlds::describe_block(state));
        let change = self.with_plugins(|vm, game| vm.explosion_event(game, location, source.map(|s| s.uuid), original, result, yield_, &mut blocks));
        match change {
            Change::Cancel => *positions = BlastPositions::Wide(Vec::new()),
            Change::Replace(value) => {
                if value != yield_ && blast.interaction != BlockInteraction::TriggerBlock {
                    blast.interaction = if value >= 1. { BlockInteraction::Destroy } else { BlockInteraction::DestroyWithDecay };
                    blast.radius = value.max(0.).recip();
                }
                if blocks != before { *positions = BlastPositions::Wide(blocks); }
            }
            Change::Keep => {
                if blocks != before { *positions = BlastPositions::Wide(blocks); }
            }
        }
    }
}
