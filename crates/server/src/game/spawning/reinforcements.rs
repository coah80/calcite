use calcite_random::{LegacyRandom, RandomSource};

use super::placement::is_spawn_position_ok;
use super::rules::{RuleContext, check_spawn_rules};
use super::state::SpawnPlayer;
use crate::game::Game;
use crate::game::entities::mob::{self, Circumstances, Hazard, SpawnReason};
use crate::game::entities::{Entity, StoreHost, create_entity};
use crate::game::entity_collisions::no_hard_collision;
use crate::physics::{Aabb, Fluids, contains_any_liquid_in, no_collision_in};

const ATTEMPTS: usize = 50;
const MIN_REACH: i32 = 7;
const MAX_REACH: i32 = 40;
const PLAYER_CLEARANCE: f64 = 7.0;

fn next_int(random: &mut LegacyRandom, min: i32, max: i32) -> i32 {
    if min >= max { min } else { random.next_int_bounded(max - min + 1) + min }
}

fn offset(random: &mut LegacyRandom) -> i32 {
    next_int(random, MIN_REACH, MAX_REACH) * next_int(random, -1, 1)
}

fn player_near(players: &[SpawnPlayer], [x, y, z]: [f64; 3]) -> bool {
    players.iter().filter(|player| !player.spectator && player.alive).any(|player| {
        let [dx, dy, dz] = [player.position[0] - x, player.position[1] - y, player.position[2] - z];
        dx * dx + dy * dy + dz * dz < PLAYER_CLEARANCE * PLAYER_CLEARANCE
    })
}

impl Game {
    fn reinforcement_unobstructed(&self, level: usize, players: &[SpawnPlayer], area: &Aabb) -> bool {
        let store = &self.entities[level];
        let entities = store.search(area).into_iter().filter_map(|id| store.get(id)).filter(|entity| entity.bounding_box().intersects(area));
        !entities.into_iter().any(|entity| entity.blocks_building()) && !players.iter().any(|player| !player.spectator && player.area.intersects(area))
    }

    fn reinforcement_fits(&self, level: usize, players: &[SpawnPlayer], reinforcement: &Entity) -> bool {
        let area = reinforcement.bounding_box();
        let place = &self.shared.world.levels[level];
        !player_near(players, reinforcement.body.position)
            && self.reinforcement_unobstructed(level, players, &area)
            && no_collision_in(place, area, Fluids::Pass)
            && no_hard_collision(&self.entities[level], &area, None)
            && (mob::state(reinforcement).is_some_and(|mob| mob::spawns_in_liquid(&mob.kind)) || !contains_any_liquid_in(place, &area))
    }

    fn reinforcement_spot(&mut self, level: usize, caller: i32, kind: usize, players: &[SpawnPlayer]) -> Option<[i32; 3]> {
        let random = &mut self.entities[level].get_mut(caller)?.random;
        let [x, y, z] = [offset(random), offset(random), offset(random)];
        let origin = self.entities[level].get(caller)?.body.position.map(|value| value.floor() as i32);
        let spot = [origin[0] + x, origin[1] + y, origin[2] + z];
        let place = &mut self.shared.world.levels[level];
        if !is_spawn_position_ok(&*place, kind, spot) {
            return None;
        }
        let mut context = RuleContext { level: place, players, peaceful: self.shared.world.difficulty == 0, reason: SpawnReason::Reinforcement };
        (check_spawn_rules(&mut context, kind, spot) == Some(true)).then_some(spot)
    }

    pub(in crate::game) fn call_reinforcements(&mut self, level: usize, caller: i32, target: i32) {
        let Some(kind) = self.entities[level].get(caller).map(|entity| entity.kind) else {
            return;
        };
        let Some(mut reinforcement) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        let players = self.spawn_players(level);
        for _ in 0..ATTEMPTS {
            let Some(spot) = self.reinforcement_spot(level, caller, kind, &players) else {
                continue;
            };
            reinforcement.body.position = spot.map(f64::from);
            if !self.reinforcement_fits(level, &players, &reinforcement) {
                continue;
            }
            self.send_reinforcement(level, caller, target, reinforcement);
            return;
        }
    }

    fn send_reinforcement(&mut self, level: usize, caller: i32, target: i32, mut reinforcement: Entity) {
        mob::aim_reinforcement(&mut reinforcement, target);
        let world = &self.shared.world;
        let block = reinforcement.body.position.map(|value| value.floor() as i32);
        let hazard = Hazard { difficulty: world.difficulty, effective: world.effective_difficulty(level, block) };
        let spawn = Circumstances { biome: world.levels[level].biome_id(block), reason: SpawnReason::Reinforcement, hazard, spot: mob::Spot::default() };
        let shared = &mut self.shared;
        let mut host = StoreHost { store: &self.entities[level], ids: &shared.entity_ids, jockey: None };
        mob::finalize_spawn_in(&mut reinforcement, &spawn, &mut shared.world.levels[level].random, &mut None, &mut host);
        let jockey = host.jockey;
        let rider = self.seat_jockey(level, &mut reinforcement, jockey);
        mob::charge_callee(&mut reinforcement);
        self.spawn_with_reason(level, reinforcement, "REINFORCEMENTS");
        if let Some(rider) = rider {
            self.spawn_with_reason(level, rider, "JOCKEY");
        }
        if let Some(entity) = self.entities[level].get_mut(caller) {
            mob::charge_caller(entity);
        }
    }
}
