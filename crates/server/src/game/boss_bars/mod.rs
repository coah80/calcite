mod save;
mod plugins;

pub use save::BOSS_BARS_FILE;

use calcite_math::JavaFloat;
use std::borrow::Borrow;

use calcite_java::{JavaHash, JavaHashMap, JavaHashSet, identifier_hash, uuid_hash};

use super::component::{Component, HoverEvent, Style, TextColor, encode};
use crate::messages::ConnectionId;
use crate::world::boss_event::{self, BossEvent, ServerBossEvent};

const DEFAULT_MAX: i32 = 100;
const WHITE: usize = 6;
pub const COLORS: [(&str, &str); 7] = [
    ("pink", "red"),
    ("blue", "blue"),
    ("red", "dark_red"),
    ("green", "green"),
    ("yellow", "yellow"),
    ("purple", "dark_blue"),
    ("white", "white"),
];
pub const OVERLAYS: [&str; 5] = ["progress", "notched_6", "notched_10", "notched_12", "notched_20"];

pub use crate::world::boss_event::Outbox;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Viewer {
    pub connection: ConnectionId,
    pub uuid: u128,
}

impl boss_event::Viewer for Viewer {
    fn connection(&self) -> ConnectionId {
        self.connection
    }
}

#[derive(PartialEq, Eq)]
struct BarId(String);

impl JavaHash for BarId {
    fn java_hash(&self) -> i32 {
        identifier_hash(&self.0)
    }
}

impl Borrow<str> for BarId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PlayerUuid(u128);

impl JavaHash for PlayerUuid {
    fn java_hash(&self) -> i32 {
        uuid_hash(self.0)
    }
}

pub struct BossBar {
    id: String,
    event: ServerBossEvent<Viewer>,
    name: Component,
    color: usize,
    overlay: usize,
    value: i32,
    max: i32,
    players: JavaHashSet<PlayerUuid>,
    dirty: bool,
}

impl BossBar {
    fn new(id: &str, name: Component, uuid: u128) -> BossBar {
        let mut event = ServerBossEvent::new(BossEvent::new(uuid, encode(&name), WHITE as i32, 0, 0));
        event.set_progress(0.0, &mut Outbox::new());
        BossBar { id: id.to_owned(), event, name, color: WHITE, overlay: 0, value: 0, max: DEFAULT_MAX, players: JavaHashSet::default(), dirty: false }
    }

    pub fn name(&self) -> &Component {
        &self.name
    }

    pub fn value(&self) -> i32 {
        self.value
    }

    pub fn max(&self) -> i32 {
        self.max
    }

    pub fn visible(&self) -> bool {
        self.event.visible()
    }

    pub fn color(&self) -> usize {
        self.color
    }

    pub fn overlay(&self) -> usize {
        self.overlay
    }

    pub fn viewers(&self) -> &[Viewer] {
        self.event.viewers()
    }

    pub fn display_name(&self) -> Component {
        let style = Style {
            color: Some(TextColor::Named(COLORS[self.color].1)),
            hover_event: Some(Box::new(HoverEvent::Text(Component::literal(self.id.clone())))),
            insertion: Some(self.id.clone()),
            ..Style::default()
        };
        self.name.clone().in_square_brackets().with_style(&style)
    }

    pub fn set_value(&mut self, value: i32, out: &mut Outbox) {
        self.value = value;
        self.event.set_progress(fraction(self.value, self.max), out);
        self.dirty = true;
    }

    pub fn set_max(&mut self, max: i32, out: &mut Outbox) {
        self.max = max;
        self.event.set_progress(fraction(self.value, self.max), out);
        self.dirty = true;
    }

    pub fn set_color(&mut self, color: usize, out: &mut Outbox) {
        self.dirty |= color != self.color;
        self.color = color;
        self.event.set_color(color as i32, out);
    }

    pub fn set_overlay(&mut self, overlay: usize, out: &mut Outbox) {
        self.dirty |= overlay != self.overlay;
        self.overlay = overlay;
        self.event.set_overlay(overlay as i32, out);
    }

    pub fn set_name(&mut self, name: Component, out: &mut Outbox) {
        if name != self.name {
            self.event.set_name(encode(&name), out);
            self.name = name;
            self.dirty = true;
        }
    }

