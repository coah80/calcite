use crate::outbox::Outbox;
use std::collections::HashMap;



use super::Entities;
use crate::game::play::{Broadcast, MapCarrier};
use crate::game::send;
use crate::game::sounds::PlacedSound;
use crate::game::tracking::Sightlines;
use crate::messages::ConnectionId;

pub type Outlets = HashMap<ConnectionId, Outbox>;

pub struct Hearer {
    pub id: ConnectionId,
    pub entity_id: i32,
    pub level: usize,
    pub position: [f64; 3],
    pub accepts_chat: bool,
}

#[derive(Clone, Copy)]
pub struct Hearing<'a> {
    pub hearers: &'a [Hearer],
    pub outlets: &'a Outlets,
}

impl Hearing<'_> {
    pub fn send_sound(&self, from: i32, sound: &PlacedSound) {
        let reach = sound.reach();
        for hearer in self.hearers {
            if hearer.entity_id == from || hearer.level != sound.level {
                continue;
            }
            let distance: f64 = sound.position.iter().zip(hearer.position).map(|(from, to)| (from - to) * (from - to)).sum();
            if distance < reach * reach
                && let Some(outlet) = self.outlets.get(&hearer.id)
            {
                send(outlet, sound.packet.clone());
            }
        }
    }
}

pub struct Rival {
    pub connection: ConnectionId,
    pub entity_id: i32,
    pub area: crate::physics::Aabb,
}

pub struct Reach<'a> {
    pub entities: &'a mut Entities,
    pub rivals: &'a [Rival],
    pub pushees: &'a [super::pushing::Pushee],
    pub sight: &'a mut Sightlines,
    pub outlets: &'a Outlets,
    pub hearers: &'a [Hearer],
    pub carriers: &'a [MapCarrier],
    pub obstacles: &'a [crate::physics::Aabb],
    pub online: &'a [u128],
    pub pickups: Option<Vec<i32>>,
}

impl Reach<'_> {
    pub fn send_to_trackers(&self, id: i32, packet: &[u8]) {
        for viewer in self.sight.trackers(id) {
            if let Some(outlet) = self.outlets.get(viewer) {
                send(outlet, packet.to_vec());
            }
        }
    }

    pub fn announce(&self, from: i32, broadcasts: impl IntoIterator<Item = Broadcast>) {
        let hearing = Hearing { hearers: self.hearers, outlets: self.outlets };
        for broadcast in broadcasts {
            match broadcast {
                Broadcast::Chat(chat) => {
                    for hearer in self.hearers.iter().filter(|hearer| hearer.entity_id != from && hearer.accepts_chat) {
                        if let Some(outlet) = self.outlets.get(&hearer.id) {
                            let _ = outlet.send(chat.command(true));
                        }
                    }
                }
                Broadcast::Sound(sound) => hearing.send_sound(from, &sound),
            }
        }
    }

    pub fn discard(&mut self, id: i32) {
        self.entities.forget(id);
        let removed = self.sight.unpairing(id);
        for viewer in self.sight.untrack(id) {
            if let Some(outlet) = self.outlets.get(&viewer) {
                for packet in &removed {
                    send(outlet, packet.clone());
                }
            }
        }
    }
}
