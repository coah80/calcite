use calcite_data::BlockState;
use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::compile::Function;
use crate::context::{SamplerContext, Window};
use crate::mth::{block_key, block_key_x, block_key_y, block_key_z};
use crate::random_state::RandomState;
use crate::seeding::Positional;
use crate::volume::Volume;

use super::{FluidPicker, FluidStatus, Samplers};

mod cell_fluid;

const X_RANGE: i32 = 10;
const Y_RANGE: i32 = 9;
const Z_RANGE: i32 = 10;
const Y_SPACING: i32 = 12;
const SAMPLE_OFFSET_X: i32 = -5;
const SAMPLE_OFFSET_Y: i32 = 1;
const SAMPLE_OFFSET_Z: i32 = -5;
const SURFACE_OFFSET: i32 = 8;
const CANDIDATES: usize = 12;
const ORDER_SPAN: i64 = 16;
const FLOWING_UPDATE_SIMILARITY: f64 = 1.0 - (144 - 100) as f64 / 25.0;
const BARRIER: usize = 0;
const FLOODEDNESS: usize = 1;
const SPREAD: usize = 2;
const LAVA: usize = 3;
const EXCLUSION: usize = 4;
const SURFACE_LEVEL: usize = 5;

pub struct NoiseBasedAquifer {
    functions: [Function; 6],
    random: Positional,
    picker: FluidPicker,
    statuses: Vec<Option<FluidStatus>>,
    locations: Vec<i64>,
    should_schedule_fluid_update: bool,
    skip_sampling_above_y: i32,
    min_grid: [i32; 3],
    grid_size_x: i32,
    grid_size_z: i32,
    surface_levels: Window<i32, 32>,
    candidates_key: Option<[i32; 3]>,
    candidates: [Candidate; CANDIDATES],
    bands: Vec<Band>,
}

#[derive(Clone, Copy)]
enum Band {
    Unseen,
    Visited,
    Mixed(i32),
    Uniform(FluidStatus),
}

#[derive(Clone, Copy, Default)]
struct Candidate {
    index: usize,
    horizontal: i32,
    y: i32,
}

impl NoiseBasedAquifer {
    pub(super) fn new(
        state: &RandomState,
        ctx: &mut SamplerContext,
        functions: [Function; 6],
        picker: FluidPicker,
        volume: &Volume,
    ) -> NoiseBasedAquifer {
        let min_grid = [
            grid_x(volume.min_x.wrapping_add(SAMPLE_OFFSET_X)),
            grid_y(volume.min_y.wrapping_add(SAMPLE_OFFSET_Y)) - 1,
            grid_x(volume.min_z.wrapping_add(SAMPLE_OFFSET_Z)),
        ];
        let max_grid_x = grid_x(volume.max_x().wrapping_add(SAMPLE_OFFSET_X)) + 1;
        let max_grid_y = grid_y(volume.max_y().wrapping_add(SAMPLE_OFFSET_Y)) + 1;
        let max_grid_z = grid_x(volume.max_z().wrapping_add(SAMPLE_OFFSET_Z)) + 1;
        let grid_size_x = max_grid_x - min_grid[0] + 1;
        let grid_size_y = max_grid_y - min_grid[1] + 1;
        let grid_size_z = max_grid_z - min_grid[2] + 1;
        let total = (grid_size_x * grid_size_y * grid_size_z) as usize;
        let mut aquifer = NoiseBasedAquifer {
            functions,
            random: state.aquifer_random(),
            picker,
            statuses: vec![None; total],
            locations: vec![i64::MAX; total],
            should_schedule_fluid_update: false,
            skip_sampling_above_y: 0,
            min_grid,
            grid_size_x,
            grid_size_z,
            surface_levels: Window::default(),
            candidates_key: None,
            candidates: [Candidate::default(); CANDIDATES],
            bands: if functions.iter().all(|&function| state.can_keep_levels(ctx, function)) {
                vec![Band::Unseen; total]
            } else {
                Vec::new()
            },
        };
        let max_surface = aquifer.max_surface_level(
            state,
            ctx,
            [from_grid_x(min_grid[0], 0), from_grid_x(min_grid[2], 0)],
            [from_grid_x(max_grid_x, 9), from_grid_x(max_grid_z, 9)],
        );
        let skip_grid_y = grid_y(max_surface + SURFACE_OFFSET + Y_SPACING) + 1;
        aquifer.skip_sampling_above_y = from_grid_y(skip_grid_y, 11) - 1;
        aquifer
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        let x = x - self.min_grid[0];
        let y = y - self.min_grid[1];
        let z = z - self.min_grid[2];
        ((y * self.grid_size_z + z) * self.grid_size_x + x) as usize
    }

    pub(super) fn global_picker(&self, min_y: i32) -> Option<&FluidPicker> {
        (min_y > self.skip_sampling_above_y).then_some(&self.picker)
    }

    pub(super) fn should_schedule_fluid_update(&self) -> bool {
        self.should_schedule_fluid_update
    }

