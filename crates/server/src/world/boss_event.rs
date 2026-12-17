use calcite_nbt::Tag;
use calcite_protocol::play::{self, BossBarLook};

use crate::messages::ConnectionId;

pub const DARKEN_SCREEN: u8 = 1;
pub const PLAY_BOSS_MUSIC: u8 = 2;
pub const CREATE_WORLD_FOG: u8 = 4;

pub type Outbox = Vec<(ConnectionId, Vec<u8>)>;

pub trait Viewer: Copy + PartialEq {
    fn connection(&self) -> ConnectionId;
}

impl Viewer for ConnectionId {
    fn connection(&self) -> ConnectionId {
        *self
    }
}

pub struct BossEvent {
    uuid: u128,
    name: Tag,
    progress: f32,
    color: i32,
    overlay: i32,
    properties: u8,
}

impl BossEvent {
    pub fn new(uuid: u128, name: Tag, color: i32, overlay: i32, properties: u8) -> BossEvent {
        BossEvent { uuid, name, progress: 1.0, color, overlay, properties }
    }

    pub fn uuid(&self) -> u128 {
        self.uuid
    }

    pub fn name(&self) -> &Tag {
        &self.name
    }

    pub fn progress(&self) -> f32 {
        self.progress
    }

    pub fn properties(&self) -> u8 {
        self.properties
    }

    pub fn add_packet(&self) -> Vec<u8> {
        let look = BossBarLook { name: &self.name, progress: self.progress, color: self.color, overlay: self.overlay, properties: self.properties };
        play::add_boss_bar(self.uuid, &look)
    }

    pub fn name_packet(&self) -> Vec<u8> {
        play::boss_bar_name(self.uuid, &self.name)
    }

    pub fn remove_packet(&self) -> Vec<u8> {
        play::remove_boss_bar(self.uuid)
    }

    pub fn set_progress(&mut self, progress: f32) -> Option<Vec<u8>> {
        if progress == self.progress {
            return None;
        }
        self.progress = progress;
        Some(play::boss_bar_progress(self.uuid, progress))
    }

    pub fn set_name(&mut self, name: Tag) -> Option<Vec<u8>> {
        if name == self.name {
            return None;
        }
        self.name = name;
        Some(self.name_packet())
    }

    pub fn set_color(&mut self, color: i32) -> Option<Vec<u8>> {
        if color == self.color {
            return None;
        }
        self.color = color;
        Some(play::boss_bar_style(self.uuid, self.color, self.overlay))
    }

    pub fn set_overlay(&mut self, overlay: i32) -> Option<Vec<u8>> {
        if overlay == self.overlay {
            return None;
        }
        self.overlay = overlay;
        Some(play::boss_bar_style(self.uuid, self.color, self.overlay))
    }

    pub fn set_properties(&mut self, properties: u8) -> Option<Vec<u8>> {
        if properties == self.properties {
            return None;
        }
        self.properties = properties;
        Some(play::boss_bar_properties(self.uuid, properties))
    }
}

pub struct ServerBossEvent<V> {
    event: BossEvent,
    visible: bool,
    viewers: Vec<V>,
}

impl<V: Viewer> ServerBossEvent<V> {
    pub fn new(event: BossEvent) -> ServerBossEvent<V> {
        ServerBossEvent { event, visible: true, viewers: Vec::new() }
    }

    pub fn event(&self) -> &BossEvent {
        &self.event
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn viewers(&self) -> &[V] {
        &self.viewers
    }

    fn broadcast(&self, packet: Option<Vec<u8>>, out: &mut Outbox) {
        let Some(packet) = packet else {
            return;
        };
        if !self.visible {
            return;
        }
        for viewer in &self.viewers {
            out.push((viewer.connection(), packet.clone()));
        }
    }

    pub fn set_progress(&mut self, progress: f32, out: &mut Outbox) {
        let packet = self.event.set_progress(progress);
        self.broadcast(packet, out);
    }

    pub fn set_name(&mut self, name: Tag, out: &mut Outbox) {
        let packet = self.event.set_name(name);
        self.broadcast(packet, out);
    }

    pub fn set_color(&mut self, color: i32, out: &mut Outbox) {
        let packet = self.event.set_color(color);
        self.broadcast(packet, out);
    }

    pub fn set_overlay(&mut self, overlay: i32, out: &mut Outbox) {
        let packet = self.event.set_overlay(overlay);
        self.broadcast(packet, out);
    }

    pub fn set_properties(&mut self, properties: u8, out: &mut Outbox) {
        let packet = self.event.set_properties(properties);
        self.broadcast(packet, out);
    }

    pub fn set_visible(&mut self, visible: bool, out: &mut Outbox) {
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        for viewer in &self.viewers {
            let packet = if visible { self.event.add_packet() } else { self.event.remove_packet() };
            out.push((viewer.connection(), packet));
        }
    }

    pub fn add_player(&mut self, viewer: V, out: &mut Outbox) {
        if self.viewers.contains(&viewer) {
            return;
        }
        self.viewers.push(viewer);
        if self.visible {
            out.push((viewer.connection(), self.event.add_packet()));
        }
    }

    pub fn remove_player(&mut self, viewer: V, out: &mut Outbox) {
        if self.forget_player(viewer.connection()) && self.visible {
            out.push((viewer.connection(), self.event.remove_packet()));
        }
    }

    pub fn forget_player(&mut self, connection: ConnectionId) -> bool {
        let Some(index) = self.viewers.iter().position(|viewer| viewer.connection() == connection) else {
            return false;
        };
        self.viewers.remove(index);
        true
    }

    pub fn remove_all_players(&mut self, out: &mut Outbox) {
        for viewer in self.viewers.clone() {
            self.remove_player(viewer, out);
        }
    }
}
