mod changes;
mod generated;
mod packet;
mod region;
mod sync;
mod tasks;
mod view;

use std::cell::Cell;
use std::collections::VecDeque;
use std::mem;

use calcite_data::{BlockState, DimensionType};
use calcite_world::Section;
use calcite_lighting::{
    ChunkSkyLightSources, DataLayer, LevelLightEngine, LightLayer, has_different_light_properties,
};

use super::blocks::Pos;
use super::chunk_map::ChunkMap;
use super::{Level, Slot, World};
use changes::LightChanges;
use sync::Dirty;
use tasks::{BATCH, Task};
use view::ChunkView;

pub use generated::{LightEdits, light_edits};
pub(super) use packet::PacketLight;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Initializing(bool),
    Initialized(bool),
    Lighting,
    Lit,
}

pub struct LevelLight {
    engine: LevelLightEngine,
    sources: crate::world::pos_hash::PosMap<(i32, i32), ChunkSkyLightSources>,
    lent: crate::world::pos_hash::PosMap<(i32, i32), Vec<Section>>,
    min_y: i32,
    tasks: VecDeque<Task>,
    status: crate::world::pos_hash::PosMap<(i32, i32), Status>,
    initialized: Vec<(i32, i32)>,
    held: crate::world::pos_hash::PosSet<(i32, i32)>,
    touched: Vec<(i32, i32)>,
    lit: Vec<(i32, i32)>,
    dirty: Dirty,
    changes: LightChanges,
    version: u64,
    last_brightness: Cell<(Pos, i32, u64, i32)>,
}

impl LevelLight {
    pub fn new(dimension: &DimensionType) -> LevelLight {
        let engine = LevelLightEngine::new(dimension.min_y, dimension.height, dimension.has_skylight);
        let count = (engine.max_light_section() - engine.min_light_section()) as usize;
        LevelLight {
            dirty: Dirty::new(engine.min_light_section(), count),
            engine,
            sources: Default::default(),
            lent: Default::default(),
            min_y: dimension.min_y,
            tasks: VecDeque::new(),
            status: Default::default(),
            initialized: Vec::new(),
            held: Default::default(),
            touched: Vec::new(),
            lit: Vec::new(),
            changes: LightChanges::default(),
            version: 1,
            last_brightness: Cell::new(([0; 3], 0, 0, 0)),
        }
    }

    pub fn engine(&self) -> &LevelLightEngine {
        &self.engine
    }

    fn light_correct(&self, chunk: (i32, i32)) -> bool {
        match self.status.get(&chunk) {
            Some(Status::Initializing(lighted) | Status::Initialized(lighted)) => *lighted,
            Some(Status::Lit) => true,
            Some(Status::Lighting) | None => false,
        }
    }

    fn is_initialized(&self, chunk: (i32, i32)) -> bool {
        !matches!(self.status.get(&chunk), None | Some(Status::Initializing(_)))
    }

    fn is_ticking(&self, slots: &crate::world::pos_hash::PosMap<(i32, i32), Slot>, chunk_map: &ChunkMap, (x, z): (i32, i32)) -> bool {
        chunk_map.is_ticking((x, z))
            && neighborhood(x, z).all(|chunk| {
                matches!(slots.get(&chunk), Some(Slot::Loaded { .. }))
                    && matches!(self.status.get(&chunk), Some(Status::Initialized(_) | Status::Lit))
            })
    }
}

impl World {
    pub fn update_light(&mut self) {
        for level in &mut self.levels {
            level.update_light();
        }
    }

    pub fn has_light_work(&self) -> bool {
        self.levels.iter().any(Level::has_light_work)
    }
}

impl Level {
    pub(super) fn light_loaded(&mut self, x: i32, z: i32) {
        let chunk = match (self.chunks.get(&(x, z)), self.protos.get(&(x, z))) {
            (Some(Slot::Loaded { chunk, .. }), _) => chunk.as_ref(),
            (None, Some(proto)) => &proto.chunk,
            (None, None) => return,
        };
        let mut sources = ChunkSkyLightSources::new(self.dimension_type.min_y);
        sources.fill_from(&ChunkView::of(chunk));
        self.light.sources.insert((x, z), sources);
        let has_sky = self.light.engine.has_sky_light();
        let min_section = self.light.engine.min_light_section();
        let mut tasks = Vec::new();
        for index in 0..chunk.block_light.len().max(chunk.sky_light.len()) {
            let block = chunk.block_light.get(index).and_then(Option::as_ref);
            let sky = chunk.sky_light.get(index).and_then(Option::as_ref).filter(|_| has_sky);
            if block.is_none() && sky.is_none() {
                continue;
            }
            if tasks.is_empty() {
                tasks.push(Task::RetainData((x, z), true));
            }
            let section = [x, min_section + index as i32, z];
            for (layer, saved) in [(LightLayer::Block, block), (LightLayer::Sky, sky)] {
                if let Some(bytes) = saved {
                    tasks.push(Task::QueueData(layer, section, DataLayer::from_shared(bytes.shared())));
                }
            }
        }
        let lighted = chunk.kept.light_correct;
        self.light.status.insert((x, z), Status::Initializing(lighted));
        tasks.push(Task::InitializeLight((x, z)));
        tasks.push(Task::FinishInitialize((x, z), lighted));
        for task in tasks {
            self.submit_light(task);
        }
    }

