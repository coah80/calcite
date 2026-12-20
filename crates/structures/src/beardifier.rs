use std::sync::OnceLock;

use calcite_worldgen::{ContextSampler, Volume};

use crate::definition::{Projection, TerrainAdjustment, structures};
use crate::generate::StructureStart;
use crate::geometry::BoundingBox;
use crate::jigsaw::projection;
use crate::piece::PieceData;
use crate::references::References;

const KERNEL_RADIUS: i32 = 12;
const KERNEL_SIZE: i32 = 24;
const KERNEL_LEN: usize = (KERNEL_SIZE * KERNEL_SIZE * KERNEL_SIZE) as usize;
const AFFECTED_MARGIN: i32 = 24;
const RIGID_BEARD_WEIGHT: f32 = 0.8;
const JUNCTION_BEARD_WEIGHT: f32 = 0.4;
const MAX_BURY_DISTANCE_SQUARED: f32 = 36.0;
const MAX_BURY_DISTANCE: f32 = 6.0;
const INVERSE_SQRT_MAGIC: i64 = 6_910_469_410_427_058_090;

struct Rigid {
    bb: BoundingBox,
    adjustment: TerrainAdjustment,
    ground_level_delta: i32,
}

#[derive(Default)]
pub struct Beardifier {
    rigids: Vec<Rigid>,
    junctions: Vec<[i32; 3]>,
    affected: Option<BoundingBox>,
}

impl Beardifier {
    pub fn for_structures_in_chunk<'s>(
        chunk: [i32; 2],
        references: &References,
        mut start_of: impl FnMut(usize, [i32; 2]) -> Option<&'s StructureStart>,
    ) -> Beardifier {
        let [min_x, min_z] = [chunk[0] << 4, chunk[1] << 4];
        let mut beardifier = Beardifier::default();
        let mut covered: Option<BoundingBox> = None;
        let mut include = |bb: &BoundingBox| match &mut covered {
            Some(covered) => covered.encapsulate(bb),
            None => covered = Some(*bb),
        };
        for (structure, sources) in references.structures() {
            let adjustment = structures()[structure].terrain_adaptation;
            if adjustment == TerrainAdjustment::None {
                continue;
            }
            for source in sources {
                let Some(start) = start_of(structure, source) else {
                    continue;
                };
                for piece in &start.pieces {
                    if !piece.bb.intersects_xz(
                        min_x - KERNEL_RADIUS,
                        min_z - KERNEL_RADIUS,
                        min_x + 15 + KERNEL_RADIUS,
                        min_z + 15 + KERNEL_RADIUS,
                    ) {
                        continue;
                    }
                    let PieceData::Jigsaw(jigsaw) = &piece.data else {
                        beardifier.rigids.push(Rigid { bb: piece.bb, adjustment, ground_level_delta: 0 });
                        include(&piece.bb);
                        continue;
                    };
                    if projection(jigsaw.element) == Projection::Rigid {
                        beardifier.rigids.push(Rigid {
                            bb: piece.bb,
                            adjustment,
                            ground_level_delta: jigsaw.ground_level_delta,
                        });
                        include(&piece.bb);
                    }
                    for junction in &jigsaw.junctions {
                        let [x, z] = [junction.source_x, junction.source_z];
                        if x > min_x - KERNEL_RADIUS
                            && z > min_z - KERNEL_RADIUS
                            && x < min_x + 15 + KERNEL_RADIUS
                            && z < min_z + 15 + KERNEL_RADIUS
                        {
                            let position = [x, junction.source_ground_y, z];
                            beardifier.junctions.push(position);
                            include(&BoundingBox::at(position));
                        }
                    }
                }
            }
        }
        beardifier.affected = covered.map(|covered| covered.inflated_by(AFFECTED_MARGIN));
        beardifier
    }

    pub fn is_empty(&self) -> bool {
        self.affected.is_none()
    }

    pub fn sizes(&self) -> [usize; 2] {
        [self.rigids.len(), self.junctions.len()]
    }

    fn sample_unchecked(&self, x: i32, y: i32, z: i32) -> f32 {
        density(
            kernel(),
            self.rigids.iter().map(|rigid| (rigid, rigid.column_offset(x, z))),
            self.junctions.iter().map(|junction| junction_column_offset(junction, x, z)),
            y,
        )
    }
}

