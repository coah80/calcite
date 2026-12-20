use calcite_data::BlockState;

use crate::aquifer::{Aquifer, FluidPicker};
use crate::base_column::NoiseColumn;
use crate::biome::{Biome, BiomeSource};
use crate::blending::{BlendOutput, Blender};
use crate::carver::{self, CarvingMask};
use crate::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use crate::climate::LastResult;
use crate::context::{ContextSampler, SamplerContext, Window};
use crate::definition::SettingsDef;
use crate::providers::GeneratorShape;
use crate::random_state::RandomState;
use crate::retrogen::finish_terrain;
use crate::sampler::{Density, Layer};
use crate::terrain_builder::TerrainBuilder;
use crate::volume::Volume;

pub struct NoiseGenerator {
    settings: &'static SettingsDef,
    pub(crate) fluid_picker: FluidPicker,
}

pub struct NoiseChunk<'c> {
    pub(crate) state: &'c RandomState,
    pub(crate) samplers: SamplerContext<'c>,
    pub(crate) terrain: NoiseTerrain,
}

pub(crate) struct NoiseTerrain {
    pub(crate) volume: Volume,
    pub(crate) aquifer: Aquifer,
    density: Density,
    column_max_ys: Vec<i32>,
}

impl Drop for NoiseChunk<'_> {
    fn drop(&mut self) {
        self.samplers.give(std::mem::take(&mut self.terrain.density.samples));
        self.state.release_context(std::mem::take(&mut self.samplers));
    }
}

impl NoiseChunk<'_> {
    pub fn volume(&self) -> &Volume {
        &self.terrain.volume
    }

    pub fn prepare_column(&mut self, x: i32, z: i32, column: &mut NoiseColumn) {
        self.terrain.prepare_column(self.state, &mut self.samplers, x, z, column);
    }
}

impl NoiseTerrain {
    fn column_max_y(&self, x: i32, z: i32) -> i32 {
        self.column_max_ys[(x + z * self.volume.size_x) as usize]
    }

    pub(crate) fn volume_with_blocks(&self) -> Volume {
        let max_index = self.column_max_ys.iter().copied().max().unwrap_or(i32::MIN);
        let max_block_y = self.volume.block_y(max_index);
        let volume = &self.volume;
        Volume::blocks([volume.size_x, (max_block_y - volume.min_y + 1).max(1), volume.size_z], [volume.min_x, volume.min_y, volume.min_z])
    }

    fn find_column_max_y(&mut self, state: &RandomState, samplers: &mut SamplerContext, x: i32, z: i32) -> i32 {
        let (bx, bz) = (self.volume.block_x(x), self.volume.block_z(z));
        for (heights, layer) in self.density.column(x, z).rev() {
            match layer {
                Layer::Uniform(Some(BlockState::AIR)) => continue,
                Layer::Uniform(_) => return heights.end as i32 - 1,
                Layer::Sampled(values) => {
                    for (y, &density) in heights.zip(values).rev() {
                        let pos = [bx, self.volume.block_y(y as i32), bz];
                        if self.aquifer.compute_substance(state, samplers, pos, density.into()) != Some(BlockState::AIR) {
                            return y as i32;
                        }
                    }
                }
            }
        }
        -1
    }

    pub(crate) fn prepare_column(&mut self, state: &RandomState, samplers: &mut SamplerContext, x: i32, z: i32, column: &mut NoiseColumn) {
        let max_index = self.column_max_y(x, z);
        let top = (max_index + 1) as usize;
        column.blocks[top..].fill(Some(BlockState::AIR));
        column.fluid_updates.fill(false);
        column.top_index = max_index;
        let (size_x, size_z) = (self.volume.size_x, self.volume.size_z);
        column.gradient = [
            self.column_max_y((x + 1).min(size_x - 1), z) - self.column_max_y((x - 1).max(0), z),
            self.column_max_y(x, (z + 1).min(size_z - 1)) - self.column_max_y(x, (z - 1).max(0)),
        ];
        let (bx, bz) = (self.volume.block_x(x), self.volume.block_z(z));
        for (mut heights, layer) in self.density.column(x, z) {
            if heights.start >= top {
                break;
            }
            heights.end = heights.end.min(top);
            match layer {
                Layer::Uniform(block) => column.blocks[heights].fill(block),
                Layer::Sampled(values) => {
                    for (y, &density) in heights.zip(values) {
                        let pos = [bx, self.volume.block_y(y as i32), bz];
                        let block = self.aquifer.compute_substance(state, samplers, pos, density.into());
                        column.blocks[y] = block;
                        if block.is_some() && block != Some(BlockState::AIR) && self.aquifer.should_schedule_fluid_update() {
                            column.fluid_updates[y] = true;
                        }
                    }
                }
            }
        }
    }
}

