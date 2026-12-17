use calcite_data::attribute_ids::ATTACK_KNOCKBACK;
use calcite_data::damage_type_ids::MOB_ATTACK;

use super::Game;
use super::attacking::{attack_damage_type, swing_direction};
use super::enchanted::{DAMAGE, WeaponKnockback, weapon_reads_loot};
use super::entities::{Member, mob};
use super::mace::{Smasher, can_smash, is_mace};
use super::play::{DamageSource, Shoves, pushing};
use super::stabbing::Thrust;

const STAB_KNOCKBACK: f32 = 0.4;
const KNOCKBACK_SLOWDOWN: f64 = 0.6;

impl Game {
    pub(super) fn mob_stab_attack(&mut self, level: usize, attacker: i32, target: Member, thrust: &Thrust) -> bool {
        let Thrust { weapon, base_damage, damages, knocks_back, dismounts, .. } = *thrust;
        let Some(culprit) = self.mob_culprit(level, attacker) else {
            return false;
        };
        let living = match target {
            Member::Player(connection) => match self.player(connection) {
                Some(_) => true,
                None => return false,
            },
            Member::Entity(id) => match self.stabbed_living(level, id) {
                Some(living) => living,
                None => return false,
            },
        };
        let smash = self.entities[level].get(attacker).is_some_and(|entity| is_mace(weapon) && can_smash(entity.body.fall_distance, mob::fall_flying(entity)));
        let kind = attack_damage_type(weapon, smash, MOB_ATTACK.get());
        let Some((yaw, base)) = self.entities[level].get(attacker).and_then(|entity| Some((entity.body.rotation[0], mob::state(entity)?.living.attributes.value(ATTACK_KNOCKBACK) as f32))) else {
            return false;
        };
        let main_hand = culprit.weapon.clone();
        let source = DamageSource {
            kind,
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let reads = weapon_reads_loot(weapon, &[DAMAGE]);
        let Some(damage) = self.with_struck(level, target, (&source, reads), |struck, random| struck.weapon_value(random, (weapon, DAMAGE), base_damage)) else {
            return false;
        };
        let direction = swing_direction(yaw);
        let knockback = WeaponKnockback { weapon: main_hand.as_ref(), base, bonus: 0.0 };
        let shoves = if knocks_back { Shoves { push: Some(STAB_KNOCKBACK), weapon: Some(knockback), direction } } else { Shoves { push: None, weapon: None, direction } };
        let dealt = match target {
            Member::Player(connection) => self.apply_player_hit(connection,&source,damages.then_some(damage),calcite_plugins::HitStyle::Normal,None,|player,arena,input|{
                if damages&&matches!(input,super::play::HitInput::Cancelled){return (false,0);}
                let hurt=damages&&player.receive_hit(&source,input,arena);
                let struck = player.struck_victim((&source, arena), shoves.reads_loot());
                let shoves = shoves.resolve(&struck, player.random());
                for shove in shoves.iter().filter(|shove| shove.power > 0.0) {
                    player.shove(shove.power, shove.direction);
                }
                (hurt, pushing(&shoves))
            }),
            Member::Entity(id) => self.stab_entity(level, id, (&source, damage, damages), (&shoves, false), living).map(|blow| (blow.hurt, blow.pushes)),
        };
        let Some((dealt, pushes)) = dealt else {
            return false;
        };
        let slowdowns = if living { pushes } else { 0 };
        if let Some(entity) = self.entities[level].get_mut(attacker) {
            for _ in 0..slowdowns {
                entity.body.delta[0] *= KNOCKBACK_SLOWDOWN;
                entity.body.delta[2] *= KNOCKBACK_SLOWDOWN;
            }
        }
        let dismounted = dismounts && self.dismount_stabbed(level, target);
        let smasher = self.entities[level]
            .get(attacker)
            .filter(|entity| living && is_mace(weapon) && can_smash(entity.body.fall_distance, mob::fall_flying(entity)))
            .map(|entity| Smasher { member: Member::Entity(attacker), position: entity.body.position, fall_distance: entity.body.fall_distance });
        if let Some(smasher) = smasher {
            self.mace_smash(level, &smasher, target);
        }
        if dealt {
            self.post_attack_effects(level, target, &source);
        }
        if !dealt && !knocks_back && !dismounted {
            return false;
        }
        self.remember_victim(level, Member::Entity(attacker), target);
        let sound = self.entities[level].get_mut(attacker).and_then(mob::attack_sound);
        if let Some((sound, source)) = sound {
            self.play_footstep(level, &sound, source, None);
        }
        true
    }
}
