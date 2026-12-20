use calcite_random::RandomSource;

use super::OrbAwards;
use crate::game::Game;
use crate::game::play::{DeathOrbs, chunk_of};
use crate::game::tracking::entity_pairing;
use crate::messages::ConnectionId;

impl Game {
    pub(in crate::game) fn pop_recipe_experience(&mut self, level: usize, position: [f64; 3], count: i32, experience: f32) {
        let reward = self.recipe_reward(level, count, experience);
        self.award_experience(level, (position, [0.0; 3]), reward);
    }

    pub(in crate::game) fn recipe_reward(&mut self, level: usize, count: i32, experience: f32) -> i32 {
        let product = count as f32 * experience;
        let floored = product.floor() as i32;
        let fraction = product - floored as f32;
        let mut reward = floored;
        if fraction != 0.0 && self.shared.world.levels[level].random.next_float() < fraction {
            reward += 1;
        }
        reward
    }

    pub(in crate::game) fn award_death_orbs(&mut self, level: usize, dying: ConnectionId, orbs: DeathOrbs) {
        let Game { entities, shared, .. } = self;
        let (world, ids) = shared.world_and_ids();
        let mut awards = OrbAwards { store: &mut entities[level], ids, spawned: Vec::new() };
        awards.award_toward(world, level, (orbs.position, [0.0; 3]), orbs.amount);
        let mut packets = Vec::new();
        for id in awards.spawned {
            let Some(orb) = self.entities[level].get(id) else {
                continue;
            };
            let sees = self.player(dying).is_some_and(|player| player.tracks_chunk(chunk_of(orb.body.position)));
            if sees {
                packets.extend(entity_pairing(orb, None));
            }
            self.start_tracking_entity(level, id, sees.then_some(dying));
        }
        let _ = orbs.packets.send(packets);
    }
}
