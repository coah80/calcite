use calcite_ai::brain::keys::GOLEM_DETECTED_RECENTLY;
use calcite_data::entity_type_id;

use super::{Behavior, Entity, create_entity, mob};
use crate::game::Game;
use crate::game::Listener;
use crate::game::commands::Target;
use crate::game::play::{Arena, Scores};
use crate::game::spawning::{NearPlayers, Spawning};
use crate::messages::ConnectionId;
use crate::game::command_blocks::y_rot;
use crate::game::component::{self, Decoding};
use crate::world::golem_building::{BuiltGolem, ReleasedGolem};

const VILLAGER: &str = "minecraft:villager";
const CENTER: f64 = 0.5;
const VILLAGER_SEARCH: f64 = 10.0;
const AGREEING_LIMIT: usize = 5;
const DETECTED_TICKS: i64 = 599;
const SUMMON_WITNESS: f64 = 5.0;
const BOSS_SUMMON_WITNESS: f64 = 50.0;

fn villager(entity: &Entity) -> bool {
    entity.definition().name == VILLAGER
}

impl Game {
    pub(in crate::game) fn spawn_built_golem(&mut self, level: usize, built: &BuiltGolem) {
        let Some(mut golem) = entity_type_id(built.kind).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        if built.player_created {
            mob::set_golem_player_created(&mut golem.data, true);
        }
        golem.snap_to(built.position);
        golem.body.rotation = [built.boss_rotation.unwrap_or(0.0), 0.0];
        let witness = match built.boss_rotation {
            Some(y_rot) => {
                if let Behavior::Mob(mob) = &mut golem.behavior {
                    mob.living.y_body_rot = y_rot;
                }
                mob::make_invulnerable(&mut golem);
                BOSS_SUMMON_WITNESS
            }
            None => SUMMON_WITNESS,
        };
        let (id, area) = (golem.id, golem.bounding_box().inflate([witness; 3]));
        if built.boss_rotation.is_some() {
            let dimension = Some(self.shared.world.levels[level].name.clone());
            let facts = calcite_loot::EntityFacts { dimension, ..mob::loot_facts(&golem, &self.shared.world.levels[level]) };
            self.witness_summon(level, &area, &facts);
            self.spawn_with_reason(level, golem, "BUILD_WITHER");
            return;
        }
        let reason = match built.kind {
            "minecraft:snow_golem" => "BUILD_SNOWMAN",
            "minecraft:copper_golem" => "BUILD_COPPERGOLEM",
            _ => "BUILD_IRONGOLEM",
        };
        if !self.spawn_with_reason(level, golem, reason) { return; }
        if let Some(facts) = self.loot_facts(Target::Entity(level, id)) {
            self.witness_summon(level, &area, &facts);
        }
        let Some(weather) = built.weather else {
            return;
        };
        if let Some(golem) = self.entities[level].get_mut(id) {
            mob::set_copper_weather(&mut golem.data, weather);
        }
        if let Some(golem) = self.entities[level].get(id) {
            self.play_copper_spawn_sound(level, golem);
        }
    }

    fn witness_summon(&mut self, level: usize, area: &crate::physics::Aabb, facts: &calcite_loot::EntityFacts) {
        for connection in self.level_players(level) {
            if self.player(connection).is_some_and(|player| !player.is_spectator() && player.bounding_box(&self.shared).intersects(area)) {
                self.trigger_summoned(connection, facts.clone());
            }
        }
    }

    pub(in crate::game) fn release_statue_golem(&mut self, level: usize, released: ReleasedGolem) {
        let Some(mut golem) = entity_type_id(mob::COPPER_GOLEM).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        golem.set_custom_name(released.name.and_then(|name| component::decode(&Decoding::new(), &name).into_result().ok()));
        let yaw = y_rot(released.facing);
        let [x, y, z] = released.pos.map(f64::from);
        golem.body.rotation = [yaw, 0.0];
        golem.snap_to([x + CENTER, y, z + CENTER]);
        golem.body.head = yaw;
        if let Behavior::Mob(state) = &mut golem.behavior {
            state.living.y_body_rot = yaw;
        }
        self.play_copper_spawn_sound(level, &golem);
        self.spawn_entity(level, golem);
    }

    pub(in crate::game) fn trigger_summoned(&mut self, connection: ConnectionId, facts: calcite_loot::EntityFacts) {
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&connection)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            let mut arena = Arena { commands: &peer.commands, shared: &self.shared, scores: &mut scores };
            player.trigger_summoned_entity(facts, &mut arena);
        }
        self.flush_signals(connection);
        self.broadcast_from(connection, &others);
    }

    fn try_spawn_golem(&mut self, level: usize, start: [i32; 3]) -> Option<i32> {
        let players = NearPlayers::new(&self.shared.world.levels[level], &self.spawn_players(level));
        let difficulty = self.shared.difficulty();
        let (world, ids) = self.shared.world_and_ids();
        let clocks = &world.clocks;
        let mut spawning = Spawning { level: &mut world.levels[level], respawn: None, entities: &mut self.entities[level], players: &players, difficulty, clocks, ids, spawned: Vec::new() };
        let golem = spawning.try_spawn_golem(start)?;
        if !self.accept_fresh(level, golem, "VILLAGE_DEFENSE") { return None; }
        self.start_tracking_entity(level, golem, None);
        Some(golem)
    }

    pub(super) fn spawn_golem_if_needed(&mut self, level: usize, villager_id: i32, needed: i32) {
        let game_time = self.shared.world.levels[level].game_time();
        let Some(asker) = self.entities[level].get(villager_id) else {
            return;
        };
        if !mob::wants_golem(asker, game_time) {
            return;
        }
        let start = asker.body.block_position();
        let area = asker.bounding_box().inflate([VILLAGER_SEARCH; 3]);
        let store = &self.entities[level];
        let nearby: Vec<i32> = store.search(&area).into_iter().filter(|&id| store.get(id).is_some_and(villager)).collect();
        let agreeing = nearby.iter().filter_map(|&id| store.get(id)).filter(|other| mob::wants_golem(other, game_time)).take(AGREEING_LIMIT).count();
        if (agreeing as i32) < needed || self.try_spawn_golem(level, start).is_none() {
            return;
        }
        for id in nearby {
            if let Some(Behavior::Mob(other)) = self.entities[level].get_mut(id).map(|entity| &mut entity.behavior)
                && let Some(thinker) = other.thinker.as_deref_mut()
            {
                thinker.mind.memories.set_with_expiry(GOLEM_DETECTED_RECENTLY, true, DETECTED_TICKS);
            }
        }
    }
}
