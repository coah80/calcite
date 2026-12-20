use calcite_data::BlockState;

use crate::context::SamplerContext;
use crate::mth::{clamped_map_f64, floor_f32, map_f64, quantize};
use calcite_math::java_clamp;
use crate::random_state::RandomState;
use crate::volume::Volume;

use super::{
    EXCLUSION, FLOODEDNESS, FluidStatus, LAVA, NoiseBasedAquifer, SPREAD, SURFACE_LEVEL, SURFACE_OFFSET, Samplers,
    Y_SPACING,
};

const WAY_BELOW_MIN_Y: i32 = -2032 << 4;
const SURFACE_SAMPLING_OFFSETS_IN_CHUNKS: [[i32; 2]; 13] = [
    [0, 0],
    [-2, -1],
    [-1, -1],
    [0, -1],
    [1, -1],
    [-3, 0],
    [-2, 0],
    [-1, 0],
    [1, 0],
    [-2, 1],
    [-1, 1],
    [0, 1],
    [1, 1],
];

impl NoiseBasedAquifer {
    pub(super) fn max_surface_level(&mut self, state: &RandomState, ctx: &mut SamplerContext, min: [i32; 2], max: [i32; 2]) -> i32 {
        let [x0, z0] = min.map(|block| block >> 2);
        let [x1, z1] = max.map(|block| block >> 2);
        let function = self.functions[SURFACE_LEVEL];
        let keep = state.can_keep_levels(ctx, function)
            && min.into_iter().chain(max).all(|block| block.unsigned_abs() < 1 << 25);
        let (mut left, mut front, mut right, mut back) = (x0, z0, x1, z1);
        let mut max_y = i32::MIN;
        if keep {
            (left, front, right, back) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if let Some(level) = ctx.worker.surface.get([x, z]) {
                        self.surface_levels.insert([x, z], level);
                        max_y = max_y.max(level);
                    } else {
                        left = left.min(x);
                        front = front.min(z);
                        right = right.max(x);
                        back = back.max(z);
                    }
                }
            }
            if left > right {
                return max_y;
            }
        }
        let volume = Volume::stepped(
            [right - left + 1, 1, back - front + 1],
            [left << 2, 0, front << 2],
            [4, 1, 4],
        );
        let mut buffer = ctx.take(volume.len());
        state.sample_volume(ctx, function, &mut buffer, &volume);
        for x in 0..volume.size_x {
            for z in 0..volume.size_z {
                let key = [left + x, front + z];
                let level = floor_f32(buffer[volume.index(x, 0, z)]);
                self.surface_levels.insert(key, level);
                if keep {
                    ctx.worker.surface.insert(key, level);
                }
                max_y = max_y.max(level);
            }
        }
        ctx.give(buffer);
        max_y
    }

    fn surface_level(&mut self, samplers: &mut Samplers, x: i32, z: i32) -> i32 {
        let key = [x >> 2, z >> 2];
        self.surface_levels.get(key).unwrap_or_else(|| {
            let level = samplers.state.column_level(samplers.ctx, self.functions[SURFACE_LEVEL], key);
            self.surface_levels.insert(key, level);
            level
        })
    }

    pub(super) fn compute_fluid(&mut self, samplers: &mut Samplers, [x, y, z]: [i32; 3]) -> FluidStatus {
        let global = self.picker.compute_fluid(x, y, z);
        let mut lowest_surface = i32::MAX;
        let top = y + Y_SPACING;
        let bottom = y - Y_SPACING;
        let mut center_under_fluid = false;
        for [offset_x, offset_z] in SURFACE_SAMPLING_OFFSETS_IN_CHUNKS {
            let sample_x = x.wrapping_add(offset_x << 4);
            let sample_z = z.wrapping_add(offset_z << 4);
            let surface = self.surface_level(samplers, sample_x, sample_z);
            let adjusted = surface + SURFACE_OFFSET;
            let start = offset_x == 0 && offset_z == 0;
            if start && bottom > adjusted {
                return global;
            }
            let pokes_above = top > adjusted;
            if pokes_above || start {
                let at_surface = self.picker.compute_fluid(sample_x, adjusted, sample_z);
                if !at_surface.at(adjusted).is_air() {
                    center_under_fluid |= start;
                    if pokes_above {
                        return at_surface;
                    }
                }
            }
            lowest_surface = lowest_surface.min(surface);
        }
        let level = self.compute_surface_level(samplers, [x, y, z], global, lowest_surface, center_under_fluid);
        FluidStatus {
            level,
            fluid: self.compute_fluid_type(samplers, [x, y, z], global, level),
        }
    }

    fn compute_surface_level(
        &self,
        samplers: &mut Samplers,
        [x, y, z]: [i32; 3],
        global: FluidStatus,
        lowest_surface: i32,
        center_under_fluid: bool,
    ) -> i32 {
        let (partially, fully) = if f64::from(samplers.sample(self.functions[EXCLUSION], x, y, z)) > 0.0 {
            (-1.0, -1.0)
        } else {
            let below_surface = lowest_surface + SURFACE_OFFSET - y;
            let factor = if center_under_fluid {
                clamped_map_f64(f64::from(below_surface), 0.0, 64.0, 1.0, 0.0)
            } else {
                0.0
            };
            let noise = java_clamp(f64::from(samplers.sample(self.functions[FLOODEDNESS], x, y, z)), -1.0, 1.0);
            let fully_threshold = map_f64(factor, 1.0, 0.0, -0.3, 0.8);
            let partially_threshold = map_f64(factor, 1.0, 0.0, -0.8, 0.4);
            (noise - partially_threshold, noise - fully_threshold)
        };
        if fully > 0.0 {
            global.level
        } else if partially > 0.0 {
            let cell_y = y.div_euclid(40);
            let spread = samplers.sample(self.functions[SPREAD], x.div_euclid(16), cell_y, z.div_euclid(16)) * 10.0;
            let target = cell_y * 40 + 20 + quantize(f64::from(spread), 3);
            lowest_surface.min(target)
        } else {
            WAY_BELOW_MIN_Y
        }
    }

    fn compute_fluid_type(&self, samplers: &mut Samplers, [x, y, z]: [i32; 3], global: FluidStatus, level: i32) -> BlockState {
        if level <= -10 && level != WAY_BELOW_MIN_Y && global.fluid != self.picker.lava_state() {
            let lava = samplers.sample(self.functions[LAVA], x.div_euclid(64), y.div_euclid(40), z.div_euclid(64));
            if f64::from(lava).abs() > 0.3 {
                return self.picker.lava_state();
            }
        }
        global.fluid
    }
}
