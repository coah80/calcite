use calcite_java::JavaHashMap;

use super::banners::MapBanner;
use super::decorations::Decorations;
use super::frames::MapFrame;
use super::holders::HoldingPlayer;

pub const MAP_SIZE: i32 = 128;
pub const HALF_MAP_SIZE: i32 = 64;
pub const MAX_SCALE: i8 = 4;
const PIXELS: usize = (MAP_SIZE * MAP_SIZE) as usize;

pub struct MapData {
    pub center_x: i32,
    pub center_z: i32,
    pub dimension: String,
    pub tracking_position: bool,
    pub unlimited_tracking: bool,
    pub scale: i8,
    pub colors: Box<[u8]>,
    pub locked: bool,
    pub(super) carried_by: Vec<HoldingPlayer>,
    pub(super) banners: JavaHashMap<String, MapBanner>,
    pub(super) decorations: Decorations,
    pub(super) frames: JavaHashMap<String, MapFrame>,
    pub(super) dirty: bool,
}

impl MapData {
    pub(super) fn new(center: [i32; 2], scale: i8, tracking: [bool; 2], locked: bool, dimension: &str) -> MapData {
        MapData {
            center_x: center[0],
            center_z: center[1],
            dimension: dimension.to_owned(),
            tracking_position: tracking[0],
            unlimited_tracking: tracking[1],
            scale,
            colors: vec![0; PIXELS].into_boxed_slice(),
            locked,
            carried_by: Vec::new(),
            banners: JavaHashMap::default(),
            decorations: Decorations::default(),
            frames: JavaHashMap::default(),
            dirty: false,
        }
    }

    pub fn create_fresh(origin_x: f64, origin_z: f64, scale: i8, tracking_position: bool, unlimited_tracking: bool, dimension: &str) -> MapData {
        let size = MAP_SIZE * (1 << scale);
        let area_x = ((origin_x + f64::from(HALF_MAP_SIZE)) / f64::from(size)).floor() as i32;
        let area_z = ((origin_z + f64::from(HALF_MAP_SIZE)) / f64::from(size)).floor() as i32;
        let x = area_x * size + size / 2 - HALF_MAP_SIZE;
        let z = area_z * size + size / 2 - HALF_MAP_SIZE;
        MapData::new([x, z], scale, [tracking_position, unlimited_tracking], false, dimension)
    }

    pub fn locked_copy(&self) -> MapData {
        let mut result = MapData::new(
            [self.center_x, self.center_z],
            self.scale,
            [self.tracking_position, self.unlimited_tracking],
            true,
            &self.dimension,
        );
        for (id, banner) in self.banners.iter() {
            result.banners.insert(id.clone(), banner.clone());
        }
        result.decorations = self.decorations.clone();
        result.colors.copy_from_slice(&self.colors);
        result
    }

    pub fn scaled(&self) -> MapData {
        MapData::create_fresh(
            f64::from(self.center_x),
            f64::from(self.center_z),
            (self.scale + 1).clamp(0, MAX_SCALE),
            self.tracking_position,
            self.unlimited_tracking,
            &self.dimension,
        )
    }

    pub fn set_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn update_color(&mut self, x: i32, y: i32, color: u8) -> bool {
        if self.colors[(x + y * MAP_SIZE) as usize] == color {
            return false;
        }
        self.set_color(x, y, color);
        true
    }

    pub fn set_color(&mut self, x: i32, y: i32, color: u8) {
        self.colors[(x + y * MAP_SIZE) as usize] = color;
        self.set_dirty();
        for holder in &mut self.carried_by {
            holder.mark_colors_dirty(x, y);
        }
    }

    pub fn colors(&self) -> &[u8] {
        &self.colors
    }

    pub fn replace_colors(&mut self, colors: &[u8]) {
        if let Some([min, max]) = replace_pixels(&mut self.colors, colors) {
            self.set_dirty();
            for holder in &mut self.carried_by {
                holder.mark_colors_dirty(min[0], min[1]);
                holder.mark_colors_dirty(max[0], max[1]);
            }
        }
    }

    pub(super) fn set_decorations_dirty(&mut self) {
        for holder in &mut self.carried_by {
            holder.mark_decorations_dirty();
        }
    }

    pub fn is_tracked_count_over_limit(&self, limit: i32) -> bool {
        self.decorations.tracked_count() > limit
    }
}

pub(super) fn replace_pixels(old: &mut [u8], new: &[u8]) -> Option<[[i32;2];2]> {
    if old == new { return None; }
    let mut min = [MAP_SIZE; 2];
    let mut max = [0; 2];
    for (i, (a,b)) in old.iter_mut().zip(new).enumerate() {
        if *a == *b { continue; }
        *a = *b;
        let (x,y) = (i as i32 % MAP_SIZE, i as i32 / MAP_SIZE);
        min = [min[0].min(x), min[1].min(y)];
        max = [max[0].max(x), y];
    }
    Some([min, max])
}
