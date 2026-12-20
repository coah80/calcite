use crate::outbox::Outbox;
use std::cell::RefCell;

use calcite_protocol::play;
use calcite_random::{LegacyRandom, RandomSource};


use super::advancements::Broadcast;
use super::scores::Scores;
use super::{PlayListener, SPECTATOR};
use crate::game::entities::arrow::{self, ArrowKind, Pickup};
use crate::game::entities::{Behavior, Reach};
use crate::game::{Game, send};
use crate::messages::ConnectionId;
use crate::game::shared::Shared;
use crate::game::sounds::{LEVEL_UP, LEVEL_UP_PITCH, PlacedSound, sound_packet};

const PICKED_UP: &str = "minecraft:picked_up";
const PICKUP_REACH: [f64; 3] = [1.0, 0.5, 1.0];
const VEHICLE_PICKUP_REACH: [f64; 3] = [1.0, 0.0, 1.0];
const TAKE_XP_DELAY: i32 = 2;

pub struct Toucher<'a, 'b> {
    pub commands: &'a Outbox,
    pub shared: &'a Shared,
    pub scores: &'a mut Scores<'b>,
    pub announcements: &'a mut Vec<Broadcast>,
}

fn discard_taken(id: i32, reach: &mut Reach, toucher: &mut Toucher) {
    let holder = reach.entities.get(id).map(|entity| entity.uuid);
    reach.discard(id);
    let Some(uuid) = holder else {
        return;
    };
    let mut packets = Vec::new();
    toucher.scores.board.entity_removed(uuid, &mut packets);
    for packet in &packets {
        send(toucher.commands, packet.clone());
    }
    toucher.scores.to_others.extend(packets);
}

impl Game {
    pub(in crate::game) fn allow_player_pickup(&mut self, id: ConnectionId, level: usize, target: i32) -> bool {
        let Some(player) = self.player(id).filter(|p| p.level == level && p.is_alive() && p.game_mode != SPECTATOR) else { return false };
        let Some(entity) = self.entities[level].get(target).filter(|e| !e.removed) else { return false };
        let uuid = player.uuid();
        let allowed = match &entity.behavior {
            Behavior::Item(item) => {
                let remaining = if player.has_infinite_materials() { 0 } else { player.inventory.pickup_remaining(&item.stack) };
                if remaining >= item.stack.count { return false; }
                let item = entity.uuid;
                !self.with_plugins(|vm, game| vm.cancel_pickup(game, uuid, true, item, remaining, None))
            }
            Behavior::Arrow(state) => {
                if !player.has_infinite_materials() && player.inventory.pickup_remaining(&state.item) != 0 { return false; }
                let arrow = entity.uuid;
                let Some(drop) = crate::game::block_drops::item_entity(&self.shared, entity.body.position, None, state.item.clone(), 0) else { return false };
                let item = drop.uuid;
                let Some(handle) = self.admit_entity(level, drop, None) else { return false };
                let cancel = self.with_plugins(|vm, game| vm.cancel_pickup(game, uuid, true, item, 0, Some(arrow)));
                calcite_plugins::Worlds::finish_spawn(self, level, handle, item, false);
                !cancel
            }
            _ => false,
        };
        allowed && self.player(id).is_some_and(|p| p.level == level && p.is_alive() && p.game_mode != SPECTATOR)
    }
}

impl PlayListener {
    pub(in crate::game) fn resume_pickup(&mut self, id: i32, commands: &Outbox, shared: &Shared, scores: &mut Scores, announcements: &mut Vec<Broadcast>, reach: &mut Reach) {
        let mut toucher = Toucher { commands, shared, scores, announcements };
        match reach.entities.get(id).filter(|e| !e.removed).map(|e| &e.behavior) {
            Some(Behavior::Item(_)) => self.touch_item(id, reach, &mut toucher),
            Some(Behavior::Arrow(_)) => self.touch_arrow(id, reach, &mut toucher),
            _ => {}
        }
    }

    pub(in crate::game) fn place_for_touch(&mut self, position: [f64; 3]) -> [f64; 3] {
        self.movement.body.put_quietly(position)
    }

    pub(super) fn touch_nearby(&mut self, reach: &mut Reach, toucher: &mut Toucher) {
        if self.timers.take_xp_delay > 0 {
            self.timers.take_xp_delay -= 1;
        }
        if !self.is_alive() || self.game_mode == SPECTATOR {
            return;
        }
        let own = self.bounding_box(toucher.shared);
        let vehicle = self.vehicle.and_then(|vehicle| reach.entities.get(vehicle)).filter(|vehicle| !vehicle.removed);
        let area = match vehicle {
            Some(vehicle) => own.minmax(&vehicle.bounding_box()).inflate(VEHICLE_PICKUP_REACH),
            None => own.inflate(PICKUP_REACH),
        };
        let mut orbs = Vec::new();
        for id in reach.entities.search(&area) {
            match reach.entities.get(id).map(|entity| (&entity.behavior, entity.removed)) {
                Some((Behavior::Orb(_), _)) => orbs.push(id),
                Some((Behavior::Item(_), false)) if self.can_pick_up_items => self.touch_item(id, reach, toucher),
                Some((Behavior::Arrow(_), false)) if self.can_pick_up_items => self.touch_arrow(id, reach, toucher),
                Some((Behavior::Mob(_), false)) if reach.entities.get(id).is_some_and(crate::game::entities::mob::is_pufferfish) => {
                    self.signal(super::sight::Signal::PufferTouch(id, self.movement.body.position));
                }
                Some((Behavior::Mob(_), false)) if reach.entities.get(id).is_some_and(crate::game::entities::mob::sulfur_swallowed) => {
                    self.signal(super::sight::Signal::SulfurPush(id, self.movement.body.position));
                }
                Some((Behavior::Mob(_), false)) if reach.entities.get(id).is_some_and(crate::game::entities::mob::cube_deals_damage) => {
                    self.signal(super::sight::Signal::CubeTouch(id, self.movement.body.position));
                }
                _ => {}
            }
        }
        if !orbs.is_empty() {
            let chosen = orbs[self.random().next_int_bounded(orbs.len() as i32) as usize];
            self.touch_orb(chosen, reach, toucher);
        }
    }

