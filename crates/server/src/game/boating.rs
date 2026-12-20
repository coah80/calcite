use calcite_data::GameEvent;

use super::Game;
use super::entities::{Behavior, boat, vehicle};
use super::play::DamageSource;
use crate::messages::ConnectionId;
use crate::world::game_events::Context;

const SPLASH: &str = "minecraft:splash";

impl Game {
    pub(super) fn begin_boat_tick(&mut self, level: usize, id: i32) {
        if self.entities[level].get(id).and_then(boat::state).is_none() {
            return;
        }
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let eject = boat::state(&entity).is_some() && boat::begin(&mut entity, &self.shared.world, level);
        self.entities[level].restore(entity);
        if eject {
            self.eject_passengers(level, id);
        }
        let store = &self.entities[level];
        let controlled = store.get(id).and_then(|entity| entity.passengers.first()).is_some_and(|first| store.has_player(*first));
        if let Some(boat) = self.entities[level].get_mut(id).and_then(boat::state_mut) {
            boat.controlled = controlled;
        }
    }

    pub(in crate::game) fn boat_removed(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id).filter(|entity| !entity.removed) else {
            return;
        };
        let position = entity.body.position;
        let boat = boat::state(entity).is_some();
        if !boat && vehicle::cargo(entity).is_none() {
            return;
        }
        self.spill_chest_vehicle(level, id, position);
        self.spawn_block_drops(level);
        if boat {
            self.drop_leash(level, id, true, true);
        }
    }
}

impl Game {
    pub(in crate::game) fn controller_splash(&mut self, level: usize, vehicle: Option<i32>, at: [f64; 3]) {
        let store = &self.entities[level];
        let controller = vehicle.and_then(|id| store.get(id)).and_then(|entity| entity.passengers.first()).and_then(|first| store.player_connection(*first));
        let source = controller.and_then(|connection| self.player(connection)).map(|player| player.vibration_source());
        let context = self.with_online_player(Context::of(source, None));
        self.shared.world.levels[level].game_event(GameEvent::named(SPLASH), at, context);
    }
}

impl Game {
    pub(in crate::game) fn vehicle_hurt(&self) -> vehicle::VehicleHurt {
        vehicle::VehicleHurt::of(&self.shared.world.rules)
    }

    pub(in crate::game) fn hurt_vehicle(&mut self, level: usize, id: i32, source: &DamageSource, amount: f32) -> Option<bool> {
        let Some(amount) = self.vehicle_damage(level, id, source, amount) else { return Some(false) };
        let rules = self.vehicle_hurt();
        let mut entity = self.entities[level].take(id)?;
        if !matches!(entity.behavior, Behavior::Boat(_) | Behavior::Minecart(_)) {
            self.entities[level].restore(entity);
            return None;
        }
        let mut effects = Vec::new();
        let hurt = vehicle::hurt(&mut entity, source, amount, &rules, &mut effects);
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
        Some(hurt)
    }
}

impl Game {
    pub(super) fn paddle(&mut self, origin: ConnectionId, paddles: [bool; 2]) {
        let Some((level, vehicle)) = self.controlled_vehicle(origin) else {
            return;
        };
        if let Some(entity) = self.entities[level].get_mut(vehicle).filter(|entity| boat::state(entity).is_some()) {
            boat::set_paddles(&mut entity.data, paddles);
        }
    }
}