    #[inline]
    pub(super) fn compute_substance(&mut self, samplers: &mut Samplers, [x, y, z]: [i32; 3], density: f64) -> Option<BlockState> {
        if density > 0.0 {
            self.should_schedule_fluid_update = false;
            return None;
        }
        let global = self.picker.compute_fluid(x, y, z);
        if y > self.skip_sampling_above_y {
            self.should_schedule_fluid_update = false;
            return Some(global.at(y));
        }
        if global.at(y).block() == self.picker.lava {
            self.should_schedule_fluid_update = false;
            return Some(self.picker.lava_state());
        }
        self.compute_near_aquifers(samplers, [x, y, z], density)
    }

    fn prepare_candidates(&mut self, x: i32, z: i32, anchor: [i32; 3]) {
        let key = [x, anchor[1], z];
        if self.candidates_key == Some(key) {
            return;
        }
        let mut next = 0;
        for offset_x in 0..=1 {
            for offset_y in -1..=1 {
                for offset_z in 0..=1 {
                    let grid = [anchor[0] + offset_x, anchor[1] + offset_y, anchor[2] + offset_z];
                    let index = self.index(grid[0], grid[1], grid[2]);
                    let location = self.location(index, grid);
                    let dx = block_key_x(location).wrapping_sub(x);
                    let dz = block_key_z(location).wrapping_sub(z);
                    self.candidates[next] = Candidate {
                        index,
                        horizontal: dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)),
                        y: block_key_y(location),
                    };
                    next += 1;
                }
            }
        }
        self.candidates_key = Some(key);
    }

    fn classify_band(&mut self, samplers: &mut Samplers) -> Band {
        let first = self.status(samplers, self.candidates[0].index);
        let mut max_level = first.level;
        let mut uniform = true;
        let mut bounded = first.level.unsigned_abs() < 1 << 30;
        for i in 1..CANDIDATES {
            let status = self.status(samplers, self.candidates[i].index);
            max_level = max_level.max(status.level);
            uniform &= status == first;
            bounded &= status.level.unsigned_abs() < 1 << 30;
        }
        if uniform { Band::Uniform(first) } else { Band::Mixed(if bounded { max_level } else { i32::MAX }) }
    }

    #[inline(never)]
    fn compute_near_aquifers(&mut self, samplers: &mut Samplers, [x, y, z]: [i32; 3], density: f64) -> Option<BlockState> {
        let anchor = [grid_x(x + SAMPLE_OFFSET_X), grid_y(y + SAMPLE_OFFSET_Y), grid_x(z + SAMPLE_OFFSET_Z)];
        let picker = self.picker;
        let above_lava = |fluid: BlockState| {
            fluid.block() == picker.water && picker.compute_fluid(x, y - 1, z).at(y - 1).block() == picker.lava
        };
        if !self.bands.is_empty() {
            let index = self.index(anchor[0], anchor[1], anchor[2]);
            let band = match self.bands[index] {
                Band::Unseen => Band::Visited,
                Band::Visited => {
                    self.prepare_candidates(x, z, anchor);
                    self.classify_band(samplers)
                }
                known => known,
            };
            self.bands[index] = band;
            match band {
                Band::Uniform(status) if !above_lava(status.at(y)) => {
                    self.should_schedule_fluid_update = false;
                    return Some(status.at(y));
                }
                Band::Mixed(level) if i64::from(y) >= i64::from(level) + 5 => {
                    self.should_schedule_fluid_update = false;
                    return Some(BlockState::AIR);
                }
                _ => {}
            }
        }
        self.prepare_candidates(x, z, anchor);
        let mut keys = [0; CANDIDATES];
        let mut first = i64::MAX;
        let mut second = i64::MAX;
        for (order, candidate) in self.candidates.iter().enumerate() {
            let dy = candidate.y.wrapping_sub(y);
            let distance = candidate.horizontal.wrapping_add(dy.wrapping_mul(dy));
            let key = i64::from(distance) * ORDER_SPAN + (ORDER_SPAN - 1 - order as i64);
            keys[order] = key;
            second = second.min(first.max(key));
            first = first.min(key);
        }
        let distance = |key: i64| key.div_euclid(ORDER_SPAN) as i32;
        let order = |key: i64| (ORDER_SPAN - 1 - key.rem_euclid(ORDER_SPAN)) as usize;
        let (d1, d2) = (distance(first), distance(second));
        let similarity12 = similarity(d1, d2);
        let status1 = self.status(samplers, self.candidates[order(first)].index);
        let fluid_state = status1.at(y);
        if similarity12 <= 0.0 {
            self.should_schedule_fluid_update = similarity12 >= FLOWING_UPDATE_SIMILARITY
                && status1 != self.status(samplers, self.candidates[order(second)].index);
            return Some(fluid_state);
        }
        if above_lava(fluid_state) {
            self.should_schedule_fluid_update = true;
            return Some(fluid_state);
        }
        let mut barrier = f64::NAN;
        let status2 = self.status(samplers, self.candidates[order(second)].index);
        let barrier12 = similarity12 * self.pressure(samplers, [x, y, z], &mut barrier, status1, status2);
        if density + barrier12 > 0.0 {
            self.should_schedule_fluid_update = false;
            return None;
        }
        let mut third = i64::MAX;
        let mut fourth = i64::MAX;
        for key in keys {
            if key > second {
                fourth = fourth.min(third.max(key));
                third = third.min(key);
            }
        }
        let status3 = self.status(samplers, self.candidates[order(third)].index);
        let d3 = distance(third);
        let similarity13 = similarity(d1, d3);
        if similarity13 > 0.0 {
            let barrier13 =
                similarity12 * similarity13 * self.pressure(samplers, [x, y, z], &mut barrier, status1, status3);
            if density + barrier13 > 0.0 {
                self.should_schedule_fluid_update = false;
                return None;
            }
        }
        let similarity23 = similarity(d2, d3);
        if similarity23 > 0.0 {
            let barrier23 =
                similarity12 * similarity23 * self.pressure(samplers, [x, y, z], &mut barrier, status2, status3);
            if density + barrier23 > 0.0 {
                self.should_schedule_fluid_update = false;
                return None;
            }
        }
        let may_flow12 = status1 != status2;
        let may_flow23 = similarity23 >= FLOWING_UPDATE_SIMILARITY && status2 != status3;
        let may_flow13 = similarity13 >= FLOWING_UPDATE_SIMILARITY && status1 != status3;
        self.should_schedule_fluid_update = may_flow12
            || may_flow23
            || may_flow13
            || (similarity13 >= FLOWING_UPDATE_SIMILARITY
                && similarity(d1, distance(fourth)) >= FLOWING_UPDATE_SIMILARITY
                && status1 != self.status(samplers, self.candidates[order(fourth)].index));
        Some(fluid_state)
    }

    fn location(&mut self, index: usize, [x, y, z]: [i32; 3]) -> i64 {
        let known = self.locations[index];
        if known != i64::MAX {
            return known;
        }
        let location = match &self.random {
            Positional::Xoroshiro(factory) => pick_location(&mut factory.at(x, y, z), [x, y, z]),
            Positional::Legacy(factory) => pick_location(&mut factory.at(x, y, z), [x, y, z]),
        };
        self.locations[index] = location;
        location
    }

    fn status(&mut self, samplers: &mut Samplers, index: usize) -> FluidStatus {
        if let Some(status) = self.statuses[index] {
            return status;
        }
        let location = self.locations[index];
        let status = self.compute_fluid(
            samplers,
            [block_key_x(location), block_key_y(location), block_key_z(location)],
        );
        self.statuses[index] = Some(status);
        status
    }

    fn pressure(
        &self,
        samplers: &mut Samplers,
        [x, y, z]: [i32; 3],
        barrier: &mut f64,
        closest1: FluidStatus,
        closest2: FluidStatus,
    ) -> f64 {
        let lava = self.picker.lava;
        let water = self.picker.water;
        let type1 = closest1.at(y).block();
        let type2 = closest2.at(y).block();
        if (type1 == lava && type2 == water) || (type1 == water && type2 == lava) {
            return 2.0;
        }
        let fluid_y_diff = closest1.level.wrapping_sub(closest2.level).wrapping_abs();
        if fluid_y_diff == 0 {
            return 0.0;
        }
        let average_fluid_y = 0.5 * f64::from(closest1.level.wrapping_add(closest2.level));
        let above_average = f64::from(y) + 0.5 - average_fluid_y;
        let base_value = f64::from(fluid_y_diff) / 2.0;
        let towards_middle = base_value - above_average.abs();
        let gradient = if above_average > 0.0 {
            let center = 0.0 + towards_middle;
            if center > 0.0 { center / 1.5 } else { center / 2.5 }
        } else {
            let center = 3.0 + towards_middle;
            if center > 0.0 { center / 3.0 } else { center / 10.0 }
        };
        let noise = if gradient < -2.0 || gradient > 2.0 {
            0.0
        } else {
            if barrier.is_nan() {
                *barrier = f64::from(samplers.sample(self.functions[BARRIER], x, y, z));
            }
            *barrier
        };
        2.0 * (noise + gradient)
    }
}

fn pick_location(random: &mut impl RandomSource, [x, y, z]: [i32; 3]) -> i64 {
    let block_x = from_grid_x(x, random.next_int_bounded(X_RANGE));
    let block_y = from_grid_y(y, random.next_int_bounded(Y_RANGE));
    let block_z = from_grid_x(z, random.next_int_bounded(Z_RANGE));
    block_key(block_x, block_y, block_z)
}

fn similarity(distance1: i32, distance2: i32) -> f64 {
    1.0 - f64::from(distance2.wrapping_sub(distance1)) / 25.0
}

fn grid_x(block: i32) -> i32 {
    block >> 4
}

fn from_grid_x(grid: i32, offset: i32) -> i32 {
    grid.wrapping_shl(4).wrapping_add(offset)
}

fn grid_y(block: i32) -> i32 {
    block.div_euclid(Y_SPACING)
}

fn from_grid_y(grid: i32, offset: i32) -> i32 {
    grid.wrapping_mul(Y_SPACING).wrapping_add(offset)
}
