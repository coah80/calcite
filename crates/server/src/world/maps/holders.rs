use calcite_protocol::play::{ColorPatch, map_item_data};

use super::data::{MAP_SIZE, MapData};
use super::decorations::{MapDecoration, Placement};
use super::frames::MapFrame;
use super::kinds::DecorationKinds;

const DECORATION_INTERVAL: i32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CarrierKey {
    pub entity_id: i32,
    pub life: u32,
}

pub struct HoldingPlayer {
    pub key: CarrierKey,
    name: String,
    dirty_data: bool,
    min_dirty: [i32; 2],
    max_dirty: [i32; 2],
    dirty_decorations: bool,
    tick: i32,
    pub step: i32,
    last_frame_tick: Option<i64>,
    rendered: Option<Box<[u8]>>,
    cursors: Option<Vec<MapDecoration>>,
}

#[derive(Clone, Copy)]
pub struct Carrier<'a> {
    pub key: CarrierKey,
    pub name: &'a str,
    pub dimension: &'a str,
    pub x: f64,
    pub z: f64,
    pub y_rot: f32,
    pub holds_map: bool,
    pub hidden: bool,
    pub removed: bool,
}

pub struct StaticDecoration {
    pub key: String,
    pub kind: u32,
    pub x: f64,
    pub z: f64,
    pub rotation: f32,
}

pub struct CarriedBy<'a, 'b> {
    pub ticking: &'a Carrier<'b>,
    pub others: &'a dyn Fn(CarrierKey) -> Option<Carrier<'b>>,
    pub game_time: i64,
    pub static_decorations: &'a [StaticDecoration],
    pub frame: Option<MapFrame>,
}

impl HoldingPlayer {
    fn new(key: CarrierKey, name: &str) -> HoldingPlayer {
        HoldingPlayer {
            key,
            name: name.to_owned(),
            dirty_data: true,
            min_dirty: [0, 0],
            max_dirty: [MAP_SIZE - 1, MAP_SIZE - 1],
            dirty_decorations: true,
            tick: 0,
            step: 0,
            last_frame_tick: None,
            rendered: None,
            cursors: None,
        }
    }

    pub(super) fn mark_colors_dirty(&mut self, x: i32, y: i32) {
        if self.rendered.is_none() {
            self.include_pixel(x, y);
        }
    }

    fn include_pixel(&mut self, x: i32, y: i32) {
        if self.dirty_data {
            self.min_dirty = [self.min_dirty[0].min(x), self.min_dirty[1].min(y)];
            self.max_dirty = [self.max_dirty[0].max(x), self.max_dirty[1].max(y)];
        } else {
            self.dirty_data = true;
            self.min_dirty = [x, y];
            self.max_dirty = [x, y];
        }
    }

    pub(super) fn mark_decorations_dirty(&mut self) {
        self.dirty_decorations = true;
    }
}

impl MapData {
    pub fn holding_player(&mut self, key: CarrierKey, name: &str) -> &mut HoldingPlayer {
        let index = match self.carried_by.iter().position(|holder| holder.key == key) {
            Some(index) => index,
            None => {
                self.carried_by.push(HoldingPlayer::new(key, name));
                self.carried_by.len() - 1
            }
        };
        &mut self.carried_by[index]
    }

    pub fn tick_carried_by(&mut self, carried: CarriedBy) {
        let ticking = carried.ticking;
        let framed = carried.frame.is_some();
        let holder = self.holding_player(ticking.key, ticking.name);
        if framed {
            holder.last_frame_tick = Some(carried.game_time);
        }
        if !ticking.holds_map {
            self.remove_decoration(ticking.name);
        }
        let mut index = 0;
        while index < self.carried_by.len() {
            let holder = &self.carried_by[index];
            let key = holder.key;
            let watching = holder.rendered.is_some() && holder.last_frame_tick.is_some_and(|tick| tick.abs_diff(carried.game_time) <= 1);
            let other = if key == ticking.key { Some(*ticking) } else { (carried.others)(key) };
            let Some(other) = other.filter(|other| !other.removed && (framed || other.holds_map || watching)) else {
                let removed = self.carried_by.remove(index);
                self.remove_decoration(&removed.name);
                continue;
            };
            if !framed && other.holds_map && other.dimension == self.dimension && self.tracking_position {
                self.add_decoration(Placement {
                    kind: DecorationKinds::get().player,
                    game_time: Some(carried.game_time),
                    key: other.name,
                    x: other.x,
                    z: other.z,
                    y_rot: f64::from(other.y_rot),
                    name: None,
                });
            }
            if key != ticking.key && other.hidden {
                self.remove_decoration(other.name);
            }
            index += 1;
        }
        if let Some(frame) = carried.frame.filter(|_| self.tracking_position) {
            self.track_frame(frame, carried.game_time);
        }
        self.add_static_decorations(carried.static_decorations, carried.game_time);
    }