    pub(super) fn light_block_changed(&mut self, [x, y, z]: Pos, old: BlockState, new: BlockState, emptiness_changed: bool) {
        if emptiness_changed {
            self.submit_light(Task::SectionStatus([x >> 4, y >> 4, z >> 4], new.is_air()));
        }
        if !has_different_light_properties(old, new) {
            return;
        }
        if let Some(Slot::Loaded { chunk, .. }) = self.chunks.get(&(x >> 4, z >> 4))
            && let Some(sources) = self.light.sources.get_mut(&(x >> 4, z >> 4))
        {
            sources.update(&ChunkView::of(chunk), x & 15, y, z & 15);
        }
        self.submit_light(Task::CheckBlock([x, y, z]));
    }

    fn submit_light(&mut self, task: Task) {
        self.light.tasks.push_back(task);
        if self.light.tasks.len() >= BATCH {
            self.run_light_batch();
        }
    }

    fn run_light_batch(&mut self) {
        self.light.run_batch(&self.chunks, &self.protos, &self.chunk_map);
        self.sync_light();
        for chunk in mem::take(&mut self.light.touched) {
            self.mark_unsaved(chunk);
        }
        for chunk in mem::take(&mut self.light.lit) {
            self.chunk_map.light_finished(chunk);
        }
    }

    fn has_light_work(&self) -> bool {
        !self.light.tasks.is_empty() || self.light.engine.has_light_work() || !self.light.initialized.is_empty()
    }

    pub fn update_light(&mut self) {
        loop {
            while !self.light.tasks.is_empty() || self.light.engine.has_light_work() {
                self.run_light_batch();
            }
            if !self.schedule_light_chunks() {
                break;
            }
        }
    }

    fn schedule_light_chunks(&mut self) -> bool {
        let mut scheduled = false;
        for (center_x, center_z) in mem::take(&mut self.light.initialized) {
            for (x, z) in neighborhood(center_x, center_z) {
                let Some(&Status::Initialized(lighted)) = self.light.status.get(&(x, z)) else {
                    continue;
                };
                if self.light.held.contains(&(x, z))
                    || !neighborhood(x, z).all(|chunk| self.light.is_initialized(chunk) && self.has_light_blocks(chunk))
                {
                    continue;
                }
                self.light.status.insert((x, z), Status::Lighting);
                self.mark_unsaved((x, z));
                self.submit_light(Task::LightChunk((x, z), lighted));
                self.submit_light(Task::FinishLightChunk((x, z)));
                scheduled = true;
            }
        }
        scheduled
    }

    pub fn brightness(&self, layer: LightLayer, [x, y, z]: Pos) -> i32 {
        i32::from(self.light.engine.light_value(layer, x, y, z))
    }

    pub fn raw_brightness(&self, pos: Pos, sky_dampen: i32) -> i32 {
        let light = &self.light;
        let (last, last_dampen, version, value) = light.last_brightness.get();
        if version == light.version && last == pos && last_dampen == sky_dampen {
            return value;
        }
        let [x, y, z] = pos;
        let value = light.engine.raw_brightness(x, y, z, sky_dampen);
        light.last_brightness.set((pos, sky_dampen, light.version, value));
        value
    }

    pub fn is_light_ticking(&self, x: i32, z: i32) -> bool {
        self.light.is_ticking(&self.chunks, &self.chunk_map, (x, z))
    }

    pub fn take_light_holders(&mut self) -> Vec<(i32, i32)> {
        self.light.changes.take_holders()
    }

    pub fn take_light_update(&mut self, chunk: (i32, i32), wanted: bool) -> Option<Vec<u8>> {
        let filters = self.light.changes.take_filters(chunk)?;
        wanted.then(|| packet::light_update(&self.light.engine, chunk, &filters))
    }
}

fn neighborhood(x: i32, z: i32) -> impl Iterator<Item = (i32, i32)> {
    (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz)))
}
