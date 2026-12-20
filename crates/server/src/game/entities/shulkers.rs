use calcite_data::entity_type_id;
use calcite_random::LegacyRandom;

use super::members::Member;
use super::mob::{self, ShulkerAct};
use super::create_entity;
use crate::game::Game;
use crate::physics::Aabb;

const SHULKER: &str = "minecraft:shulker";

impl Game {
    pub(super) fn shulker_act(&mut self, level: usize, id: i32, act: ShulkerAct) {
        match act {
            ShulkerAct::Teleport => self.teleport_shulker(level, id),
            ShulkerAct::Split { from, area } => self.split_shulker(level, id, from, area),
            ShulkerAct::Push { area, push } => self.push_by_peek(level, id, &area, push),
            ShulkerAct::Shoot { target, from } => self.shoot_shulker_bullet(level, id, target, from),
            ShulkerAct::Unride(from) => self.unride_shulker(level, id, from),
        }
    }

    pub(in crate::game) fn teleport_shulker(&mut self, level: usize, id: i32) {
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let mut effects = Vec::new();
        mob::teleport_shulker(&mut entity, (&self.shared.world, level), &self.entities[level], &mut effects);
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
    }

    fn split_shulker(&mut self, level: usize, id: i32, from: [f64; 3], area: Aabb) {
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let mut effects = Vec::new();
        let mut random = std::mem::replace(&mut *self.shared.world.levels[level].random, LegacyRandom::new(0));
        let split = mob::split_shulker(&mut entity, (&self.shared.world, level), &self.entities[level], (from, area), &mut random, &mut effects);
        *self.shared.world.levels[level].random = random;
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
        let Some(split) = split else {
            return;
        };
        let child_id = self.shared.next_entity_id();
        let Some(mut child) = entity_type_id(SHULKER).and_then(|kind| create_entity(kind, child_id)) else {
            return;
        };
        mob::set_shulker_color(&mut child.data, split.color);
        child.snap_to(split.at);
        self.spawn_with_reason(level, child, "BREEDING");
    }

    fn push_by_peek(&mut self, level: usize, id: i32, area: &Aabb, push: [f64; 3]) {
        let store = &self.entities[level];
        let root = store.root_vehicle(id);
        let targets: Vec<Member> = store
            .members_near(area)
            .into_iter()
            .filter(|member| match *member {
                Member::Entity(other) => other != id && store.get(other).is_some_and(|entity| {
                    !entity.removed && !entity.no_physics && !mob::is_shulker(entity) && store.root_vehicle(other) != root && entity.bounding_box().intersects(area)
                }),
                Member::Player(connection) => self.player(connection).is_some_and(|player| {
                    let player_root = player.vehicle().map_or(player.entity_id(), |vehicle| store.root_vehicle(vehicle));
                    !player.is_spectator() && player_root != root && player.bounding_box(&self.shared).intersects(area)
                }),
            })
            .collect();
        for target in targets {
            match target {
                Member::Entity(other) => self.move_one_by_shulker(level, other, push),
                Member::Player(connection) => self.move_player_by_shulker(level, connection, push),
            }
        }
    }

    fn unride_shulker(&mut self, level: usize, id: i32, from: [f64; 3]) {
        let Some((position, vehicle)) = self.entities[level].get(id).map(|entity| (entity.body.position, entity.vehicle)) else {
            return;
        };
        self.place_shulker(level, id, from);
        self.eject_passengers(level, id);
        if let Some(vehicle) = vehicle {
            self.dismount_entity(level, id, vehicle);
        }
        self.place_shulker(level, id, position);
    }

    fn place_shulker(&mut self, level: usize, id: i32, position: [f64; 3]) {
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.body.position = position;
        }
        self.entities[level].relocate(id);
    }
}
