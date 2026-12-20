use std::ops::Range;

use calcite_data::BlockState;

use crate::aquifer::Aquifer;
use crate::context::{Buffer, Field, SamplerContext};
use crate::definition::{Axis, Tiling, UpscaleMode};
use crate::interval::Interval;
use crate::sampler::{Node, NodeId, Program, squeeze};
use crate::volume::Volume;

const SOLID_MARGIN: f32 = 0.0001;

pub(crate) struct DensityPlan {
    step: [i32; 3],
    inputs: Vec<NodeId>,
}

pub(crate) struct DensityCorners {
    grid: Volume,
    inputs: Vec<(NodeId, Buffer)>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Layer<T> {
    Uniform(Option<BlockState>),
    Sampled(T),
}

struct Run {
    heights: Range<usize>,
    layer: Layer<usize>,
}

pub(crate) struct Density {
    tiles: Volume,
    offsets: Vec<usize>,
    runs: Vec<Run>,
    pub(crate) samples: Buffer,
}

impl Density {
    pub(crate) fn column(&self, x: i32, z: i32) -> impl DoubleEndedIterator<Item = (Range<usize>, Layer<&[f32]>)> {
        let (width, depth) = (self.tiles.step_x, self.tiles.step_z);
        let tile = (x / width * self.tiles.size_z + z / depth) as usize;
        let column = (x % width * depth + z % depth) as usize;
        self.runs[self.offsets[tile]..self.offsets[tile + 1]].iter().map(move |run| {
            let layer = match run.layer {
                Layer::Uniform(block) => Layer::Uniform(block),
                Layer::Sampled(offset) => {
                    let len = run.heights.len();
                    let start = offset + column * len;
                    Layer::Sampled(&self.samples[start..start + len])
                }
            };
            (run.heights.clone(), layer)
        })
    }
}

impl DensityCorners {
    fn values(&self, input: NodeId) -> &[f32] {
        &self.inputs.iter().find(|(id, _)| *id == input).expect("the plan includes every interpolator").1
    }

    pub(super) fn for_run(&self, input: NodeId, run: &Volume) -> (&[f32], &Volume) {
        let start = self.grid.index_of_block(run.min_x, run.min_y, run.min_z).expect("aligned density run");
        (&self.values(input)[start..], &self.grid)
    }

    fn bounds(&self, input: NodeId, start: usize) -> Option<Interval> {
        let values = self.values(input);
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for dx in [0, self.grid.stride_x()] {
            for dz in [0, self.grid.stride_z()] {
                let i = start + dx + dz;
                for &value in &values[i..i + 2] {
                    if !value.is_finite() || value.abs() > f32::MAX / 4.0 {
                        return None;
                    }
                    min = min.min(value);
                    max = max.max(value);
                }
            }
        }
        expanded(Interval { min, max })
    }
}

fn expanded(range: Interval) -> Option<Interval> {
    let error = range.min.abs().max(range.max.abs()) * 1e-5 + 1e-6;
    let (min, max) = (range.min - error, range.max + error);
    (min.is_finite() && max.is_finite()).then_some(Interval { min, max })
}

impl Program {
    pub(crate) fn density_plan(&self, root: NodeId) -> Option<DensityPlan> {
        let mut plan = DensityPlan { step: [0; 3], inputs: Vec::new() };
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let node = &self.nodes[id as usize];
            match node {
                Node::Upscale { input, upscaler } => {
                    let step = upscaler.axes.map(|axis| axis.cell_size);
                    if upscaler.axes.iter().any(|axis| axis.mode != UpscaleMode::InterpolateLinear || axis.cell_size < 2)
                        || (!plan.inputs.is_empty() && step != plan.step)
                    {
                        return None;
                    }
                    plan.step = step;
                    if !plan.inputs.contains(input) {
                        plan.inputs.push(*input);
                    }
                }
                Node::Constant(value) if value.is_finite() => {}
                Node::External(Field::Beardifier, 0.0) => {}
                Node::Gradient(g) if matches!(g.tiling, Tiling::ClampToEdge) && g.to.checked_sub(g.from).is_some() => {}
                Node::BlendDensity(_) | Node::Abs(_) | Node::Square(_) | Node::Negate(_) | Node::Squeeze(_)
                | Node::Add(..) | Node::Sub(..) | Node::Mul(..) | Node::Min(..) | Node::Max(..)
                | Node::ConstAdd(..) | Node::ConstSub(..) | Node::ConstMul(..) | Node::ConstMin(..) | Node::ConstMax(..)
                | Node::Clamp(..) | Node::Lerp(..) | Node::LerpConstFirst(..) | Node::LerpConstSecond(..)
                | Node::RangeChoice { .. } | Node::RangeChoiceConst { .. } | Node::IntervalSelectSingle { .. } => {
                    pending.extend(self.inputs(node).into_iter().rev());
                }
                _ => return None,
            }
        }
        (!plan.inputs.is_empty()).then_some(plan)
    }

