use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::aquifer::Aquifer;
use crate::compile::{Compiler, Function};
use crate::context::{BufferPool, SamplerContext, WorkerCache};
use crate::definition::SettingsDef;
use crate::material::MaterialSystem;
use crate::mth::floor_f32;
use crate::providers::Generation;
use crate::sampler::{Density, DensityPlan, Program, YGate};
use crate::seeding::{Positional, Seeding};
use crate::volume::Volume;

pub struct SpawnBound {
    pub function: Function,
    pub min: i64,
    pub max: i64,
}

pub struct RandomState {
    seed: i64,
    program: Program,
    density_plan: Option<DensityPlan>,
    router: [Function; 8],
    aquifers: Option<[Function; 6]>,
    aquifer_random: Positional,
    materials: MaterialSystem,
    spawn_target: Vec<Vec<SpawnBound>>,
    anchors: Generation,
    cache_id: u64,
    pools: Mutex<Pools>,
}

#[derive(Default)]
struct Pools {
    available: Vec<BufferPool>,
    contexts: usize,
    idle_since: Option<Instant>,
}

const AQUIFER_RANDOM: &str = "minecraft:aquifer";
const CHUNK_SURFACE_LEVEL: usize = 6;
const FINAL_DENSITY: usize = 7;
const MAX_BUFFER_POOLS: usize = 16;
const IDLE_TRIM: Duration = Duration::from_secs(30);
static NEXT_CACHE_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static WORKER: Cell<WorkerCache> = Cell::default();
}

impl RandomState {
    pub fn new(seed: i64, settings: &SettingsDef) -> RandomState {
        let anchors = Generation { min_y: settings.min_y, depth: settings.height, sea_level: settings.sea_level };
        RandomState::for_level(seed, settings, anchors)
    }

    pub fn for_level(seed: i64, settings: &SettingsDef, anchors: Generation) -> RandomState {
        let seeding = Seeding::new(seed, settings.legacy_random_source);
        let mut compiler = Compiler::new(&seeding, anchors);
        let mut compile = |def| compiler.compile(def);
        let router = settings.router.map(&mut compile);
        let aquifers = settings.aquifers.map(|aquifers| aquifers.map(&mut compile));
        let materials = MaterialSystem::new(&seeding, &mut compiler, settings, router[CHUNK_SURFACE_LEVEL]);
        let spawn_target = settings
            .spawn_target
            .iter()
            .map(|point| point.iter().map(|bound| SpawnBound { function: compiler.compile(bound.function), min: bound.min, max: bound.max }).collect())
            .collect();
        let program = compiler.finish();
        let density_plan = program.density_plan(router[FINAL_DENSITY].node);
        RandomState {
            seed,
            program,
            density_plan,
            router,
            aquifers,
            aquifer_random: seeding.random_factory(AQUIFER_RANDOM),
            materials,
            spawn_target,
            anchors,
            cache_id: NEXT_CACHE_ID.fetch_add(1, Ordering::Relaxed),
            pools: Mutex::default(),
        }
    }

    pub fn cached_context<'c>(&self) -> SamplerContext<'c> {
        let mut pools = self.pools();
        pools.contexts += 1;
        pools.idle_since = None;
        let pool = pools.available.pop().unwrap_or_default();
        drop(pools);
        let mut ctx = SamplerContext::cached_in(pool);
        let worker = WORKER.take();
        if worker.state == self.cache_id {
            ctx.worker = worker;
        } else {
            ctx.worker.state = self.cache_id;
        }
        ctx
    }

    pub fn release_context(&self, mut ctx: SamplerContext) {
        WORKER.set(std::mem::take(&mut ctx.worker));
        let pool = ctx.into_pool();
        let mut pools = self.pools();
        if pools.available.len() < MAX_BUFFER_POOLS {
            pools.available.push(pool);
        }
        pools.contexts -= 1;
        if pools.contexts == 0 {
            pools.idle_since = Some(Instant::now());
        }
    }

    pub fn trim_if_idle(&self) -> bool {
        let mut pools = self.pools();
        if pools.idle_since.is_none_or(|since| since.elapsed() < IDLE_TRIM) {
            return false;
        }
        *pools = Pools::default();
        true
    }

    fn pools(&self) -> std::sync::MutexGuard<'_, Pools> {
        self.pools.lock().expect("no thread panics holding the buffer pools")
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn anchors(&self) -> Generation {
        self.anchors
    }

    pub fn router(&self) -> &[Function; 8] {
        &self.router
    }

    pub fn aquifers(&self) -> Option<&[Function; 6]> {
        self.aquifers.as_ref()
    }

    pub fn climate(&self) -> [Function; 6] {
        [0, 1, 2, 3, 4, 5].map(|index| self.router[index])
    }

    pub fn final_density(&self) -> Function {
        self.router[FINAL_DENSITY]
    }

    pub fn aquifer_random(&self) -> Positional {
        self.aquifer_random
    }

    pub fn spawn_target(&self) -> &[Vec<SpawnBound>] {
        &self.spawn_target
    }

    pub fn materials(&self) -> &MaterialSystem {
        &self.materials
    }

    pub fn sample(&self, ctx: &mut SamplerContext, function: Function, x: i32, y: i32, z: i32) -> f32 {
        self.program.sample(ctx, function.node, x, y, z)
    }

    pub(crate) fn fill_density(&self, ctx: &mut SamplerContext, volume: &Volume, aquifer: &Aquifer) -> Density {
        self.program.fill_density(ctx, self.final_density().node, self.density_plan.as_ref(), volume, aquifer)
    }

    pub(crate) fn can_keep_levels(&self, ctx: &SamplerContext, function: Function) -> bool {
        ctx.worker.state == self.cache_id && !self.program.reads_context(ctx, function.node)
    }

    pub(crate) fn column_level(&self, ctx: &mut SamplerContext, function: Function, quart: [i32; 2]) -> i32 {
        let [x, z] = quart.map(|coordinate| coordinate << 2);
        let shared = self.can_keep_levels(ctx, function) && !ctx.volumes_cover(x, z);
        if shared && let Some(level) = ctx.worker.points.get(quart) {
            return level;
        }
        let level = floor_f32(self.sample(ctx, function, x, 0, z));
        if shared {
            ctx.worker.points.insert(quart, level);
        }
        level
    }

    pub(crate) fn can_sample_cached(&self, ctx: &mut SamplerContext, function: Function, volume: &Volume) -> bool {
        self.program.can_sample_cached(ctx, function.node, volume)
    }

    pub(crate) fn y_gate(&self, function: Function, heights: [i32; 2]) -> Option<YGate> {
        self.program.y_gate(function.node, heights)
    }

    pub fn sample_volume(&self, ctx: &mut SamplerContext, function: Function, out: &mut [f32], volume: &Volume) {
        assert!(out.len() == volume.len(), "the buffer doesn't fit the volume");
        self.program.sample_volume(ctx, function.node, out, volume);
    }
}