impl NoiseGenerator {
    pub fn new(settings: &'static SettingsDef) -> NoiseGenerator {
        NoiseGenerator { settings, fluid_picker: FluidPicker::new(settings.sea_level, settings.default_fluid) }
    }

    pub fn settings(&self) -> &'static SettingsDef {
        self.settings
    }

    pub fn noise_volume(&self, chunk: &ProtoChunk) -> Option<Volume> {
        let min_y = self.settings.min_y.max(chunk.generation_min_y());
        let height = (self.settings.min_y + self.settings.height).min(chunk.generation_max_y() + 1) - min_y;
        if height <= 0 {
            return None;
        }
        Some(Volume::blocks([16, height, 16], [chunk.min_block_x(), min_y, chunk.min_block_z()]))
    }

    pub(crate) fn noise_chunk_in<'c>(
        &self,
        state: &'c RandomState,
        volume: Volume,
        beardifier: Option<&'c dyn ContextSampler>,
        blending: Option<&'c BlendOutput<'c>>,
    ) -> NoiseChunk<'c> {
        let mut samplers = state.cached_context();
        if let Some(beardifier) = beardifier {
            samplers.set_beardifier(beardifier);
        }
        if let Some(blending) = blending {
            samplers.set_blending(blending.blender, &blending.alpha, &blending.offset);
        }
        let aquifer = Aquifer::new(state, &mut samplers, self.fluid_picker, &volume);
        let density = state.fill_density(&mut samplers, &volume, &aquifer);
        let mut terrain = NoiseTerrain { volume, aquifer, density, column_max_ys: vec![0; (volume.size_x * volume.size_z) as usize] };
        for z in 0..volume.size_z {
            for x in 0..volume.size_x {
                let max_y = terrain.find_column_max_y(state, &mut samplers, x, z);
                terrain.column_max_ys[(x + z * volume.size_x) as usize] = max_y;
            }
        }
        NoiseChunk { state, samplers, terrain }
    }

    pub fn build_terrain(
        &self,
        state: &RandomState,
        (source, last, carver_biomes): (&BiomeSource, &mut LastResult, &mut CarverBiomes),
        (beardifier, blender): (Option<&dyn ContextSampler>, Option<&Blender>),
        chunk: &mut ProtoChunk,
    ) {
        if let Some(volume) = self.noise_volume(chunk) {
            let blending = blender.map(|blender| BlendOutput::new(blender, &volume));
            let mut noise = self.noise_chunk_in(state, volume, beardifier, blending.as_ref());
            let mask = self.carving_mask(state, (source, last, carver_biomes), blender, chunk);
            let NoiseChunk { samplers, terrain, .. } = &mut noise;
            TerrainBuilder::new(state, samplers, terrain.volume_with_blocks(), chunk).fill_chunk(terrain, chunk, mask.as_ref());
        }
        finish_terrain(chunk);
        chunk.prime_heightmaps(&HeightmapKind::FINAL);
        chunk.copy_heightmap(HeightmapKind::WorldSurface, HeightmapKind::WorldSurfaceWg);
        chunk.copy_heightmap(HeightmapKind::OceanFloor, HeightmapKind::OceanFloorWg);
        chunk.set_status(ChunkStatus::Terrain);
    }

    fn carving_mask(
        &self,
        state: &RandomState,
        (source, last, carver_biomes): (&BiomeSource, &mut LastResult, &mut CarverBiomes),
        blender: Option<&Blender>,
        chunk: &ProtoChunk,
    ) -> Option<CarvingMask> {
        let anchors = state.anchors();
        let protected = if chunk.is_upgrading() { 0 } else { carver::PROTECTED_BLOCKS_ON_TOP };
        let min_y = anchors.min_y.max(chunk.generation_min_y()) + 1;
        let max_y = (anchors.min_y + anchors.depth - 1).min(chunk.generation_max_y()) - protected;
        let mut carver_biome = |quart: [i32; 3]| {
            let key = [quart[0] >> 2, quart[2] >> 2];
            carver_biomes.0.get(key).unwrap_or_else(|| {
                let biome = source.noise_biome(state, quart, last);
                carver_biomes.0.insert(key, biome);
                biome
            })
        };
        let mut mask = carver::carve(state.seed(), &anchors, [min_y, max_y], &mut carver_biome, [chunk.x(), chunk.z()]);
        if let Some(filter) = blender.and_then(Blender::carving_filter) {
            mask.apply_filter(|x, y, z| filter.test(x, y, z));
        }
        (!mask.is_empty()).then_some(mask)
    }

    pub fn shape(&self) -> GeneratorShape {
        GeneratorShape {
            min_y: self.settings.min_y,
            height: self.settings.height,
            sea_level: self.settings.sea_level,
            legacy_random_source: self.settings.legacy_random_source,
        }
    }
}

#[derive(Default)]
pub struct CarverBiomes(Window<Biome>);
