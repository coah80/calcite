use calcite_data::{GameEvent, entity_type_id};
use calcite_items::ItemStack;

use super::listening::{EntityListener, listener_position};
use super::{Entities, create_entity, mob};
use crate::game::play::Scores;
use crate::game::{Game, Listener};
use crate::world::game_events::{Posted, containing};

const ALLAY: &str = "minecraft:allay";
const JUKEBOX_PLAY: &str = "minecraft:jukebox_play";
const JUKEBOX_STOP_PLAY: &str = "minecraft:jukebox_stop_play";

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|axis| i64::from(a[axis] - b[axis]).pow(2)).sum()
}

fn in_range(store: &Entities, (x0, y0, z0): (i32, i32, i32), (x1, y1, z1): (i32, i32, i32), level: &crate::world::Level) -> Vec<(i32, EntityListener)> {
    let mut found = Vec::new();
    for x in x0..=x1 {
        for z in z0..=z1 {
            if !level.has_chunk(x, z) {
                continue;
            }
            for y in y0..=y1 {
                found.extend_from_slice(store.listening().in_section(x, y, z));
            }
        }
    }
    found
}

impl Game {
    pub(in crate::game) fn post_to_entities(&mut self, level: usize, posted: &Posted) {
        let heard = self.post_to_entity_listeners(level, posted);
        if heard || posted.heard {
            self.debug_game_event(level, posted);
        }
    }

    fn post_to_entity_listeners(&mut self, level: usize, posted: &Posted) -> bool {
        if self.entities[level].listening().is_empty() {
            return false;
        }
        let radius = posted.event.notification_radius();
        let center = containing(posted.position);
        let low = center.map(|axis| (axis - radius) >> 4);
        let high = center.map(|axis| (axis + radius) >> 4);
        let listeners = in_range(&self.entities[level], (low[0], low[1], low[2]), (high[0], high[1], high[2]), &self.shared.world.levels[level]);
        let mut heard = false;
        for (id, listener) in listeners {
            let Some(entity) = self.entities[level].get(id).filter(|entity| !entity.removed) else {
                continue;
            };
            let reach = listener.radius();
            if dist_sqr(containing(listener_position(entity)), center) > i64::from(reach * reach) {
                continue;
            }
            heard = true;
            self.deliver(level, id, listener, posted);
        }
        heard
    }

    pub(in crate::game) fn deliver_posted(&mut self, level: usize) {
        for posted in self.shared.world.levels[level].take_posted() {
            self.post_to_entities(level, &posted);
        }
    }

    fn deliver(&mut self, level: usize, id: i32, listener: EntityListener, posted: &Posted) {
        if listener == EntityListener::WardenVibration {
            return self.warden_heard(level, id, posted);
        }
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        match listener {
            EntityListener::AllayVibration => mob::allay_hear_vibration(entity, &self.shared.world.levels[level], posted),
            EntityListener::WardenVibration => {}
            EntityListener::AllayJukebox => {
                let jukebox = containing(posted.position);
                if posted.event == GameEvent::named(JUKEBOX_PLAY) {
                    mob::set_jukebox_playing(entity, jukebox, true);
                } else if posted.event == GameEvent::named(JUKEBOX_STOP_PLAY) {
                    mob::set_jukebox_playing(entity, jukebox, false);
                }
            }
        }
    }

    pub(super) fn duplicate_allay(&mut self, level: usize, position: [f64; 3]) {
        let id = self.shared.next_entity_id();
        let Some(mut allay) = entity_type_id(ALLAY).and_then(|kind| create_entity(kind, id)) else {
            return;
        };
        allay.snap_to(position);
        mob::duplicated(&mut allay);
        self.spawn_with_reason(level, allay, "DUPLICATION");
    }

    pub(super) fn allay_dropped_item(&mut self, player: u128, pos: [i32; 3], stack: &ItemStack) {
        let Some(origin) = self.player_by_profile(player) else {
            return;
        };
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(listener) = &mut peer.listener
        {
            let scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            listener.allay_dropped_item(pos, stack, &peer.commands, (&self.shared, scores.board));
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
    }
}
