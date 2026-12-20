use std::cell::Cell;

use crate::mth::floor;

const COLUMNS: usize = 256;
const WORD_BITS: usize = 64;

thread_local! {
    static WORDS: Cell<Vec<u64>> = const { Cell::new(Vec::new()) };
}

pub struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: usize,
    words: Vec<u64>,
}

impl Drop for CarvingMask {
    fn drop(&mut self) {
        WORDS.set(std::mem::take(&mut self.words));
    }
}

impl CarvingMask {
    pub fn new(min_y: i32, max_y: i32) -> CarvingMask {
        let height = (max_y - min_y + 1).max(0) as usize;
        let mut words = WORDS.take();
        words.clear();
        words.resize((COLUMNS * height).div_ceil(WORD_BITS), 0);
        CarvingMask { min_y, max_y, height, words }
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.max_y
    }

    pub fn carve(&mut self, x: i32, y: i32, z: i32) {
        let index = (y - self.min_y) as usize + (z + (x << 4)) as usize * self.height;
        self.words[index / WORD_BITS] |= 1 << (index % WORD_BITS);
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    fn is_set(&self, index: usize) -> bool {
        self.words[index / WORD_BITS] >> (index % WORD_BITS) & 1 != 0
    }

    pub fn apply_filter(&mut self, test: impl Fn(i32, i32, i32) -> bool) {
        for (slot, word) in self.words.iter_mut().enumerate() {
            let mut bits = *word;
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                let index = slot * WORD_BITS + bit;
                let column = index / self.height;
                let y = self.min_y + (index % self.height) as i32;
                if !test((column >> 4) as i32, y, (column & 15) as i32) {
                    *word &= !(1 << bit);
                }
                bits &= bits - 1;
            }
        }
    }

    pub fn is_carved(&self, x: i32, y: i32, z: i32) -> bool {
        let offset = y - self.min_y;
        offset >= 0 && (offset as usize) < self.height && self.is_set(offset as usize + (z + (x << 4)) as usize * self.height)
    }
}

pub fn carve_ellipsoid(
    chunk: [i32; 2],
    [x, y, z]: [f64; 3],
    horizontal_radius: f64,
    vertical_radius: f64,
    mask: &mut CarvingMask,
    mut skip: impl FnMut(f64, f64, f64, i32) -> bool,
) {
    let min_block = [chunk[0] << 4, chunk[1] << 4];
    let center = [f64::from(min_block[0] + 8), f64::from(min_block[1] + 8)];
    let max_delta = 16.0 + horizontal_radius * 2.0;
    if (x - center[0]).abs() > max_delta || (z - center[1]).abs() > max_delta {
        return;
    }
    let min_x = (floor(x - horizontal_radius) - min_block[0] - 1).max(0);
    let max_x = (floor(x + horizontal_radius) - min_block[0]).min(15);
    let min_y = (floor(y - vertical_radius) - 1).max(mask.min_y());
    let max_y = (floor(y + vertical_radius) + 1).min(mask.max_y());
    let min_z = (floor(z - horizontal_radius) - min_block[1] - 1).max(0);
    let max_z = (floor(z + horizontal_radius) - min_block[1]).min(15);
    for x_index in min_x..=max_x {
        let xd = (f64::from(min_block[0] + x_index) + 0.5 - x) / horizontal_radius;
        for z_index in min_z..=max_z {
            let zd = (f64::from(min_block[1] + z_index) + 0.5 - z) / horizontal_radius;
            if xd * xd + zd * zd >= 1.0 {
                continue;
            }
            let mut world_y = max_y;
            while world_y > min_y {
                let yd = (f64::from(world_y) - 0.5 - y) / vertical_radius;
                if !skip(xd, yd, zd, world_y) {
                    mask.carve(x_index, world_y, z_index);
                }
                world_y -= 1;
            }
        }
    }
}

pub fn can_reach(chunk: [i32; 2], x: f64, z: f64, step: i32, total_steps: i32, thickness: f32) -> bool {
    let middle = [f64::from((chunk[0] << 4) + 8), f64::from((chunk[1] << 4) + 8)];
    let xd = x - middle[0];
    let zd = z - middle[1];
    let remaining = f64::from(total_steps - step);
    let reach = f64::from(thickness + 2.0 + 16.0);
    xd * xd + zd * zd - remaining * remaining <= reach * reach
}
