use crate::game::Game;
use crate::game::commands::View;
use crate::game::entities::{Behavior, Entity, arrow, create_entity, default_stack, fishing, projectile, projectile_owner};
use calcite_plugins::{Projectile, ProjectileChange};

pub(super) fn read(entity: &Entity) -> Option<Projectile> {
    let (left_owner, shot) = match &entity.behavior {
        Behavior::Projectile(state) => (state.left_owner, state.has_been_shot),
        Behavior::Arrow(state) => (state.left_owner, state.has_been_shot),
        Behavior::Hook(state) => (state.left_owner, state.has_been_shot),
        _ => return None,
    };
    let owner = projectile_owner(entity).filter(|&uuid| uuid != 0 || !matches!(entity.behavior, Behavior::Hook(_)));
    Some(Projectile { owner, left_owner, shot })
}

pub(super) fn update(entity: &mut Entity, change: ProjectileChange, owner_id: Option<i32>) -> bool {
    use ProjectileChange::*;
    let (owner, id, left, shot) = match &mut entity.behavior {
        Behavior::Projectile(state) => (&mut state.owner, &mut state.owner_id, &mut state.left_owner, &mut state.has_been_shot),
        Behavior::Arrow(state) => (&mut state.owner, &mut state.owner_id, &mut state.left_owner, &mut state.has_been_shot),
        Behavior::Hook(state) => {
            match change {
                Shooter(uuid) => {
                    state.owner = uuid.unwrap_or_default();
                    state.owner_id = owner_id.unwrap_or_default();
                }
                LeftOwner(value) => state.left_owner = value,
                Shot(value) => state.has_been_shot = value,
            }
            return true;
        }
        _ => return false,
    };
    match change {
        Shooter(uuid) => {
            *owner = uuid;
            *id = owner_id;
        }
        LeftOwner(value) => *left = value,
        Shot(value) => *shot = value,
    }
    true
}

impl Game {
    pub(super) fn launch_from_entity(&mut self, uuid: u128, name: &str, velocity: Option<[f64; 3]>) -> Option<u128> {
        let kind = calcite_data::entity_type_id(name)?;
        let throwable = projectile::Throwable::of(name);
        let hook = name == "minecraft:fishing_bobber";
        if !hook && throwable.is_none() && arrow::ArrowKind::of(name).is_none() { return None; }
        let target = self.plugin_target(uuid)?;
        let source = self.view(target)?;
        if !source.is_living() || !source.is_alive() { return None; }
        let level = source.level();
        let eyes = source.anchor_position(&self.shared, true);
        let [yaw, pitch] = source.rotation();
        let owner = source.entity_id();
        let (motion, grounded) = match source {
            View::Player(player) => player.projectile_motion(),
            View::Entity(_, entity) => (entity.body.delta, entity.body.on_ground),
        };
        let caster = if hook {
            if source.player()?.fishing.is_some() { return None; }
            Some(fishing::Caster { uuid, entity_id: owner, position: source.position(), eye_y: eyes[1], rotation: [yaw, pitch] })
        } else { None };
        let id = self.shared.next_entity_id();
        let mut entity = create_entity(kind, id)?;
        entity.body.position = eyes;
        if let Some(caster) = caster {
            fishing::cast(&mut entity, &caster, 0, 0);
        } else {
            if !update(&mut entity, ProjectileChange::Shooter(Some(uuid)), Some(owner)) { return None; }
            if let Behavior::Arrow(arrow) = &mut entity.behavior && target.player().is_some() {
                arrow.set_player_owner(uuid, owner);
            }
            if throwable == Some(projectile::Throwable::FireworkRocket) {
                projectile::rocket::ignite(&mut entity, eyes, &default_stack(name)?);
                projectile::rocket::shot_at_angle(&mut entity);
            } else if !throwable.is_some_and(projectile::Throwable::wind_charge) {
                entity.body.position[1] -= 0.1;
            }
            let tuning = projectile::throw_for_entity(kind);
            if let Some(tuning) = tuning && let Behavior::Projectile(state) = &mut entity.behavior {
                let item = calcite_items::ItemStack::new(tuning.item, 1, Default::default());
                state.set_item(&mut entity.data, &item);
            }
            if velocity.is_none() {
                let (offset, power, spread) = match tuning {
                    Some(throw) => (throw.pitch_offset, throw.power, throw.uncertainty),
                    None if name == "minecraft:trident" => (0.0, 2.5, 1.0),
                    None if throwable.is_none() => (0.0, 3.0, 1.0),
                    None if throwable.is_some_and(projectile::Throwable::accelerates) => (0.0, 1.0, 0.0),
                    None => (0.0, 1.5, 1.0),
                };
                projectile::shoot(&mut entity, projectile::aim(pitch, yaw, offset), power, spread);
                entity.body.delta = projectile::with_source_movement(entity.body.delta, motion, grounded);
            }
        }
        if let Some(delta) = velocity {
            entity.body.delta = delta;
            entity.body.rotation = projectile::heading(delta);
        }
        let [x, _, z] = entity.body.position.map(|v| v.floor() as i32);
        if !self.hold_plugin_chunk(level, (x >> 4, z >> 4)) { return None; }
        let launched = entity.uuid;
        self.spawn_entity(level, entity);
        self.target_by_uuid(launched)?;
        if hook { self.player_mut(target.player()?)?.fishing = Some(id); }
        Some(launched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::entities::create_entity;
    use ProjectileChange::*;

    #[test]
    fn projectile_changes_reach_the_flight_state() {
        for name in ["arrow", "snowball", "trident", "fireball", "wind_charge", "splash_potion", "lingering_potion"] {
            let kind = calcite_data::entity_type_id(&format!("minecraft:{name}")).unwrap();
            let mut entity = create_entity(kind, 17).unwrap();
            assert_eq!(read(&entity).unwrap().owner, None);
            assert!(update(&mut entity, Shooter(Some(42)), Some(3)));
            assert_eq!(projectile_owner(&entity), Some(42));
            assert!(update(&mut entity, LeftOwner(true), None));
            assert!(update(&mut entity, Shot(true), None));
            assert_eq!(read(&entity), Some(Projectile { owner: Some(42), left_owner: true, shot: true }));
            assert!(update(&mut entity, Shooter(None), None));
            assert_eq!(projectile_owner(&entity), None);
        }
    }
}