impl Rigid {
    fn column_offset(&self, x: i32, z: i32) -> [i32; 2] {
        let bb = &self.bb;
        [
            0.max(bb.min_x.wrapping_sub(x).max(x.wrapping_sub(bb.max_x))),
            0.max(bb.min_z.wrapping_sub(z).max(z.wrapping_sub(bb.max_z))),
        ]
    }

    fn reaches_column(&self, [dx, dz]: [i32; 2]) -> bool {
        match self.adjustment {
            TerrainAdjustment::None => false,
            TerrainAdjustment::Bury => within_bury_distance(dx as f32, dz as f32),
            TerrainAdjustment::BeardThin | TerrainAdjustment::BeardBox => beard_reaches_column(dx, dz),
            TerrainAdjustment::Encapsulate => within_bury_distance(dx as f32 / 2.0, dz as f32 / 2.0),
        }
    }

    fn density(&self, kernel: &[f32; KERNEL_LEN], [dx, dz]: [i32; 2], y: i32) -> f32 {
        let bb = &self.bb;
        let ground_y = bb.min_y.wrapping_add(self.ground_level_delta);
        let dy_to_ground = y.wrapping_sub(ground_y);
        match self.adjustment {
            TerrainAdjustment::None => 0.0,
            TerrainAdjustment::Bury => bury(dx as f32, dy_to_ground as f32 / 2.0, dz as f32),
            TerrainAdjustment::BeardThin => beard(kernel, dx, dy_to_ground, dz, dy_to_ground) * RIGID_BEARD_WEIGHT,
            TerrainAdjustment::BeardBox => {
                let dy = 0.max(ground_y.wrapping_sub(y).max(y.wrapping_sub(bb.max_y)));
                beard(kernel, dx, dy, dz, dy_to_ground) * RIGID_BEARD_WEIGHT
            }
            TerrainAdjustment::Encapsulate => {
                let dy = 0.max(bb.min_y.wrapping_sub(y).max(y.wrapping_sub(bb.max_y)));
                bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * RIGID_BEARD_WEIGHT
            }
        }
    }
}

fn junction_column_offset(&[junction_x, ground_y, junction_z]: &[i32; 3], x: i32, z: i32) -> [i32; 3] {
    [x.wrapping_sub(junction_x), ground_y, z.wrapping_sub(junction_z)]
}

fn junction_reaches_column(&[dx, _, dz]: &[i32; 3]) -> bool {
    beard_reaches_column(dx, dz)
}

fn junction_density(kernel: &[f32; KERNEL_LEN], [dx, ground_y, dz]: [i32; 3], y: i32) -> f32 {
    let dy = y.wrapping_sub(ground_y);
    beard(kernel, dx, dy, dz, dy) * JUNCTION_BEARD_WEIGHT
}

fn density<'r>(
    kernel: &[f32; KERNEL_LEN],
    rigids: impl Iterator<Item = (&'r Rigid, [i32; 2])>,
    junctions: impl Iterator<Item = [i32; 3]>,
    y: i32,
) -> f32 {
    let mut value = 0.0f32;
    for (rigid, offset) in rigids {
        value += rigid.density(kernel, offset, y);
    }
    for offset in junctions {
        value += junction_density(kernel, offset, y);
    }
    value
}

impl ContextSampler for Beardifier {
    fn sample(&self, x: i32, y: i32, z: i32) -> f32 {
        match &self.affected {
            Some(affected) if affected.is_inside([x, y, z]) => self.sample_unchecked(x, y, z),
            _ => 0.0,
        }
    }

    fn is_zero_in(&self, volume: &Volume) -> bool {
        self.affected.as_ref().is_none_or(|affected| !affected.intersects(&covered_by(volume)))
    }