    fn touch_item(&mut self, id: i32, reach: &mut Reach, toucher: &mut Toucher) {
        let Some(entity) = reach.entities.get_mut(id) else {
            return;
        };
        let Behavior::Item(item) = &mut entity.behavior else {
            return;
        };
        if item.pickup_delay != 0 || item.target.is_some_and(|target| target != self.profile.id) {
            return;
        }
        if let Some(pending) = &mut reach.pickups {
            pending.push(id);
            return;
        }
        let original = item.stack.count;
        let kind = item.stack.item;
        let thrower = item.thrower;
        let whole = item.stack.clone();
        self.add_item(&mut item.stack);
        let taken = original - item.stack.count;
        if taken <= 0 { return; }
        let emptied = item.stack.is_empty();
        if !emptied {
            item.shrunk_in_place(&mut entity.data);
        }
        let left = if emptied { whole } else { item.stack.clone() };
        reach.send_to_trackers(id, &play::take_item_entity(id, self.entity_id, taken));
        self.broadcast_inventory(toucher.commands, toucher.shared, toucher.scores.board, toucher.announcements);
        reach.announce(self.entity_id, toucher.announcements.drain(..));
        if emptied {
            discard_taken(id, reach, toucher);
        }
        self.award_named_stat(PICKED_UP, super::item_name(kind), taken, toucher.commands, toucher.scores);
        if let Some(thrower) = thrower {
            self.signal(super::sight::Signal::ThrownPickup(Box::new((left, thrower))));
        }
    }

    fn touch_arrow(&mut self, id: i32, reach: &mut Reach, toucher: &mut Toucher) {
        let Some(entity) = reach.entities.get(id) else {
            return;
        };
        let Behavior::Arrow(state) = &entity.behavior else {
            return;
        };
        let trident = state.kind == ArrowKind::Trident;
        let owned = state.owner == Some(self.uuid());
        let owner_found = state.owner.is_some_and(|owner| reach.online.contains(&owner) || reach.entities.entity_with_uuid(owner).is_some());
        if trident && !(owned || !owner_found) {
            return;
        }
        if !(arrow::in_ground(&entity.data) || entity.no_physics) || state.shake > 0 {
            return;
        }
        let creative = matches!(state.pickup, Pickup::CreativeOnly) && self.has_infinite_materials();
        if !(creative || matches!(state.pickup, Pickup::Allowed) || (trident && entity.no_physics && owned)) { return; }
        if let Some(pending) = &mut reach.pickups {
            pending.push(id);
            return;
        }
        if !creative && !self.add_item(&mut state.item.clone()) { return; }
        reach.send_to_trackers(id, &play::take_item_entity(id, self.entity_id, 1));
        self.broadcast_inventory(toucher.commands, toucher.shared, toucher.scores.board, toucher.announcements);
        discard_taken(id, reach, toucher);
    }

    fn touch_orb(&mut self, id: i32, reach: &mut Reach, toucher: &mut Toucher) {
        if self.timers.take_xp_delay != 0 {
            return;
        }
        let Some(entity) = reach.entities.get(id) else {
            return;
        };
        let (Behavior::Orb(orb), false) = (&entity.behavior, entity.removed) else {
            return;
        };
        let value = orb.value;
        self.timers.take_xp_delay = TAKE_XP_DELAY;
        reach.send_to_trackers(id, &play::take_item_entity(id, self.entity_id, 1));
        self.broadcast_inventory(toucher.commands, toucher.shared, toucher.scores.board, toucher.announcements);
        let remaining = self.repair_with_experience(value, toucher.shared);
        if remaining > 0
            && let Some(volume) = self.give_experience_points(remaining)
        {
            self.level_up_sound(toucher, volume);
        }
        let Some(Behavior::Orb(orb)) = reach.entities.get_mut(id).map(|entity| &mut entity.behavior) else {
            return;
        };
        orb.count -= 1;
        if orb.count == 0 {
            discard_taken(id, reach, toucher);
        }
    }

    fn level_up_sound(&self, toucher: &mut Toucher, volume: f32) {
        let seeds: &RefCell<LegacyRandom> = &toucher.shared.world.levels[self.level].sound_seeds;
        let seed = seeds.borrow_mut().next_long();
        let position = self.movement.body.position;
        let packet = sound_packet(&LEVEL_UP, position, volume, LEVEL_UP_PITCH, seed);
        send(toucher.commands, packet.clone());
        toucher.announcements.push(Broadcast::Sound(PlacedSound {
            range: None,
            level: self.level,
            position,
            volume,
            packet,
        }));
    }
}