    fn add_static_decorations(&mut self, decorations: &[StaticDecoration], game_time: i64) {
        if decorations.iter().all(|decoration| self.decorations.contains(&decoration.key)) {
            return;
        }
        for decoration in decorations {
            if !self.decorations.contains(&decoration.key) {
                self.add_decoration(Placement {
                    kind: decoration.kind,
                    game_time: Some(game_time),
                    key: &decoration.key,
                    x: decoration.x,
                    z: decoration.z,
                    y_rot: f64::from(decoration.rotation),
                    name: None,
                });
            }
        }
    }

    pub fn holders(&self) -> impl Iterator<Item = CarrierKey> + '_ {
        self.carried_by.iter().map(|holder| holder.key)
    }

    pub fn render_for(&mut self, key: CarrierKey, colors: &[u8], cursors: Vec<MapDecoration>) -> bool {
        let Some(holder) = self.carried_by.iter_mut().find(|holder| holder.key == key) else {
            return false;
        };
        if let Some(rendered) = &mut holder.rendered {
            if let Some([min, max]) = super::data::replace_pixels(rendered, colors) {
                holder.include_pixel(min[0], min[1]);
                holder.include_pixel(max[0], max[1]);
            }
        } else {
            holder.rendered = Some(colors.into());
            holder.include_pixel(0, 0);
            holder.include_pixel(MAP_SIZE - 1, MAP_SIZE - 1);
        }
        if holder.cursors.as_ref() != Some(&cursors) {
            holder.cursors = Some(cursors);
            holder.mark_decorations_dirty();
        }
        true
    }

    pub fn update_packet(&mut self, map_id: i32, key: CarrierKey) -> Option<Vec<u8>> {
        let index = self.carried_by.iter().position(|holder| holder.key == key)?;
        let holder = &mut self.carried_by[index];
        let patch = holder.dirty_data.then(|| {
            holder.dirty_data = false;
            (holder.min_dirty, holder.max_dirty)
        });
        let send_decorations = holder.dirty_decorations && {
            let due = holder.tick % DECORATION_INTERVAL == 0;
            holder.tick += 1;
            due
        };
        if send_decorations {
            holder.dirty_decorations = false;
        }
        if patch.is_none() && !send_decorations {
            return None;
        }
        let holder = &self.carried_by[index];
        let source = holder.rendered.as_deref().unwrap_or(&self.colors);
        let colors = patch.map(|(min, max)| patch_colors(source, min, max));
        let patch = patch.zip(colors.as_ref()).map(|((min, max), colors)| ColorPatch {
            start_x: min[0] as u8,
            start_y: min[1] as u8,
            width: (max[0] + 1 - min[0]) as u8,
            height: (max[1] + 1 - min[1]) as u8,
            colors,
        });
        let decorations: Option<Vec<_>> = send_decorations.then(|| match &holder.cursors {
            Some(cursors) => cursors.iter().map(MapDecoration::wire).collect(),
            None => self.decoration_list().map(MapDecoration::wire).collect(),
        });
        Some(map_item_data(map_id, self.scale, self.locked, decorations.as_deref(), patch.as_ref()))
    }
}

fn patch_colors(source: &[u8], min: [i32; 2], max: [i32; 2]) -> Vec<u8> {
    let width = max[0] + 1 - min[0];
    let height = max[1] + 1 - min[1];
    let mut patch = Vec::with_capacity((width * height) as usize);
    for y in min[1]..=max[1] {
        let start = (min[0] + y * MAP_SIZE) as usize;
        patch.extend_from_slice(&source[start..start + width as usize]);
    }
    patch
}
