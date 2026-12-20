use calcite_data::entity_type_id;
use calcite_java::uuid::uuid_to_string;

use super::create_entity;
use super::entity::{Behavior, Entity};
use super::tick::Effect;
use super::resize::fudge_position_after_size_change;
use super::riding::mount;
use super::mob::{self, Conversion};
use crate::game::Game;
use crate::game::mounting::Mount;
use crate::game::scoreboard::Packets;
use crate::messages::ConnectionId;

pub(super) struct Converting {
    pub to: Entity,
    pub after: Vec<Effect>,
    rider: Option<ConnectionId>,
}

impl Game {
    pub(super) fn pass_team(&mut self, team: &str, parent: &str, child: u128, packets: &mut Packets) {
        self.scoreboard.add_to_team(&uuid_to_string(child), team, packets);
        if self.scoreboard.team_of(parent).is_some_and(|current| current.name == team) {
            self.scoreboard.remove_from_team(parent, packets);
        }
    }

    fn reseat(&mut self, level: usize, rider: i32, from: i32, to: &mut Entity) {
        self.dismount_entity(level, rider, from);
        let Some(mut passenger) = self.entities[level].take(rider) else {
            return;
        };
        passenger.boarding_cooldown = 0;
        mount(&mut passenger, to);
        let uuid = passenger.uuid;
        self.entities[level].restore(passenger);
        self.post_riding_event(level, uuid, true, from);
    }

    fn carry_bonds(&mut self, level: usize, id: i32, to: &mut Entity) -> Option<ConnectionId> {
        let from = self.entities[level].get(id)?;
        let (rider, vehicle, uuid) = (from.passengers.first().copied(), from.vehicle, from.uuid);
        let leash = from.leash.filter(|leash| leash.holder().is_some());
        let player = rider.and_then(|rider| self.entities[level].player_connection(rider));
        match (rider, player) {
            (_, Some(connection)) => self.stop_player_riding(connection),
            (Some(rider), None) => self.reseat(level, rider, id, to),
            (None, None) => {}
        }
        if let Some(vehicle) = vehicle {
            self.dismount_entity(level, id, vehicle);
            if let Some(carrier) = self.entities[level].get_mut(vehicle) {
                mount(to, carrier);
            }
            self.ghast_riders_changed(level, vehicle, None);
        }
        if leash.is_some() {
            to.leash = leash;
        }
        let holder = uuid_to_string(uuid);
        if let Some(team) = self.scoreboard.team_of(&holder).map(|team| team.name.clone()) {
            let mut packets = Vec::new();
            self.pass_team(&team, &holder, to.uuid, &mut packets);
            self.scoreboard_packets(packets);
        }
        player
    }

    pub(super) fn end_conversion(&mut self, level: usize, id: i32, converting: Converting) {
        let reason = match converting.to.definition().name {
            "minecraft:zombie_villager" => "INFECTION",
            "minecraft:villager" => "CURED",
            "minecraft:drowned" => "DROWNED",
            "minecraft:stray" => "FROZEN",
            "minecraft:zombified_piglin" | "minecraft:zoglin" => "PIGLIN_ZOMBIFIED",
            "minecraft:frog" => "METAMORPHOSIS",
            _ => "DEFAULT",
        };
        let Some(converted) = self.admit_entity(level, converting.to, Some(reason)) else { return };
        if let Some(connection) = converting.rider {
            self.start_player_riding(connection, converted, Mount::Use);
        }
        self.start_admitted(level, converted, None);
        self.discard_entity(level, id);
    }

    pub(super) fn begin_conversion(&mut self, level: usize, id: i32, kind: &str, keep: bool) -> Option<Converting> {
        let mut from = self.entities[level].take(id)?;
        if from.removed {
            self.entities[level].restore(from);
            return None;
        }
        let kind = entity_type_id(kind).unwrap_or_else(|| panic!("{kind} is a vanilla entity"));
        let Some(mut to) = create_entity(kind, self.shared.next_entity_id()) else {
            self.entities[level].restore(from);
            return None;
        };
        let after = mob::convert(&mut from, &mut to, keep);
        self.entities[level].restore(from);
        let rider = self.carry_bonds(level, id, &mut to);
        Some(Converting { to, after, rider })
    }

    pub(super) fn convert_mob(&mut self, level: usize, id: i32, position: [f64; 3], conversion: Conversion) {
        let Some(mut converting) = self.begin_conversion(level, id, conversion.kind, conversion.keep) else {
            return;
        };
        let mut after = std::mem::take(&mut converting.after);
        let to = &mut converting.to;
        if conversion.finalized {
            mob::finalize_spawn(to, &mut self.shared.world, level, mob::SpawnReason::Conversion, &mut mob::NoHost);
            if let Behavior::Mob(mob) = &mut to.behavior {
                mob.persistence_required = true;
            }
        } else {
            mob::settle_zombie_conversion(to, &self.shared.world, level);
        }
        if let Some(previous) = conversion.grown_from {
            fudge_position_after_size_change(&self.shared.world.levels[level], to, previous);
        }
        after.extend(conversion.after);
        self.apply_entity_effects(level, id, position, after);
        self.end_conversion(level, id, converting);
    }
}