    fn sample_volume(&self, out: &mut [f32], volume: &Volume) {
        out.fill(0.0);
        if self.is_zero_in(volume) {
            return;
        }
        let Some(affected) = &self.affected else {
            return;
        };
        let first = |min: i32, start: i32, step: i32| 0.max(min.wrapping_sub(start)).div_euclid(step);
        let last = |max: i32, start: i32, step: i32, size: i32| (size - 1).min(max.wrapping_sub(start).div_euclid(step));
        let [min_x, max_x] = [
            first(affected.min_x, volume.min_x, volume.step_x),
            last(affected.max_x, volume.min_x, volume.step_x, volume.size_x),
        ];
        let [min_y, max_y] = [
            first(affected.min_y, volume.min_y, volume.step_y),
            last(affected.max_y, volume.min_y, volume.step_y, volume.size_y),
        ];
        let [min_z, max_z] = [
            first(affected.min_z, volume.min_z, volume.step_z),
            last(affected.max_z, volume.min_z, volume.step_z, volume.size_z),
        ];
        let kernel = kernel();
        let mut rigids = Vec::with_capacity(self.rigids.len());
        let mut junctions = Vec::with_capacity(self.junctions.len());
        for z in min_z..=max_z {
            let block_z = volume.block_z(z);
            for x in min_x..=max_x {
                let block_x = volume.block_x(x);
                rigids.clear();
                rigids.extend(
                    self.rigids
                        .iter()
                        .map(|rigid| (rigid, rigid.column_offset(block_x, block_z)))
                        .filter(|(rigid, offset)| rigid.reaches_column(*offset)),
                );
                junctions.clear();
                junctions.extend(
                    self.junctions
                        .iter()
                        .map(|junction| junction_column_offset(junction, block_x, block_z))
                        .filter(junction_reaches_column),
                );
                if rigids.is_empty() && junctions.is_empty() {
                    continue;
                }
                for y in min_y..=max_y {
                    out[volume.index(x, y, z)] =
                        density(kernel, rigids.iter().copied(), junctions.iter().copied(), volume.block_y(y));
                }
            }
        }
    }
}

fn covered_by(volume: &Volume) -> BoundingBox {
    BoundingBox::new(volume.min_x, volume.min_y, volume.min_z, volume.max_x(), volume.max_y(), volume.max_z())
}

fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let distance_squared = dx * dx + dy * dy + dz * dz;
    if distance_squared >= MAX_BURY_DISTANCE_SQUARED {
        0.0
    } else {
        1.0 - distance_squared.sqrt() / MAX_BURY_DISTANCE
    }
}

fn beard(kernel: &[f32; KERNEL_LEN], dx: i32, dy: i32, dz: i32, y_to_ground: i32) -> f32 {
    let [xi, yi, zi] = [dx, dy, dz].map(|delta| delta.wrapping_add(KERNEL_RADIUS));
    if !(in_kernel(xi) && in_kernel(yi) && in_kernel(zi)) {
        return 0.0;
    }
    let dy_with_offset = y_to_ground as f32 + 0.5;
    let distance_squared = dx as f32 * dx as f32 + dy_with_offset * dy_with_offset + dz as f32 * dz as f32;
    let value = -dy_with_offset * fast_inv_sqrt(f64::from(distance_squared / 2.0)) as f32 / 2.0;
    value * kernel[kernel_index(xi, yi, zi)]
}

fn within_bury_distance(dx: f32, dz: f32) -> bool {
    dx * dx + dz * dz < MAX_BURY_DISTANCE_SQUARED
}

fn beard_reaches_column(dx: i32, dz: i32) -> bool {
    in_kernel(dx.wrapping_add(KERNEL_RADIUS)) && in_kernel(dz.wrapping_add(KERNEL_RADIUS))
}

fn in_kernel(index: i32) -> bool {
    (0..KERNEL_SIZE).contains(&index)
}

fn kernel_index(xi: i32, yi: i32, zi: i32) -> usize {
    ((zi * KERNEL_SIZE + xi) * KERNEL_SIZE + yi) as usize
}

fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let estimate = f64::from_bits(INVERSE_SQRT_MAGIC.wrapping_sub((x.to_bits() as i64) >> 1) as u64);
    estimate * (1.5 - half * estimate * estimate)
}

pub fn kernel() -> &'static [f32; KERNEL_LEN] {
    static KERNEL: OnceLock<Box<[f32; KERNEL_LEN]>> = OnceLock::new();
    KERNEL.get_or_init(|| {
        let mut kernel = Box::new([0.0f32; KERNEL_LEN]);
        for zi in 0..KERNEL_SIZE {
            for xi in 0..KERNEL_SIZE {
                for yi in 0..KERNEL_SIZE {
                    let [dx, dy, dz] = [f64::from(xi - KERNEL_RADIUS), f64::from(yi - KERNEL_RADIUS) + 0.5, f64::from(zi - KERNEL_RADIUS)];
                    let distance_squared = dx * dx + dy * dy + dz * dz;
                    kernel[kernel_index(xi, yi, zi)] = calcite_math::pow(std::f64::consts::E, -distance_squared / 16.0) as f32;
                }
            }
        }
        kernel
    })
}
