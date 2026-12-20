use calcite_data::{GameEvent, entity_type_id};
use calcite_java::uuid::uuid_to_string;

use super::fangs::EVOKER_FANGS;
use super::mob::{self, Circumstances, FangVolley, Hazard, SpawnReason, VexSummons};
use super::vibrations::vibration_source;
use super::{Behavior, StoreHost, create_entity};
use crate::game::Game;
use crate::world::game_events::Context;
use crate::world::interaction::block_center;

const VEX: &str = "minecraft:vex";
const ENTITY_PLACE: &str = "minecraft:entity_place";
const RED: usize = 14;
const VEX_RISE: i32 = 1;

impl Game {
    fn caster_place_event(&mut self, level: usize, caster: i32, at: [f64; 3]) {
        let source = self.entities[level].get(caster).map(vibration_source);
        self.shared.world.levels[level].game_event(GameEvent::named(ENTITY_PLACE), at, Context::of(source, None));
    }

    pub(super) fn summon_vexes(&mut self, level: usize, caster: i32, summons: &VexSummons) {
        let Some((owner, team)) = self.entities[level].get(caster).map(|entity| (entity.uuid, self.scoreboard.team_of(&uuid_to_string(entity.uuid)).map(|team| team.name.clone()))) else {
            return;
        };
        let Some(kind) = entity_type_id(VEX) else {
            return;
        };
        for (offset, life) in summons.offsets.iter().zip(summons.lives) {
            let block = [summons.origin[0] + offset[0], summons.origin[1] + VEX_RISE, summons.origin[2] + offset[1]];
            let Some(mut vex) = create_entity(kind, self.shared.next_entity_id()) else {
                continue;
            };
            vex.body.snap_to([f64::from(block[0]) + 0.5, f64::from(block[1]), f64::from(block[2]) + 0.5], [0.0, 0.0]);
            let world = &self.shared.world;
            let hazard = Hazard { difficulty: world.difficulty, effective: world.effective_difficulty(level, block) };
            let spawn = Circumstances { biome: world.levels[level].biome_id(block), reason: SpawnReason::MobSummoned, hazard, spot: mob::Spot::default() };
            let shared = &mut self.shared;
            let mut host = StoreHost { store: &self.entities[level], ids: &shared.entity_ids, jockey: None };
            mob::finalize_spawn_in(&mut vex, &spawn, &mut shared.world.levels[level].random, &mut None, &mut host);
            mob::bind_vex(&mut vex, owner, block, life);
            if let Some(team) = &team {
                let mut packets = Vec::new();
                self.scoreboard.add_to_team(&uuid_to_string(vex.uuid), team, &mut packets);
                self.scoreboard_packets(packets);
            }
            self.spawn_with_reason(level, vex, "SPELL");
            self.caster_place_event(level, caster, block_center(block));
        }
    }

    pub(super) fn spawn_fangs(&mut self, level: usize, caster: i32, volley: FangVolley) {
        let Some(owner) = self.entities[level].get(caster).map(|entity| entity.uuid) else {
            return;
        };
        let Some(kind) = entity_type_id(EVOKER_FANGS) else {
            return;
        };
        for fang in volley.fangs {
            let Some(mut entity) = create_entity(kind, self.shared.next_entity_id()) else {
                continue;
            };
            if let Behavior::Fangs(state) = &mut entity.behavior {
                state.warmup = fang.delay;
                state.owner = Some(owner);
            }
            entity.body.rotation[0] = fang.yaw_radians * calcite_java::mth::RAD_TO_DEG;
            entity.body.position = fang.position;
            self.spawn_entity(level, entity);
            self.caster_place_event(level, caster, fang.position);
        }
    }

    pub(super) fn wololo(&mut self, level: usize, sheep: i32) {
        if let Some(entity) = self.entities[level].get_mut(sheep)
            && super::flying::alive(entity)
        {
            mob::sheep::set_color(&mut entity.data, RED);
        }
    }
}
