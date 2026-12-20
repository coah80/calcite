use crate::context::{Buffer, SamplerContext};
use crate::mth::lerp;
use crate::sampler::{Program, SplineNode, SplineProgram};
use crate::volume::Volume;

pub const MAX_COORDINATES: usize = 8;

enum Input<'b> {
    Point {
        x: i32,
        y: i32,
        z: i32,
        base: usize,
    },
    Volume {
        volume: &'b Volume,
        buffers: &'b mut [Option<Buffer>; MAX_COORDINATES],
        index: usize,
        used: u8,
    },
}

impl Program {
    pub(crate) fn sample_spline(&self, ctx: &mut SamplerContext, spline: u32, x: i32, y: i32, z: i32) -> f32 {
        let program = &self.splines[spline as usize];
        let base = ctx.spline_values.len();
        ctx.spline_values
            .resize(base + program.coordinates.len(), f32::NAN);
        let mut input = Input::Point { x, y, z, base };
        let value = self.evaluate(ctx, program, &program.root, &mut input);
        ctx.spline_values.truncate(base);
        value
    }

    pub(crate) fn spline_volume(&self, ctx: &mut SamplerContext, spline: u32, out: &mut [f32], volume: &Volume) {
        let program = &self.splines[spline as usize];
        let mut buffers: [Option<Buffer>; MAX_COORDINATES] = Default::default();
        let height = volume.size_y as usize;
        let mut paths = if height > 1 { vec![0u8; height] } else { Vec::new() };
        for index in 0..out.len() {
            if height > 1 {
                let y = index % height;
                let matches = |mut used: u8, previous: usize| {
                    while used != 0 {
                        let coordinate = used.trailing_zeros() as usize;
                        let values = buffers[coordinate].as_ref().expect("read spline coordinates are filled");
                        if values[index].to_bits() != values[previous].to_bits() {
                            return false;
                        }
                        used &= used - 1;
                    }
                    true
                };
                if index >= height && matches(paths[y], index - height) {
                    out[index] = out[index - height];
                    continue;
                }
                if y != 0 && matches(paths[y - 1], index - 1) {
                    paths[y] = paths[y - 1];
                    out[index] = out[index - 1];
                    continue;
                }
            }
            let mut input = Input::Volume { volume, buffers: &mut buffers, index, used: 0 };
            out[index] = self.evaluate(ctx, program, &program.root, &mut input);
            if height > 1 && let Input::Volume { used, .. } = input {
                paths[index % height] = used;
            }
        }
        for buffer in buffers.into_iter().flatten() {
            ctx.give(buffer);
        }
    }

    fn evaluate(
        &self,
        ctx: &mut SamplerContext,
        program: &SplineProgram,
        node: &SplineNode,
        input: &mut Input,
    ) -> f32 {
        let (coordinate, locations, values, derivatives) = match node {
            SplineNode::Constant(value) => return *value,
            SplineNode::Multipoint {
                coordinate,
                locations,
                values,
                derivatives,
            } => (*coordinate, locations, values, derivatives),
        };
        let at = self.coordinate(ctx, program, input, coordinate);
        if at.is_nan() {
            return f32::NAN;
        }
        let last = locations.len() - 1;
        if at <= locations[0] {
            let first = self.evaluate(ctx, program, &values[0], input);
            return linear_extend(at, locations, first, derivatives, 0);
        }
        if at >= locations[last] {
            let end = self.evaluate(ctx, program, &values[last], input);
            return linear_extend(at, locations, end, derivatives, last);
        }
        let mut i2 = 1;
        while i2 < last && at >= locations[i2] {
            i2 += 1;
        }
        let i1 = i2 - 1;
        let x1 = locations[i1];
        let x2 = locations[i2];
        let y1 = self.evaluate(ctx, program, &values[i1], input);
        let y2 = self.evaluate(ctx, program, &values[i2], input);
        let dx = x2 - x1;
        let dy = y2 - y1;
        let t = (at - x1) / dx;
        let a = derivatives[i1] * dx - dy;
        let b = -derivatives[i2] * dx + dy;
        lerp(t, y1, y2) + t * (1.0 - t) * lerp(t, a, b)
    }

    fn coordinate(
        &self,
        ctx: &mut SamplerContext,
        program: &SplineProgram,
        input: &mut Input,
        coordinate: usize,
    ) -> f32 {
        match input {
            Input::Point { x, y, z, base } => {
                let cached = ctx.spline_values[*base + coordinate];
                if !cached.is_nan() {
                    return cached;
                }
                let value = self.sample(ctx, program.coordinates[coordinate], *x, *y, *z);
                ctx.spline_values[*base + coordinate] = value;
                value
            }
            Input::Volume { volume, buffers, index, used } => {
                *used |= 1 << coordinate;
                if buffers[coordinate].is_none() {
                    let mut buffer = ctx.take(volume.len());
                    self.sample_volume(ctx, program.coordinates[coordinate], &mut buffer, volume);
                    buffers[coordinate] = Some(buffer);
                }
                buffers[coordinate].as_ref().expect("the coordinate was just sampled")[*index]
            }
        }
    }
}

fn linear_extend(input: f32, locations: &[f32], value: f32, derivatives: &[f32], index: usize) -> f32 {
    let derivative = derivatives[index];
    if derivative == 0.0 {
        value
    } else {
        value + derivative * (input - locations[index])
    }
}
