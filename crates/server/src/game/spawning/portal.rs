use calcite_data::entity_type_id;

use super::placement::is_valid_spawn;
use super::state::NearPlayers;
use crate::game::Game;
use crate::game::entities::mob::SpawnReason;
use crate::game::spawn_eggs::snapped;
use crate::world::blocks::Pos;

const ZOMBIFIED_PIGLIN: &str = "minecraft:zombified_piglin";

impl Game {
    pub(in crate::game) fn spawn_from_portal(&mut self, level: usize, [x, y, z]: Pos) {
        let Some(kind) = entity_type_id(ZOMBIFIED_PIGLIN) else {
            return;
        };
        let here = &self.shared.world.levels[level];
        let chunk = (x >> 4, z >> 4);
        let players = NearPlayers::new(here, &self.spawn_players(level));
        if !players.close_for_spawning(here.chunk_map.players_nearby(chunk), chunk) || !is_valid_spawn(here, [x, y, z], kind) {
            return;
        }
        let id = self.shared.next_entity_id();
        let Some(mut piglin) = snapped(kind, ([x, y + 1, z], false, false), (&mut self.shared.world, level, id)) else {
            return;
        };
        let rider = self.finalize_hosted(level, &mut piglin, SpawnReason::Structure);
        piglin.portal_cooldown = piglin.dimension_changing_delay();
        let vehicle = piglin.vehicle;
        self.spawn_sounding(level, piglin, rider, "NETHER_PORTAL");
        if let Some(vehicle) = vehicle.and_then(|vehicle| self.entities[level].get_mut(vehicle)) {
            vehicle.portal_cooldown = vehicle.dimension_changing_delay();
        }
    }
}
