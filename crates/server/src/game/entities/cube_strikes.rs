use calcite_data::damage_type_ids::MOB_ATTACK;
use calcite_java::uuid::uuid_to_string;

use super::Member;
use super::mob;
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::play::DamageSource;
use crate::game::scoreboard::teams_allow_damage;
use crate::messages::ConnectionId;
use crate::physics::Aabb;

const SIGHT_RANGE: f64 = 128.0;

impl Game {
    pub(in crate::game) fn cube_touch_player(&mut self, level: usize, cube: i32, connection: ConnectionId) {
        self.cube_strike(level, cube, Member::Player(connection));
        self.player_suffers(connection, |player, arena| player.send_touched_health(arena));
    }

    pub(super) fn cube_strike(&mut self, level: usize, cube: i32, victim: Member) {
        let Some(entity) = self.entities[level].get(cube) else {
            return;
        };
        if !mob::cube_deals_damage(entity) || entity.removed || mob::dead_or_dying(entity) {
            return;
        }
        let Some(damage) = mob::cube_attack_damage(entity) else {
            return;
        };
        let own_team = self.scoreboard.team_of(&uuid_to_string(entity.uuid));
        if !teams_allow_damage(own_team, self.member_team(level, victim).as_deref()) {
            return;
        }
        let Some(hitbox) = self.member_box(level, victim) else {
            return;
        };
        let reaches = self.entities[level].get(cube).is_some_and(|entity| mob::melee_reaches(self.attack_area(level, cube), &hitbox, mob::main_hand(entity), 0.0));
        if !reaches || !self.cube_sees(level, cube, Target::of(level, victim)) {
            return;
        }
        let Some(culprit) = self.mob_culprit(level, cube) else {
            return;
        };
        let source = DamageSource {
            kind: MOB_ATTACK.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let hurt = match victim {
            Member::Player(connection) => self.hurt_player(connection, &source, damage),
            Member::Entity(id) => self.hurt_mob(level, id, &source, damage),
        };
        if hurt != Some(true) {
            return;
        }
        let sound = self.entities[level].get_mut(cube).and_then(mob::cube_attack_sound);
        if let Some(sound) = sound
            && let Some(position) = self.entities[level].get(cube).map(|entity| entity.body.position)
        {
            self.apply_entity_effects(level, cube, position, vec![sound]);
        }
        self.post_attack_effects(level, victim, &source);
    }

    fn attack_area(&self, level: usize, id: i32) -> Aabb {
        let store = &self.entities[level];
        let Some(entity) = store.get(id) else {
            return Aabb::new([0.0; 3], [0.0; 3]);
        };
        let own = entity.bounding_box();
        let Some(mount) = entity.vehicle.and_then(|vehicle| store.get(vehicle)).map(super::Entity::bounding_box) else {
            return own;
        };
        Aabb::new([own.min[0].min(mount.min[0]), own.min[1], own.min[2].min(mount.min[2])], [own.max[0].max(mount.max[0]), own.max[1], own.max[2].max(mount.max[2])])
    }

    fn cube_sees(&self, level: usize, id: i32, seen: Target) -> bool {
        let Some(entity) = self.entities[level].get(id) else {
            return false;
        };
        let Some(to) = self.eye_of(seen) else {
            return false;
        };
        let [x, y, z] = entity.body.position;
        let from = [x, y + f64::from(entity.size().eye_height), z];
        let distance = (0..3).map(|axis| (to[axis] - from[axis]).powi(2)).sum::<f64>().sqrt();
        distance <= SIGHT_RANGE && self.shared.world.levels[level].clip_colliders_for(from, to, &entity.collision_context()).miss
    }
}
