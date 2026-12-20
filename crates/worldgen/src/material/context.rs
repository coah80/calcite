use std::sync::{Arc, RwLock};

use crate::biome::Biome;
use crate::biome_manager::BiomeMask;
use crate::chunk::ChunkBiomeView;
use crate::compile::Function;
use crate::context::{Buffer, SamplerContext};
use crate::definition::{Anchor, ConditionDef, material_conditions};
use crate::material::MaterialSystem;
use crate::material::rules::Plan;
use crate::mth::floor_f32;
use crate::noise::VolumePoints;
use crate::random_state::RandomState;
use crate::sampler::YGate;
use crate::volume::Volume;

const BELOW_PRELIMINARY_SURFACE: i32 = 8;

struct OreSlab {
    volume: Option<Volume>,
    gate: Option<YGate>,
    density: Buffer,
    richness: Richness,
}

enum Richness {
    Candidates(Vec<(usize, f32)>),
    Full(Buffer),
}

struct NoiseColumn {
    noise: u16,
    stamp: u64,
    min_y: i32,
    values: Buffer,
}

#[derive(Clone, Copy)]
struct Memo {
    stamp: u64,
    value: f64,
}

pub(crate) struct Context<'r, 'c> {
    pub(crate) system: &'r MaterialSystem,
    state: &'r RandomState,
    samplers: &'r mut SamplerContext<'c>,
    biomes: ChunkBiomeView,
    expected: Volume,
    expected_2d: Volume,
    preliminary: Option<Buffer>,
    pub(super) plan: Plan,
    pub(super) biome_masks: Arc<[BiomeMask]>,
    ore_slabs: Vec<OreSlab>,
    xz_stamp: u64,
    pub(super) block_x: i32,
    pub(super) block_z: i32,
    pub(super) gradient_x: i32,
    pub(super) gradient_z: i32,
    pub(super) surface_depth: i32,
    surface_secondary: Memo,
    min_surface_level: (u64, i32),
    pub(super) block_y: i32,
    pub(super) water_height: i32,
    pub(super) stone_below: i32,
    pub(super) stone_above: i32,
    pub(super) bottom_y: i32,
    pub(super) pending_ores: Vec<usize>,
    biome: Option<Biome>,
    noises_2d: Vec<Memo>,
    noises_3d: Vec<NoiseColumn>,
}

fn biome_masks() -> Arc<[BiomeMask]> {
    static MASKS: RwLock<Option<(u64, Arc<[BiomeMask]>)>> = RwLock::new(None);
    let generation = calcite_data::tag_generation();
    if let Some((built, masks)) = &*MASKS.read().expect("the biome mask lock is never poisoned")
        && *built == generation
    {
        return Arc::clone(masks);
    }
    let masks: Arc<[BiomeMask]> = material_conditions()
        .iter()
        .map(|condition| match condition {
            ConditionDef::Biome(biomes) => BiomeMask::of(biomes.members().iter().copied()),
            _ => BiomeMask::empty(),
        })
        .collect();
    *MASKS.write().expect("the biome mask lock is never poisoned") = Some((generation, Arc::clone(&masks)));
    masks
}

impl Drop for Context<'_, '_> {
    fn drop(&mut self) {
        for slab in self.ore_slabs.drain(..) {
            self.samplers.give(slab.density);
            if let Richness::Full(buffer) = slab.richness {
                self.samplers.give(buffer);
            }
        }
        for buffer in self.noises_3d.drain(..).map(|column| column.values).chain(self.preliminary.take()) {
            self.samplers.give(buffer);
        }
    }
}

impl<'r, 'c> Context<'r, 'c> {
    pub(crate) fn new(
        system: &'r MaterialSystem,
        state: &'r RandomState,
        samplers: &'r mut SamplerContext<'c>,
        biomes: ChunkBiomeView,
        expected: Volume,
        possible: &BiomeMask,
    ) -> Context<'r, 'c> {
        let biome_masks = biome_masks();
        let plan = Plan::new(system, &biome_masks, possible);
        let unset = Memo { stamp: 0, value: 0.0 };
        let noise_count = system.condition_noises.len();
        let mut context = Context {
            system,
            state,
            samplers,
            biomes,
            expected,
            expected_2d: Volume::stepped([expected.size_x, 1, expected.size_z], [expected.min_x, 0, expected.min_z], [expected.step_x, 1, expected.step_z]),
            preliminary: None,
            plan,
            biome_masks,
            ore_slabs: Vec::with_capacity(system.ore_veins.len()),
            xz_stamp: 0,
            block_x: 0,
            block_z: 0,
            gradient_x: 0,
            gradient_z: 0,
            surface_depth: 0,
            surface_secondary: unset,
            min_surface_level: (0, 0),
            block_y: 0,
            water_height: 0,
            stone_below: 0,
            stone_above: 0,
            bottom_y: 0,
            pending_ores: Vec::new(),
            biome: None,
            noises_2d: vec![unset; noise_count],
            noises_3d: Vec::new(),
        };
        for vein in &system.ore_veins {
            let slab = context.ore_slab(vein.density, vein.richness);
            context.ore_slabs.push(slab);
        }
        context
    }

