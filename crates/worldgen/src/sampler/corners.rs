use crate::context::SamplerContext;
use crate::sampler::{NodeId, Program};
use crate::volume::Volume;

const SIDE: usize = 8;
const SLOTS: usize = SIDE * SIDE;
const MAX_INPUTS: usize = 8;

#[derive(Default)]
pub(crate) struct CornerColumns(Vec<ChunkFaces>);

struct ChunkFaces {
    input: NodeId,
    heights: [i32; 3],
    steps: [i32; 2],
    x: Faces,
    z: Faces,
}

struct Faces {
    keys: Box<[[i32; 2]]>,
    values: Box<[f32]>,
    len: usize,
}

impl Faces {
    fn new(len: usize) -> Self {
        Self {
            keys: vec![[i32::MIN; 2]; SLOTS].into_boxed_slice(),
            values: vec![0.0; SLOTS * len].into_boxed_slice(),
            len,
        }
    }

    fn slot([x, z]: [i32; 2]) -> usize {
        (x as usize % SIDE) * SIDE + z as usize % SIDE
    }

    fn get(&self, key: [i32; 2]) -> Option<&[f32]> {
        let slot = Self::slot(key);
        (self.keys[slot] == key).then(|| &self.values[slot * self.len..(slot + 1) * self.len])
    }

    fn insert(&mut self, key: [i32; 2]) -> &mut [f32] {
        let slot = Self::slot(key);
        self.keys[slot] = key;
        &mut self.values[slot * self.len..(slot + 1) * self.len]
    }
}

impl CornerColumns {
    fn table(&mut self, input: NodeId, volume: &Volume) -> Option<usize> {
        let heights = [volume.min_y, volume.size_y, volume.step_y];
        let steps = [volume.step_x, volume.step_z];
        if let Some(index) = self.0.iter().position(|f| f.input == input && f.heights == heights && f.steps == steps) {
            return Some(index);
        }
        if self.0.len() == MAX_INPUTS {
            return None;
        }
        self.0.push(ChunkFaces {
            input,
            heights,
            steps,
            x: Faces::new(volume.stride_x()),
            z: Faces::new((volume.size_x * volume.size_y) as usize),
        });
        Some(self.0.len() - 1)
    }
}

impl Program {
    pub(super) fn sample_corners(&self, ctx: &mut SamplerContext, input: NodeId, out: &mut [f32], volume: &Volume) {
        let (nx, nz) = (volume.size_x, volume.size_z);
        if ctx.worker.state == 0 || volume.size_y > 128 || volume.min_x & 15 != 0 || volume.min_z & 15 != 0
            || volume.min_x.unsigned_abs() >= 1 << 25 || volume.min_z.unsigned_abs() >= 1 << 25
            || (nx - 1).checked_mul(volume.step_x) != Some(16) || (nz - 1).checked_mul(volume.step_z) != Some(16)
            || self.reads_context(ctx, input)
        {
            return self.sample_volume(ctx, input, out, volume);
        }
        let Some(index) = ctx.worker.corners.table(input, volume) else {
            return self.sample_volume(ctx, input, out, volume);
        };
        let faces = &ctx.worker.corners.0[index];
        let (cx, cz) = (volume.min_x >> 4, volume.min_z >> 4);
        let (row, height) = (volume.stride_x(), volume.stride_z());
        let [west, east] = [0, 1].map(|side| {
            let Some(face) = faces.x.get([cx + side, cz]) else { return 0 };
            let start = volume.index(side * (nx - 1), 0, 0);
            out[start..start + row].copy_from_slice(face);
            1
        });
        let [north, south] = [0, 1].map(|side| {
            let Some(face) = faces.z.get([cx, cz + side]) else { return 0 };
            let start = volume.index(0, 0, side * (nz - 1));
            for (column, values) in out[start..].chunks_mut(row).zip(face.chunks_exact(height)) {
                column[..height].copy_from_slice(values);
            }
            1
        });
        if west + east + north + south == 0 {
            self.sample_volume(ctx, input, out, volume);
        } else if nx > west + east && nz > north + south {
            let rest = Volume::stepped(
                [nx - west - east, volume.size_y, nz - north - south],
                [volume.block_x(west), volume.min_y, volume.block_z(north)],
                [volume.step_x, volume.step_y, volume.step_z],
            );
            let mut values = ctx.take(rest.len());
            self.sample_volume(ctx, input, &mut values, &rest);
            for (x, values) in values.chunks_exact(rest.stride_x()).enumerate() {
                let start = volume.index(x as i32 + west, 0, north);
                out[start..start + values.len()].copy_from_slice(values);
            }
            ctx.give(values);
        }
        let faces = &mut ctx.worker.corners.0[index];
        for side in [0, 1] {
            if [west, east][side] == 0 {
                let start = volume.index(side as i32 * (nx - 1), 0, 0);
                faces.x.insert([cx + side as i32, cz]).copy_from_slice(&out[start..start + row]);
            }
            if [north, south][side] == 0 {
                let start = volume.index(0, 0, side as i32 * (nz - 1));
                let face = faces.z.insert([cx, cz + side as i32]);
                for (values, column) in face.chunks_exact_mut(height).zip(out[start..].chunks(row)) {
                    values.copy_from_slice(&column[..height]);
                }
            }
        }
    }
}
