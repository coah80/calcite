use calcite_data::damage_type_ids::MOB_ATTACK;
use calcite_java::uuid::uuid_to_string;

use super::Member;
use super::mob::{self, dragon::DragonAct};
use crate::game::Game;
use crate::game::play::DamageSource;
use crate::game::scoreboard::teams_allow_damage;
use crate::physics::Aabb;

const WING_PUSH: f64 = 4.0;
const WING_LIFT: f32 = 0.2;
const WING_MIN_SPREAD: f64 = 0.1;
const WING_DAMAGE: f32 = 5.0;
const BITE_DAMAGE: f32 = 10.0;
const HURT_GRACE: i32 = 2;

struct Victim {
    member: Member,
    position: [f64; 3],
    stamps: (i32, i32),
}

impl Game {
    pub(in crate::game) fn dragon_act(&mut self, level: usize, id: i32, act: DragonAct) {
        match act {
            DragonAct::Wing { area, center, sitting } => self.dragon_wing(level, id, &area, center, sitting),
            DragonAct::Bite(area) => self.dragon_bite(level, id, &area),
            DragonAct::Flame(position) => self.dragon_flame(level, id, position),
            DragonAct::Quench(cloud) => {
                if self.entities[level].get(cloud).is_some() {
                    self.discard_entity(level, cloud);
                }
            }
            DragonAct::Ignite(target, ticks) => {
                if let Some(entity) = self.entities[level].get_mut(target) {
                    mob::ignite(entity, ticks);
                }
            }
            DragonAct::Seen(sighting) => self.dragon_seen(level, &sighting),
            DragonAct::Killed(uuid) => self.dragon_killed(level, uuid),
        }
    }

    pub(in crate::game) fn hurt_dragon_part(&mut self, level: usize, part: i32, source: &DamageSource, amount: f32) -> Option<bool> {
        let owner = self.entities[level].part_owner(part)?;
        if self.entities[level].limb(part).is_some_and(|limb| limb.invulnerable_to_base(source)) {
            return Some(false);
        }
        self.affect_mob(level, owner, |entity, place, effects| mob::dragon::hurt_part(entity, part, source, amount, place, effects))
    }

    pub(in crate::game) fn kill_dragon(&mut self, level: usize, id: i32) {
        self.affect_mob(level, id, |entity, place, effects| mob::dragon::kill(entity, place, effects));
    }

    fn dragon_victims(&self, level: usize, dragon: i32, area: &Aabb) -> Vec<Victim> {
        self.entities[level]
            .members_near(area)
            .into_iter()
            .filter_map(|member| match member {
                Member::Player(connection) => {
                    let player = self.player(connection).filter(|player| !player.is_spectator() && !player.is_creative())?;
                    player.bounding_box(&self.shared).intersects(area).then(|| Victim { member, position: player.position(), stamps: player.hurt_by_mob_since() })
                }
                Member::Entity(id) if id == dragon => None,
                Member::Entity(id) => {
                    let entity = self.entities[level].get(id)?;
                    let mob = mob::state(entity)?;
                    let stamp = mob.combat.hurt_by_mob_stamp;
                    entity.bounding_box().intersects(area).then(|| Victim { member, position: entity.body.position, stamps: (stamp, entity.tick_count) })
                }
            })
            .collect()
    }

    fn dragon_allows_damage(&self, level: usize, dragon: i32, victim: Member) -> bool {
        let Some(uuid) = self.entities[level].get(dragon).map(|entity| entity.uuid) else {
            return false;
        };
        let team = self.scoreboard.team_of(&uuid_to_string(uuid));
        teams_allow_damage(team, self.member_team(level, victim).as_deref())
    }

    fn dragon_strikes(&mut self, level: usize, dragon: i32, victim: Member, damage: f32) {
        let Some(culprit) = self.mob_culprit(level, dragon) else {
            return;
        };
        let source = DamageSource { kind: MOB_ATTACK.get(), causing: Some(culprit.clone()), direct: Some(culprit), position: None, projectile_motion: None, burning_arrow: None };
        match victim {
            Member::Player(connection) => {
                self.hurt_player(connection, &source, damage);
            }
            Member::Entity(id) => {
                self.hurt_mob(level, id, &source, damage);
            }
        }
        self.post_attack_effects(level, victim, &source);
    }

    fn dragon_wing(&mut self, level: usize, dragon: i32, area: &Aabb, [cx, cz]: [f64; 2], sitting: bool) {
        for victim in self.dragon_victims(level, dragon, area) {
            let (xd, zd) = (victim.position[0] - cx, victim.position[2] - cz);
            let spread = (xd * xd + zd * zd).max(WING_MIN_SPREAD);
            let id = match victim.member {
                Member::Player(connection) => self.player(connection).map(|player| player.entity_id()),
                Member::Entity(id) => Some(id),
            };
            if let Some(id) = id {
                self.push_member(level, id, [xd / spread * WING_PUSH, f64::from(WING_LIFT), zd / spread * WING_PUSH]);
            }
            let (stamp, tick_count) = victim.stamps;
            if !sitting && stamp < tick_count - HURT_GRACE && self.dragon_allows_damage(level, dragon, victim.member) {
                self.dragon_strikes(level, dragon, victim.member, WING_DAMAGE);
            }
        }
    }

    fn dragon_bite(&mut self, level: usize, dragon: i32, area: &Aabb) {
        for victim in self.dragon_victims(level, dragon, area) {
            if self.dragon_allows_damage(level, dragon, victim.member) {
                self.dragon_strikes(level, dragon, victim.member, BITE_DAMAGE);
            }
        }
    }

    fn dragon_flame(&mut self, level: usize, dragon: i32, position: [f64; 3]) {
        let Some(owner) = self.entities[level].get(dragon).map(|entity| entity.uuid) else {
            return;
        };
        let Some(cloud) = self.spawn_dragon_flame(level, position, owner) else {
            return;
        };
        if let Some(state) = self.entities[level].get_mut(dragon).and_then(mob::dragon::dragon_of_mut) {
            state.adopt_flame(cloud);
        }
    }
}