    pub fn set_visible(&mut self, visible: bool, out: &mut Outbox) {
        self.dirty |= visible != self.visible();
        self.event.set_visible(visible, out);
    }

    fn show_to(&mut self, viewer: Viewer, out: &mut Outbox) {
        self.event.add_player(viewer, out);
    }

    fn hide_from(&mut self, connection: ConnectionId) {
        self.event.forget_player(connection);
    }

    fn add_player(&mut self, viewer: Viewer, out: &mut Outbox) {
        self.show_to(viewer, out);
        self.dirty |= self.players.insert(PlayerUuid(viewer.uuid));
    }

    fn remove_player(&mut self, viewer: Viewer, out: &mut Outbox) {
        self.event.remove_player(viewer, out);
        self.dirty |= self.players.remove(&PlayerUuid(viewer.uuid));
    }

    pub fn remove_all_players(&mut self, out: &mut Outbox) {
        self.event.remove_all_players(out);
        self.dirty |= !self.players.is_empty();
        self.players.clear();
    }

    pub fn set_players(&mut self, targets: &[Viewer], out: &mut Outbox) -> bool {
        let to_remove: Vec<u128> = self
            .players
            .iter()
            .map(|player| player.0)
            .filter(|uuid| !targets.iter().any(|target| target.uuid == *uuid))
            .collect();
        let mut to_add: Vec<Viewer> = Vec::new();
        for target in targets {
            if !self.players.contains(&PlayerUuid(target.uuid)) && !to_add.contains(target) {
                to_add.push(*target);
            }
        }
        for uuid in &to_remove {
            if let Some(viewer) = self.event.viewers().iter().find(|viewer| viewer.uuid == *uuid).copied() {
                self.remove_player(viewer, out);
            }
            self.players.remove(&PlayerUuid(*uuid));
        }
        for viewer in &to_add {
            self.add_player(*viewer, out);
        }
        let changed = !to_remove.is_empty() || !to_add.is_empty();
        self.dirty |= changed;
        changed
    }
}

fn fraction(value: i32, max: i32) -> f32 {
    (value as f32 / max as f32).java_clamp(0.0, 1.0)
}

#[derive(Default)]
pub struct BossBars {
    bars: JavaHashMap<BarId, BossBar>,
    temporary: std::collections::HashMap<usize,(usize,BossBar)>,
    dirty: bool,
}

impl BossBars {
    pub fn get(&self, id: &str) -> Option<&BossBar> {
        self.bars.get(id)
    }

    pub fn change<T>(&mut self, id: &str, change: impl FnOnce(&mut BossBar) -> T) -> Option<T> {
        let bar = self.bars.get_mut(id)?;
        Some(change(bar))
    }

    pub fn bars(&self) -> impl Iterator<Item = &BossBar> {
        self.bars.values()
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.bars.iter().map(|(id, _)| id.0.as_str())
    }

    pub fn count(&self) -> usize {
        self.bars.len()
    }

    pub fn create(&mut self, id: &str, name: Component, uuid: u128) {
        self.bars.insert(BarId(id.to_owned()), BossBar::new(id, name, uuid));
        self.dirty = true;
    }

    pub fn remove(&mut self, id: &str, out: &mut Outbox) {
        if let Some(mut bar) = self.bars.remove(id) {
            bar.remove_all_players(out);
            self.dirty = true;
        }
    }

    pub fn player_joined(&mut self, viewer: Viewer, out: &mut Outbox) {
        for bar in self.bars.values_mut() {
            if bar.players.contains(&PlayerUuid(viewer.uuid)) {
                bar.show_to(viewer, out);
            }
        }
    }

    pub fn player_left(&mut self, connection: ConnectionId) {
        for (_,bar) in self.temporary.values_mut() {
            bar.hide_from(connection);
        }
        for bar in self.bars.values_mut() {
            bar.hide_from(connection);
        }
    }

    fn take_dirty(&mut self) -> bool {
        let mut dirty = std::mem::take(&mut self.dirty);
        for bar in self.bars.values_mut() {
            dirty |= std::mem::take(&mut bar.dirty);
        }
        dirty
    }
}
