use calcite_data::entity_type_id;

use super::{Effect, create_entity, mob};
use crate::game::Game;
use crate::game::play::body::Footstep;
use super::effect::Heard;
use crate::game::sounds::BLOCKS;
use crate::world::hatching::Hatchling;

const SPAWN_VOLUME: f32 = 1.0;
const SPAWN_PITCH: f32 = 1.0;

impl Game {
    pub(in crate::game) fn spawn_hatchling(&mut self, level: usize, hatchling: &Hatchling) {
        let id = self.shared.next_entity_id();
        let Some(mut entity) = entity_type_id(hatchling.kind).and_then(|kind| create_entity(kind, id)) else {
            return;
        };
        mob::hatched(&mut entity, hatchling.baby, hatchling.home, hatchling.persistent);
        entity.snap_to(hatchling.position);
        entity.body.rotation = [hatchling.y_rot, 0.0];
        if hatchling.turns_head {
            entity.body.head = hatchling.y_rot;
        }
        let position = entity.body.position;
        let reason = if hatchling.kind == "minecraft:happy_ghast" { "REHYDRATION" } else { "EGG" };
        if !self.spawn_with_reason(level, entity, reason) { return; }
        if let Some(sound) = hatchling.sound {
            let step = Footstep { sound: sound.into(), volume: SPAWN_VOLUME, pitch: SPAWN_PITCH, position };
            self.apply_entity_effects(level, id, position, vec![Effect::Heard(Heard { sound: step, source: BLOCKS, entity: true, except: None })]);
        }
    }
}
