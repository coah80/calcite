use calcite_plugins::{MapCursor, MapPacket, Maps};
use calcite_protocol::play::{ColorPatch, WireDecoration, map_item_data};

use super::super::send;
use super::Game;
use crate::world::maps::{CarrierKey, MapData, MapDecoration};

const PIXELS: usize = 128 * 128;

fn decoration(cursor: MapCursor) -> MapDecoration {
    MapDecoration {
        kind: cursor.kind,
        x: cursor.x,
        y: cursor.y,
        rotation: cursor.rotation,
        name: cursor
            .name
            .map(|name| calcite_protocol::Component::Tag(calcite_plugins::message_tag(&name))),
    }
}

impl Game {
    fn carrier_of(&self, uuid: u128) -> Option<CarrierKey> {
        self.in_game()
            .find(|(_, player)| player.profile.id == uuid)
            .map(|(_, player)| player.carrier_key())
    }
}

impl Maps for Game {
    fn map_colors(&self, id: i32) -> Option<Vec<u8>> {
        self.shared
            .world
            .maps
            .lock()
            .get(id)
            .map(|map| map.colors().to_vec())
    }

    fn set_map_colors(&mut self, id: i32, colors: &[u8]) -> bool {
        if colors.len() != PIXELS {
            return false;
        }
        let mut maps = self.shared.world.maps.lock();
        let Some(map) = maps.get(id) else {
            return false;
        };
        map.replace_colors(colors);
        true
    }

    fn map_cursors(&self, id: i32) -> Vec<MapCursor> {
        let mut maps = self.shared.world.maps.lock();
        let Some(map) = maps.get(id) else {
            return Vec::new();
        };
        map.decoration_list()
            .map(|d| MapCursor {
                kind: d.kind,
                x: d.x,
                y: d.y,
                rotation: d.rotation,
                name: d
                    .name
                    .as_ref()
                    .map(|name| calcite_plugins::Message::from_tag(&name.to_nbt())),
            })
            .collect()
    }

    fn map_viewers(&self, id: i32) -> Vec<u128> {
        let holders: Vec<CarrierKey> = match self.shared.world.maps.lock().get(id) {
            Some(map) => map.holders().collect(),
            None => return Vec::new(),
        };
        self.in_game()
            .filter(|(_, player)| holders.contains(&player.carrier_key()))
            .map(|(_, player)| player.profile.id)
            .collect()
    }

    fn render_map(&mut self, id: i32, viewer: u128, colors: &[u8], cursors: Vec<MapCursor>) -> bool {
        if colors.len() != PIXELS {
            return false;
        }
        let Some(key) = self.carrier_of(viewer) else {
            return false;
        };
        let cursors = cursors.into_iter().map(decoration).collect();
        self.shared
            .world
            .maps
            .lock()
            .get(id)
            .is_some_and(|map| map.render_for(key, colors, cursors))
    }

    fn send_map_patch(&mut self, viewer: u128, packet: MapPacket) -> bool {
        let Some(peer) = self
            .player_by_uuid(viewer)
            .and_then(|connection| self.peers.get(&connection))
        else {
            return false;
        };
        let Some(bytes) = encode(packet) else { return false };
        send(&peer.commands, bytes);
        true
    }

    fn last_map_id(&self) -> i32 {
        self.shared.world.maps.lock().last_id()
    }

    fn set_last_map_id(&mut self, id: i32) {
        self.shared.world.maps.lock().set_last_id(id);
    }

    fn insert_map(
        &mut self,
        world: usize,
        id: i32,
        origin: [f64; 2],
        scale: i8,
        tracking: [bool; 2],
    ) -> bool {
        let Some(level) = self.shared.world.levels.get(world) else {
            return false;
        };
        if !origin.iter().all(|n| n.is_finite() && n.abs() <= 30_000_000.) {
            return false;
        }
        let map = MapData::create_fresh(
            origin[0],
            origin[1],
            scale.clamp(0, 4),
            tracking[0],
            tracking[1],
            &level.name,
        );
        let mut maps = self.shared.world.maps.lock();
        maps.insert(id, map);
        true
    }
}

pub(super) fn encode(packet: MapPacket) -> Option<Vec<u8>> {
    let decorations: Option<Vec<_>> = packet
        .cursors
        .map(|list| list.into_iter().map(decoration).collect());
    let wire: Option<Vec<WireDecoration>> = decorations
        .as_ref()
        .map(|list| list.iter().map(MapDecoration::wire).collect());
    let patch = if let Some(p) = &packet.patch {
        if p.width == 0
            || p.height == 0
            || p.x.saturating_add(p.width) > 128
            || p.y.saturating_add(p.height) > 128
            || p.colors.len() != usize::from(p.width) * usize::from(p.height)
        {
            return None;
        }
        Some(ColorPatch {
            start_x: p.x,
            start_y: p.y,
            width: p.width,
            height: p.height,
            colors: &p.colors,
        })
    } else {
        None
    };
    Some(map_item_data(
        packet.id,
        packet.scale,
        packet.locked,
        wire.as_deref(),
        patch.as_ref(),
    ))
}
