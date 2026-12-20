use std::cell::Cell;

use super::entity::Entity;
use super::mob::{self, Jockey, SpawnHost};
use super::{Entities, create_entity};
use crate::game::Game;
use crate::game::shared::next_id;
use crate::physics::Aabb;

pub struct StoreHost<'a> {
    pub store: &'a Entities,
    pub ids: &'a Cell<i32>,
    pub jockey: Option<Jockey>,
}

impl SpawnHost for StoreHost<'_> {
    fn unridden(&self, kind: usize, area: &Aabb) -> Option<i32> {
        unridden(self.store, kind, area)
    }

    fn create(&mut self, kind: usize) -> Option<Entity> {
        create_entity(kind, next_id(self.ids))
    }

    fn mount(&mut self, jockey: Jockey) {
        self.jockey = Some(jockey);
    }

    fn dismount(&mut self) -> Option<Jockey> {
        self.jockey.take()
    }
}

pub(super) fn unridden(store: &Entities, kind: usize, area: &Aabb) -> Option<i32> {
    store
        .search(area)
        .into_iter()
        .find(|id| store.get(*id).is_some_and(|entity| entity.kind == kind && entity.passengers.is_empty() && !mob::dead_or_dying(entity) && !entity.removed))
}

#[derive(Default)]
pub struct Seated {
    pub before: Vec<Entity>,
    pub after: Option<Entity>,
}

fn abandon(store: &mut Entities, left: Jockey, before: &mut Vec<Entity>) {
    match left {
        Jockey::Existing(vehicle) => {
            if let Some(chicken) = store.get_mut(vehicle) {
                mob::make_jockey(chicken);
            }
        }
        Jockey::New(chicken) => before.push(*chicken),
        Jockey::Rider { .. } | Jockey::Caravan { .. } => {}
    }
}

pub fn seat(store: &mut Entities, finalized: &mut Entity, jockey: Option<Jockey>) -> Seated {
    match jockey {
        None => Seated::default(),
        Some(Jockey::Existing(vehicle)) => {
            if let Some(chicken) = store.get_mut(vehicle) {
                mob::make_jockey(chicken);
                super::riding::mount(finalized, chicken);
            }
            Seated::default()
        }
        Some(Jockey::New(mut chicken)) => {
            super::riding::mount(finalized, &mut chicken);
            Seated { before: vec![*chicken], after: None }
        }
        Some(Jockey::Rider { mut rider, left }) => {
            let mut before = Vec::new();
            if let Some(left) = left {
                abandon(store, *left, &mut before);
            }
            super::riding::mount(&mut rider, finalized);
            Seated { before, after: Some(*rider) }
        }
        Some(Jockey::Caravan { left, mut mount, mut behind }) => {
            let mut before = Vec::new();
            if let Some(left) = left {
                abandon(store, *left, &mut before);
            }
            super::riding::mount(finalized, &mut mount);
            super::riding::mount(&mut behind, &mut mount);
            before.push(*mount);
            before.push(*behind);
            Seated { before, after: None }
        }
    }
}

impl Game {
    pub(in crate::game) fn seat_jockey(&mut self, level: usize, finalized: &mut Entity, jockey: Option<Jockey>) -> Option<Entity> {
        let seated = seat(&mut self.entities[level], finalized, jockey);
        for mount in seated.before {
            self.spawn_with_reason(level, mount, "MOUNT");
        }
        seated.after
    }
}