    fn density_bounds(&self, id: NodeId, corners: &DensityCorners, index: usize, cell: &Volume) -> Option<Interval> {
        let bound = |id| self.density_bounds(id, corners, index, cell);
        let exact = |value: f32| value.is_finite().then_some(Interval { min: value, max: value });
        let lerp = |alpha: Interval, first: Interval, second: Interval| {
            let delta = expanded(second - first)?;
            let range = expanded(first + alpha * delta)?;
            Some(Interval::encapsulating([range, first, second]))
        };
        let range = match self.nodes[id as usize] {
            Node::Constant(value) | Node::External(_, value) => return exact(value),
            Node::Upscale { input, .. } => return corners.bounds(input, index),
            Node::BlendDensity(input) => return bound(input),
            Node::Gradient(g) => {
                let [from, to] = match g.axis {
                    Axis::X => [cell.min_x, cell.max_x()],
                    Axis::Y => [cell.min_y, cell.max_y()],
                    Axis::Z => [cell.min_z, cell.max_z()],
                };
                let (a, b) = (g.compute(from), g.compute(to));
                if from > to || !a.is_finite() || !b.is_finite() {
                    return None;
                }
                Interval::encapsulating_values(a, b)
            }
            Node::Abs(a) => Interval::abs(bound(a)?),
            Node::Square(a) => Interval::square(bound(a)?),
            Node::Negate(a) => Interval::exact(-1.0) * bound(a)?,
            Node::Squeeze(a) => Interval::map_monotonic(bound(a)?, squeeze),
            Node::Add(a, b) => bound(a)? + bound(b)?,
            Node::Sub(a, b) => bound(a)? - bound(b)?,
            Node::Mul(a, b) => bound(a)? * bound(b)?,
            Node::Min(a, b, _) => Interval::min(bound(a)?, bound(b)?),
            Node::Max(a, b, _) => Interval::max(bound(a)?, bound(b)?),
            Node::ConstAdd(a, k) => bound(a)? + exact(k)?,
            Node::ConstSub(k, a) => exact(k)? - bound(a)?,
            Node::ConstMul(a, k) => bound(a)? * exact(k)?,
            Node::ConstMin(a, k) => Interval::min(bound(a)?, exact(k)?),
            Node::ConstMax(a, k) => Interval::max(bound(a)?, exact(k)?),
            Node::Clamp(a, low, high) => Interval::clamp(bound(a)?, low, high),
            Node::Lerp(t, a, b) => lerp(bound(t)?, bound(a)?, bound(b)?)?,
            Node::LerpConstFirst(t, a, b) => lerp(bound(t)?, exact(a)?, bound(b)?)?,
            Node::LerpConstSecond(t, a, b) => lerp(bound(t)?, bound(a)?, exact(b)?)?,
            Node::RangeChoice { input, min, max, in_range, out_of_range } => {
                choice(bound(input)?, min, max, || bound(in_range), || bound(out_of_range))?
            }
            Node::RangeChoiceConst { input, min, max, in_range, out_of_range } => {
                choice(bound(input)?, min, max, || exact(in_range), || exact(out_of_range))?
            }
            Node::IntervalSelectSingle { input, threshold, below, above } => {
                choice(bound(input)?, f32::NEG_INFINITY, threshold, || bound(below), || bound(above))?
            }
            _ => return None,
        };
        expanded(range)
    }

