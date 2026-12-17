use calcite_data::damage_type_ids::MOB_ATTACK;
use calcite_data::effect_ids::POISON;
use calcite_java::uuid::uuid_to_string;
use calcite_protocol::play;

use super::mob;
use crate::game::play::body::Footstep;
use crate::game::play::{DamageSource, EffectInstance};
use crate::game::commands::Target;
use crate::game::scoreboard::teams_allow_damage;
use crate::game::sounds::sound_id;
use crate::game::{Game, send};
use crate::messages::ConnectionId;

const STING_SOUND: &str = "minecraft:entity.puffer_fish.sting";
const STING_EVENT: u8 = 9;
const POISON_TICKS_PER_STATE: i32 = 60;

struct Sting {
    source: DamageSource,
    state: i32,
    silent: bool,
    position: [f64; 3],
    sound_source: i32,
}

impl Game {
    fn sting_from(&self, level: usize, puffer: i32, victim_team: Option<&str>) -> Option<Sting> {
        let entity = self.entities[level].get(puffer)?;
        let team = self.scoreboard.team_of(&uuid_to_string(entity.uuid));
        if !teams_allow_damage(team, victim_team) {
            return None;
        }
        let culprit = self.mob_culprit(level, puffer)?;
        let source = DamageSource {
            kind: MOB_ATTACK.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let sound_source = mob::state(entity)?.sound_source();
        Some(Sting { source, state: mob::puff_state(&entity.data), silent: entity.silent(), position: entity.body.position, sound_source })
    }

    pub(super) fn puffer_sting(&mut self, level: usize, puffer: i32, target: i32) {
        let victim_team = self.entities[level].get(target).and_then(|victim| self.scoreboard.team_of(&uuid_to_string(victim.uuid))).map(|team| team.name.clone());
        let Some(sting) = self.sting_from(level, puffer, victim_team.as_deref()) else {
            return;
        };
        if self.hurt_mob(level, target, &sting.source, (1 + sting.state) as f32) != Some(true) {
            return;
        }
        let poison = EffectInstance::new(POISON, POISON_TICKS_PER_STATE * sting.state, 0, false, true);
        self.affect_mob(level, target, |entity, _, effects| mob::add_effect(entity, poison, effects));
        if !sting.silent {
            let step = Footstep { sound: sound_id(STING_SOUND).into(), volume: 1.0, pitch: 1.0, position: sting.position };
            self.play_footstep(level, &step, sting.sound_source, None);
        }
    }

    pub(in crate::game) fn puffer_touch_player(&mut self, level: usize, puffer: i32, connection: ConnectionId) {
        let Some(name) = self.player(connection).map(|player| player.profile.name.clone()) else {
            return;
        };
        let victim_team = self.scoreboard.team_of(&name).map(|team| team.name.clone());
        let Some(sting) = self.sting_from(level, puffer, victim_team.as_deref()) else {
            return;
        };
        if sting.state <= 0 {
            return;
        }
        let hurt = self.hurt_player(connection, &sting.source, (1 + sting.state) as f32);
        if hurt != Some(true) {
            return;
        }
        if !sting.silent
            && let Some(peer) = self.peers.get(&connection)
        {
            send(&peer.commands, play::game_event(STING_EVENT, 0.0));
        }
        let poison = EffectInstance::new(POISON, POISON_TICKS_PER_STATE * sting.state, 0, false, true);
        let facts = self.loot_facts(Target::Entity(level, puffer));
        self.player_suffers(connection, |player, arena| {
            player.add_effect_from(poison, facts.as_ref(), arena);
            player.send_touched_health(arena);
        });
    }
}
