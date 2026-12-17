use calcite_data::damage_type_ids::STING;
use calcite_data::effect_ids::POISON;
use calcite_data::entity_data_ids::LIVING_ENTITY_DATA_STINGER_COUNT_ID;
use calcite_protocol::play::EntityValue;

use super::mob::{self, MobAttack};
use super::{Behavior, Member};
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::play::{DamageSource, EffectInstance};

const NORMAL: u8 = 2;
const HARD: u8 = 3;
const POISON_SECONDS_NORMAL: i32 = 10;
const POISON_SECONDS_HARD: i32 = 18;
const TICKS_PER_SECOND: i32 = 20;
const NEUTRAL: i32 = 6;

fn poison_seconds(difficulty: u8) -> i32 {
    match difficulty {
        NORMAL => POISON_SECONDS_NORMAL,
        HARD => POISON_SECONDS_HARD,
        _ => 0,
    }
}

impl Game {
    pub(super) fn bee_sting(&mut self, level: usize, attacker: i32, attack: &MobAttack, backup: mob::fauna::StingBackup) {
        let Some(mut culprit) = self.mob_culprit(level, attacker) else {
            return;
        };
        culprit.position = attack.position;
        let source = DamageSource {
            kind: STING.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let connection = self.entities[level].player_connection(attack.target);
        let hurt = match connection {
            Some(connection) => self.hurt_player(connection, &source, attack.damage),
            None => self.hurt_mob(level, attack.target, &source, attack.damage),
        };
        if hurt != Some(true) {
            if let Some(entity) = self.entities[level].get_mut(attacker) {
                mob::fauna::sting_missed(entity, backup);
            }
            return;
        }
        let victim = connection.map_or(Member::Entity(attack.target), Member::Player);
        self.post_attack_effects(level, victim, &source);
        if self.stick_stinger(level, victim) {
            let seconds = poison_seconds(self.shared.difficulty());
            if seconds > 0 {
                self.add_member_effect(level, victim, EffectInstance::new(POISON, seconds * TICKS_PER_SECOND, 0, false, true), Some(Target::Entity(level, attacker)));
            }
        }
        let Some(sound) = self.entities[level].get_mut(attacker).and_then(mob::fauna::stung) else {
            return;
        };
        self.play_footstep(level, &sound, NEUTRAL, None);
    }

    fn stick_stinger(&mut self, level: usize, victim: Member) -> bool {
        match victim {
            Member::Player(connection) => self.player_mut(connection).map(|player| player.stick_stinger()).is_some(),
            Member::Entity(id) => {
                let Some(entity) = self.entities[level].get_mut(id).filter(|entity| matches!(entity.behavior, Behavior::Mob(_))) else {
                    return false;
                };
                let count = entity.data.int(LIVING_ENTITY_DATA_STINGER_COUNT_ID);
                entity.data.set(LIVING_ENTITY_DATA_STINGER_COUNT_ID, EntityValue::Int(count + 1));
                true
            }
        }
    }
}