    pub(crate) fn fill_density(
        &self,
        ctx: &mut SamplerContext,
        root: NodeId,
        plan: Option<&DensityPlan>,
        volume: &Volume,
        aquifer: &Aquifer,
    ) -> Density {
        let size = [volume.size_x, volume.size_y, volume.size_z];
        let min = [volume.min_x, volume.min_y, volume.min_z];
        let Some(plan) = plan.filter(|p| {
            ctx.blender().is_none()
                && [volume.step_x, volume.step_y, volume.step_z] == [1; 3]
                && (0..3).all(|i| min[i] % p.step[i] == 0 && size[i] % p.step[i] == 0 && min[i].checked_add(size[i]).is_some())
        }) else {
            let mut samples = ctx.take(volume.len());
            self.sample_volume(ctx, root, &mut samples, volume);
            return Density {
                tiles: Volume::stepped([1; 3], min, size),
                offsets: vec![0, 1],
                runs: vec![Run { heights: 0..size[1] as usize, layer: Layer::Sampled(0) }],
                samples,
            };
        };
        let cells = [0, 1, 2].map(|i| size[i] / plan.step[i]);
        let tiles = Volume::stepped(cells, min, plan.step);
        let grid = Volume::stepped(cells.map(|n| n + 1), min, plan.step);
        let mut corners = DensityCorners { grid, inputs: Vec::with_capacity(plan.inputs.len()) };
        for &input in &plan.inputs {
            let mut values = ctx.take(grid.len());
            self.sample_corners(ctx, input, &mut values, &grid);
            corners.inputs.push((input, values));
        }
        let beard = ctx.field(Field::Beardifier);
        let mut offsets = Vec::with_capacity((tiles.size_x * tiles.size_z + 1) as usize);
        let mut runs: Vec<Run> = Vec::new();
        let mut len = 0;
        for x in 0..tiles.size_x {
            for z in 0..tiles.size_z {
                let start = runs.len();
                offsets.push(start);
                for y in 0..tiles.size_y {
                    let cell = Volume::blocks(plan.step, [tiles.block_x(x), tiles.block_y(y), tiles.block_z(z)]);
                    let bounds = if beard.is_some_and(|field| !field.is_zero_in(&cell)) {
                        None
                    } else {
                        self.density_bounds(root, &corners, grid.index(x, y, z), &cell)
                    };
                    let layer = match bounds {
                        Some(range) if range.min > SOLID_MARGIN => Layer::Uniform(None),
                        Some(range) if range.max <= 0.0 => {
                            aquifer.uniform_fluid(&cell).map_or(Layer::Sampled(len), |block| Layer::Uniform(Some(block)))
                        }
                        _ => Layer::Sampled(len),
                    };
                    if matches!(layer, Layer::Sampled(_)) {
                        len += cell.len();
                    }
                    let bottom = (y * tiles.step_y) as usize;
                    let top = bottom + tiles.step_y as usize;
                    if let Some(run) = runs[start..].last_mut()
                        && (run.layer == layer || matches!((run.layer, layer), (Layer::Sampled(_), Layer::Sampled(_))))
                    {
                        run.heights.end = top;
                    } else {
                        runs.push(Run { heights: bottom..top, layer });
                    }
                }
            }
        }
        offsets.push(runs.len());
        ctx.density_corners = Some(corners);
        let mut samples = ctx.take(len);
        for x in 0..tiles.size_x {
            for z in 0..tiles.size_z {
                let i = (x * tiles.size_z + z) as usize;
                for run in &runs[offsets[i]..offsets[i + 1]] {
                    let Layer::Sampled(offset) = run.layer else { continue };
                    let part = Volume::blocks(
                        [tiles.step_x, run.heights.len() as i32, tiles.step_z],
                        [tiles.block_x(x), volume.block_y(run.heights.start as i32), tiles.block_z(z)],
                    );
                    self.sample_volume(ctx, root, &mut samples[offset..offset + part.len()], &part);
                }
            }
        }
        for (_, values) in ctx.density_corners.take().expect("density corners prepared").inputs {
            ctx.give(values);
        }
        Density { tiles, offsets, runs, samples }
    }
}

fn choice(
    selector: Interval,
    low: f32,
    high: f32,
    inside: impl FnOnce() -> Option<Interval>,
    outside: impl FnOnce() -> Option<Interval>,
) -> Option<Interval> {
    if selector.min >= low && selector.max < high {
        inside()
    } else if selector.max < low || selector.min >= high {
        outside()
    } else {
        Some(Interval::encapsulating([inside()?, outside()?]))
    }
}
