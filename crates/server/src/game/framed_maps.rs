use calcite_items::ItemStack;

use super::entities::hanging::{self, frame};
use super::play::{MapCarrier, static_decorations};
use super::{Game, send};
use crate::messages::ConnectionId;
use crate::world::maps::{CarriedBy, is_map, map_id};

const FRAME_MAP_INTERVAL: i32 = 10;
const TRACKED_LIMIT: i32 = 256;

impl Game {
    pub(in crate::game) fn removed_from_frame(&mut self, map: i32, pos: [i32; 3], entity: i32) {
        if let Some(map) = self.shared.world.maps.lock().get(map) {
            map.removed_from_frame(pos, entity);
        }
    }

    pub(in crate::game) fn map_over_tracking_limit(&mut self, stack: &ItemStack) -> bool {
        let mut maps = self.shared.world.maps.lock();
        map_id(stack).and_then(|id| maps.get(id)).is_some_and(|map| map.is_tracked_count_over_limit(TRACKED_LIMIT))
    }

    pub(in crate::game) fn tick_framed_map(&mut self, level: usize, entity: i32, tick_count: i32) {
        if tick_count % FRAME_MAP_INTERVAL != 0 && !self.plugins.as_ref().is_some_and(|p| p.has_map_renderers()) {
            return;
        }
        let Some(framed) = self.entities[level].get(entity).and_then(frame::framed_map) else {
            return;
        };
        if !is_map(framed.stack) {
            return;
        }
        let (item, id, map_frame) = (framed.stack.item, framed.map_id, framed.frame);
        let render = self.plugins.as_ref().is_some_and(|plugins| plugins.renders_map(id));
        if !render && tick_count % FRAME_MAP_INTERVAL != 0 { return; }
        let decorations = static_decorations(framed.stack);
        let players = if render { self.sights[level].trackers(entity).to_vec() } else { self.level_players(level) };
        if players.is_empty() { return; }
        let carriers: Vec<(ConnectionId, MapCarrier)> = self.in_game().map(|(id, player)| (id, player.map_carrier())).collect();
        for player in &players {
            let Some((_, carrier)) = carriers.iter().find(|(connection, _)| connection == player) else {
                continue;
            };
            let levels = &self.shared.world.levels;
            let game_time = levels[level].game_time();
            let others = |key| carriers.iter().find(|(_, carrier)| carrier.key() == key).map(|(_, carrier)| carrier.carrier(item, id, levels));
            let mut maps = self.shared.world.maps.lock();
            let Some(map) = maps.get(id) else { return };
            map.tick_carried_by(CarriedBy {
                ticking: &carrier.carrier(item, id, levels),
                others: &others,
                game_time,
                static_decorations: &decorations,
                frame: Some(map_frame),
            });
            if render && let Some(viewer) = self.player(*player).map(|p| p.profile.id) {
                drop(maps);
                self.with_plugins(|plugins, game| plugins.render_map_views(game, id, viewer));
                maps = self.shared.world.maps.lock();
            }
            if let Some(packet) = maps.get(id).and_then(|map| map.update_packet(id, carrier.key()))
                && let Some(peer) = self.peers.get(player)
            {
                send(&peer.commands, packet);
            }
        }
    }

    pub(in crate::game) fn kill_hanging(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let position = entity.body.position;
        let mut effects = hanging::on_killed(entity);
        effects.push(super::entities::game_event(entity, super::entities::ENTITY_DIE));
        self.apply_entity_effects(level, id, position, effects);
    }

    pub(in crate::game) fn reload_frame(&mut self, level: usize, id: i32, previous: Option<ItemStack>) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let position = entity.body.position;
        let effects: Vec<_> = previous.and_then(|previous| frame::reloaded(entity, &previous)).into_iter().collect();
        self.apply_entity_effects(level, id, position, effects);
    }
}
