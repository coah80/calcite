use calcite_nbt::Compound;

use super::create_entity;
use crate::game::Game;
use crate::game::mounting::Mount;
use crate::game::dimensions::PortalTicket;
use crate::game::play::{Arrival, Relatives, Transition};
use crate::messages::ConnectionId;
use crate::world::blocks::Pos;

#[derive(Clone, Copy)]
pub enum Arriving {
    Command,
    Portal { ticket: Option<Pos> },
}

#[derive(Clone, Copy)]
pub struct Crossing {
    pub level: usize,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub relatives: Relatives,
    pub arriving: Arriving,
}

enum Carried {
    Entity(i32),
    Player(ConnectionId),
}

impl Crossing {
    fn for_passenger(&self, vehicle: ([f64; 3], [f32; 2]), passenger: ([f64; 3], [f32; 2])) -> Crossing {
        let (relatives, [y_rot, x_rot]) = (self.relatives, self.rotation);
        let y_rot = y_rot + if relatives.has_y_rot() { 0.0 } else { passenger.1[0] - vehicle.1[0] };
        let x_rot = x_rot + if relatives.has_x_rot() { 0.0 } else { passenger.1[1] - vehicle.1[1] };
        let position = [0, 1, 2].map(|axis| {
            let offset = if relatives.has_position(axis) { 0.0 } else { passenger.0[axis] - vehicle.0[axis] };
            self.position[axis] + offset
        });
        Crossing { position, rotation: [y_rot, x_rot], ..*self }
    }

    fn player_transition(&self) -> (Transition, Option<PortalTicket>) {
        let (arrival, ticket) = match self.arriving {
            Arriving::Command => (Arrival::Quiet, None),
            Arriving::Portal { ticket } => (Arrival::PortalSound, Some(PortalTicket { level: self.level, at: ticket })),
        };
        let transition = Transition {
            level: self.level,
            position: self.position,
            rotation: self.rotation,
            relatives: self.relatives,
            missing_respawn_block: false,
            arrival,
        };
        (transition, ticket)
    }
}

impl Game {
    pub(in crate::game) fn move_entity_across(&mut self, from: usize, id: i32, crossing: &Crossing) -> Option<i32> {
        self.stop_entity_riding(from, id);
        let entity = self.entities[from].member_or_limb(id).filter(|entity| !entity.removed)?;
        let departure = (entity.save_alone()?, (entity.body.position, entity.body.rotation));
        let moved = self.move_departed_across(from, id, crossing, departure)?;
        self.finish_entity_teleport(crossing.level, moved);
        Some(moved)
    }

    pub(in crate::game) fn move_departed_across(&mut self, from: usize, id: i32, crossing: &Crossing, (tag, place): (Compound, ([f64; 3], [f32; 2]))) -> Option<i32> {
        let entity = self.entities[from].member_or_limb(id)?;
        let kind = entity.kind;
        let passengers = entity.passengers.clone();
        self.eject_passengers(from, id);
        let mut moved_passengers = Vec::new();
        for passenger in passengers {
            if let Some(carried) = self.carry_across(from, passenger, crossing, place) {
                moved_passengers.push(carried);
            }
        }
        let entity = self.entities[from].member_or_limb(id)?;
        let (portal_cooldown, portal) = (entity.portal_cooldown, entity.portal);
        let mut moved = create_entity(kind, self.shared.next_entity_id())?;
        for _ in 0..super::mob::dragon::part_count(kind) {
            self.shared.next_entity_id();
        }
        moved.load(&tag);
        super::tnt::note_teleport(&mut moved);
        moved.portal_cooldown = portal_cooldown;
        moved.portal = portal;
        self.remove_changed_dimension(from, id);
        moved.body.teleport_to(crossing.position, crossing.rotation, crossing.relatives);
        let new_id = moved.id;
        if let Some(id) = self.admit_entity(crossing.level, moved, None) { self.start_admitted(crossing.level, id, None); }
        for passenger in moved_passengers {
            match passenger {
                Carried::Entity(passenger) => self.entities[crossing.level].start_riding(passenger, new_id),
                Carried::Player(connection) => {
                    self.start_player_riding(connection, new_id, Mount::Restore);
                }
            }
        }
        self.shared.world.levels[crossing.level].empty_time = 0;
        let (transition, ticket) = crossing.player_transition();
        self.teleport_spectators_of(crate::game::commands::Target::Entity(from, id), from, &transition, ticket);
        self.merge_teleported_item(crossing.level, new_id);
        Some(new_id)
    }

    fn carry_across(&mut self, from: usize, passenger: i32, crossing: &Crossing, place: ([f64; 3], [f32; 2])) -> Option<Carried> {
        let Some(connection) = self.entities[from].player_connection(passenger) else {
            let seat = self.entities[from].get(passenger).map(|rider| (rider.body.position, rider.body.rotation))?;
            return self.move_entity_across(from, passenger, &crossing.for_passenger(place, seat)).map(Carried::Entity);
        };
        self.sync_vehicle_movement(connection);
        let player = self.player(connection)?;
        let seat = (player.position(), player.rotation());
        let (transition, ticket) = crossing.for_passenger(place, seat).player_transition();
        self.change_player_dimension(connection, &transition, ticket);
        Some(Carried::Player(connection))
    }

    fn remove_changed_dimension(&mut self, level: usize, id: i32) {
        if let Some(entity) = self.entities[level].member_or_limb_mut(id) {
            entity.removed = true;
        }
        self.entities[level].stop_riding(id);
        if self.is_limb(level, id) {
            return;
        }
        let leaving = self.leaving_waypoint(level, id);
        self.drop_leash(level, id, false, false);
        self.entities[level].forget(id);
        self.sync_frame(level, id);
        self.stop_tracking_entity(level, id);
        self.untrack_left_waypoint(level, id, leaving);
    }
}