    fn ore_slab(&mut self, density: Function, richness: Function) -> OreSlab {
        let expected = self.expected;
        let gate = self.state.y_gate(density, [expected.min_y, expected.max_y()]);
        let volume = match gate {
            None => Some(expected),
            Some(YGate { inside: None, .. }) => None,
            Some(YGate { inside: Some([low, high]), .. }) => {
                let (low, high) = (low.max(expected.min_y), high.min(expected.max_y()));
                (low <= high).then(|| Volume::blocks([expected.size_x, high - low + 1, expected.size_z], [expected.min_x, low, expected.min_z]))
            }
        };
        let mut slab = OreSlab {
            volume,
            gate,
            density: Buffer::default(),
            richness: Richness::Candidates(Vec::new()),
        };
        let Some(volume) = volume else { return slab };
        slab.density = self.samplers.take(volume.len());
        self.state.sample_volume(self.samplers, density, &mut slab.density, &volume);
        if self.state.can_sample_cached(self.samplers, richness, &volume) {
            let mut candidates = Vec::new();
            for (index, &value) in slab.density.iter().enumerate() {
                if value <= 0.0 {
                    continue;
                }
                let column = index as i32 / volume.size_y;
                let x = volume.block_x(column / volume.size_z);
                let y = volume.block_y(index as i32 % volume.size_y);
                let z = volume.block_z(column % volume.size_z);
                candidates.push((index, self.state.sample(self.samplers, richness, x, y, z)));
            }
            slab.richness = Richness::Candidates(candidates);
        } else {
            let mut buffer = self.samplers.take(volume.len());
            self.state.sample_volume(self.samplers, richness, &mut buffer, &volume);
            slab.richness = Richness::Full(buffer);
        }
        slab
    }

