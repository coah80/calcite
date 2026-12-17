use crate::game::entities::{Behavior, Entity, projectile_owner};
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