    pub(crate) fn samplers(&mut self) -> &mut SamplerContext<'c> {
        self.samplers
    }

    pub(crate) fn update_xz(&mut self, block_x: i32, block_z: i32, gradient_x: i32, gradient_z: i32) {
        self.xz_stamp += 1;
        self.block_x = block_x;
        self.block_z = block_z;
        self.gradient_x = gradient_x;
        self.gradient_z = gradient_z;
        self.surface_depth = self.system.surface_depth(block_x, block_z);
    }

    pub(crate) fn update_y(&mut self, (stone_above, stone_below): (i32, i32), water_height: i32, [block_y, bottom_y]: [i32; 2]) {
        self.bottom_y = bottom_y;
        self.biome = None;
        self.block_y = block_y;
        self.water_height = water_height;
        self.stone_below = stone_below;
        self.stone_above = stone_above;
    }

    pub(super) fn surface_secondary(&mut self) -> f64 {
        if self.surface_secondary.stamp != self.xz_stamp {
            self.surface_secondary = Memo {
                stamp: self.xz_stamp,
                value: self.system.surface_secondary(self.block_x, self.block_z),
            };
        }
        self.surface_secondary.value
    }

    pub(super) fn biome(&mut self) -> Biome {
        if let Some(biome) = self.biome {
            return biome;
        }
        let biome = self.biomes.biome(self.block_x, self.block_y, self.block_z);
        self.biome = Some(biome);
        biome
    }

    pub(super) fn biome_at(&self, y: i32) -> Biome {
        self.biomes.biome(self.block_x, y, self.block_z)
    }

    pub(crate) fn min_surface_level(&mut self) -> i32 {
        if self.min_surface_level.0 != self.xz_stamp {
            let function = self.system.preliminary_surface;
            let level = match self.expected_2d.index_of_block(self.block_x, 0, self.block_z) {
                Some(index) => {
                    if self.preliminary.is_none() {
                        let mut buffer = self.samplers.take(self.expected_2d.len());
                        self.state.sample_volume(self.samplers, function, &mut buffer, &self.expected_2d);
                        self.preliminary = Some(buffer);
                    }
                    self.preliminary.as_ref().expect("the buffer is filled")[index]
                }
                None => self.state.sample(self.samplers, function, self.block_x, 0, self.block_z),
            };
            let min = floor_f32(level) + self.surface_depth - BELOW_PRELIMINARY_SURFACE;
            self.min_surface_level = (self.xz_stamp, min);
        }
        self.min_surface_level.1
    }

    pub(super) fn noise(&mut self, noise: u16, is_3d: bool, low: i32) -> f64 {
        let index = usize::from(noise);
        let sampler = self.system.condition_noises[index].as_ref().expect("every reachable noise is prepared");
        if !is_3d {
            let memo = &mut self.noises_2d[index];
            if memo.stamp != self.xz_stamp {
                memo.stamp = self.xz_stamp;
                memo.value = f64::from(sampler.get(f64::from(self.block_x), 0.0, f64::from(self.block_z)));
            }
            return memo.value;
        }
        let column = match self.noises_3d.iter_mut().find(|column| column.noise == noise) {
            Some(column) => column,
            None => {
                self.noises_3d.push(NoiseColumn { noise, stamp: 0, min_y: 0, values: Buffer::default() });
                self.noises_3d.last_mut().expect("the noise column was inserted")
            }
        };
        if column.stamp != self.xz_stamp || (self.block_y - column.min_y) as usize >= column.values.len() {
            column.stamp = self.xz_stamp;
            column.min_y = low;
            let volume = Volume::blocks([1, self.block_y - low + 1, 1], [self.block_x, low, self.block_z]);
            self.samplers.give(std::mem::take(&mut column.values));
            column.values = self.samplers.take(volume.len());
            column.values.fill(0.0);
            let points = VolumePoints { volume: &volume, mask: None };
            sampler.add_to_volume(&mut column.values, &points, [1.0; 2], 1.0, &mut self.samplers.noise_scratch);
        }
        f64::from(column.values[(self.block_y - column.min_y) as usize])
    }

    pub(super) fn highest_ore_in(&mut self, vein: usize, [low, high]: [i32; 2]) -> Option<i32> {
        let (x, z) = (self.block_x, self.block_z);
        let held = self.ore_slabs[vein].volume.and_then(|volume| {
            let bottom = volume.index_of_block(x, volume.min_y, z)?;
            let (first, last) = (low.max(volume.min_y), high.min(volume.max_y()));
            (first <= last).then_some((volume.min_y, bottom, [first, last]))
        });
        let Some((min_y, bottom, [first, last])) = held else {
            return (low..=high).rev().find(|&y| self.ore_density_at(vein, y) > 0.0);
        };
        if let Some(y) = (last + 1..=high).rev().find(|&y| self.ore_density_at(vein, y) > 0.0) {
            return Some(y);
        }
        let column = &self.ore_slabs[vein].density[bottom..];
        if let Some(y) = (first..=last).rev().find(|&y| column[(y - min_y) as usize] > 0.0) {
            return Some(y);
        }
        (low..first).rev().find(|&y| self.ore_density_at(vein, y) > 0.0)
    }

    pub(super) fn ore_density_at(&mut self, vein: usize, y: i32) -> f32 {
        let (x, z) = (self.block_x, self.block_z);
        let slab = &self.ore_slabs[vein];
        if let Some(gate) = slab.gate && !gate.holds(y) {
            return gate.outside;
        }
        if let Some(index) = slab.volume.and_then(|volume| volume.index_of_block(x, y, z)) {
            return slab.density[index];
        }
        self.state.sample(self.samplers, self.system.ore_veins[vein].density, x, y, z)
    }

    pub(super) fn ore_richness(&mut self, vein: usize) -> f32 {
        let slab = &self.ore_slabs[vein];
        let Some(index) = slab.volume.and_then(|v| v.index_of_block(self.block_x, self.block_y, self.block_z)) else {
            return self.sample(self.system.ore_veins[vein].richness);
        };
        match &slab.richness {
            Richness::Full(buffer) => buffer[index],
            Richness::Candidates(values) => {
                let slot = values.binary_search_by_key(&index, |&(i, _)| i).expect("only ore candidates read richness");
                values[slot].1
            }
        }
    }

    pub(super) fn sample(&mut self, function: Function) -> f32 {
        self.state.sample(self.samplers, function, self.block_x, self.block_y, self.block_z)
    }

    pub(super) fn resolve(&self, anchor: Anchor) -> i32 {
        self.state.anchors().resolve(anchor)
    }
}
