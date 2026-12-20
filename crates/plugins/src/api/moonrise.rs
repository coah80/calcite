use std::collections::HashSet;
use std::path::PathBuf;

use calcite_data::{Block, BlockState};

use super::location::illegal;
use super::registry::blocks::CHUNK;
use super::registry::game::{BIOME, HOLDER};
use super::worlds::LEVEL;
use super::{MINECRAFT_SERVER, scheduler};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const CHUNK_SYSTEM_LEVEL: &str = "ca/spottedleaf/moonrise/patches/chunk_system/level/ChunkSystemServerLevel";
pub(super) const CHUNK_SCHEDULER: &str = "ca/spottedleaf/moonrise/patches/chunk_system/scheduling/ChunkTaskScheduler";
pub(super) const HOLDER_MANAGER: &str = "ca/spottedleaf/moonrise/patches/chunk_system/scheduling/ChunkHolderManager";
pub(super) const NEW_HOLDER: &str = "ca/spottedleaf/moonrise/patches/chunk_system/scheduling/NewChunkHolder";
pub(super) const AREA_LOCK: &str = "ca/spottedleaf/concurrentutil/lock/ReentrantAreaLock";
pub(super) const AREA_NODE: &str = "ca/spottedleaf/concurrentutil/lock/ReentrantAreaLock$Node";
pub(super) const LOAD_QUEUE: &str = "ca/spottedleaf/concurrentutil/executor/thread/BalancedPrioritisedThreadPool$OrderedStreamGroup$Queue";
pub(super) const PRIORITISED_TASK: &str = "ca/spottedleaf/concurrentutil/executor/PrioritisedExecutor$PrioritisedTask";
pub(super) const PRIORITY: &str = "ca/spottedleaf/concurrentutil/util/Priority";
pub(super) const PLATFORM_HOOKS: &str = "ca/spottedleaf/moonrise/common/PlatformHooks";
pub(super) const REGION_IO: &str = "ca/spottedleaf/moonrise/patches/chunk_system/io/MoonriseRegionFileIO";
pub(super) const REGION_TYPE: &str = "ca/spottedleaf/moonrise/patches/chunk_system/io/MoonriseRegionFileIO$RegionFileType";
pub(super) const NO_COPY_NBT: &str = "ca/spottedleaf/moonrise/patches/chunk_system/io/MoonriseRegionFileIO$NoCopyNBTData";
pub(super) const CANCELLABLE: &str = "ca/spottedleaf/concurrentutil/executor/Cancellable";

pub(super) const CHUNK_CACHE: &str = "net/minecraft/server/level/ServerChunkCache";
pub(super) const CHUNK_MAP: &str = "net/minecraft/server/level/ChunkMap";
pub(super) const CHUNK_ACCESS: &str = "net/minecraft/world/level/chunk/ChunkAccess";
pub(super) const LEVEL_HEIGHT: &str = "net/minecraft/world/level/LevelHeightAccessor";
pub(crate) const CHUNK_POS: &str = "net/minecraft/world/level/ChunkPos";
pub(super) const CHUNK_STATUS: &str = "net/minecraft/world/level/chunk/status/ChunkStatus";
pub(super) const HEIGHTMAP: &str = "net/minecraft/world/level/levelgen/Heightmap";
pub(super) const HEIGHTMAP_TYPES: &str = "net/minecraft/world/level/levelgen/Heightmap$Types";
pub(crate) const OPAQUE_PREDICATE: &str = "net/minecraft/world/level/levelgen/Heightmap$OpaquePredicate";
pub(super) const BIT_STORAGE: &str = "net/minecraft/util/BitStorage";
pub(super) const SIMPLE_BIT_STORAGE: &str = "net/minecraft/util/SimpleBitStorage";
pub(super) const SIMPLE_BIT_EXC: &str = "net/minecraft/util/SimpleBitStorage$InitializationException";
pub(super) const PALETTED_CONTAINER: &str = "net/minecraft/world/level/chunk/PalettedContainer";
pub(super) const PALETTED_RO: &str = "net/minecraft/world/level/chunk/PalettedContainerRO";
pub(super) const QUART_POS: &str = "net/minecraft/core/QuartPos";
pub(super) const DIMENSION_TYPE: &str = "net/minecraft/world/level/dimension/DimensionType";
pub(super) const BIOME_MANAGER: &str = "net/minecraft/world/level/biome/BiomeManager";
pub(super) const BIOME_RESOLVER: &str = "net/minecraft/world/level/biome/BiomeResolver";
pub(super) const GRASS_MODIFIER: &str = "net/minecraft/world/level/biome/BiomeSpecialEffects$GrassColorModifier";
pub(super) const FLUIDS: &str = "net/minecraft/world/level/material/Fluids";
pub(super) const FLUID: &str = "net/minecraft/world/level/material/Fluid";
pub(super) const FLOWING_FLUID: &str = "net/minecraft/world/level/material/FlowingFluid";
pub(super) const FLUID_STATE: &str = "net/minecraft/world/level/material/FluidState";
pub(super) const EMPTY_BLOCK_GETTER: &str = "net/minecraft/world/level/EmptyBlockGetter";
pub(super) const CHUNK_READ_EXC: &str = "net/minecraft/world/level/chunk/storage/SerializableChunkData$ChunkReadException";
pub(super) const BELOW_ZERO_RETROGEN: &str = "net/minecraft/world/level/levelgen/BelowZeroRetrogen";

const SHADED: &str = "ca/spottedleaf/moonrise/libs/";

fn unshaded(class: &str) -> &str {
    class.strip_prefix(SHADED).unwrap_or(class)
}

pub(super) fn native(class: &str) -> bool {
    let raw = unshaded(class);
    matches!(
        raw,
        CHUNK_SYSTEM_LEVEL
            | CHUNK_SCHEDULER
            | HOLDER_MANAGER
            | NEW_HOLDER
            | AREA_LOCK
            | AREA_NODE
            | LOAD_QUEUE
            | PRIORITISED_TASK
            | PRIORITY
            | PLATFORM_HOOKS
            | REGION_IO
            | REGION_TYPE
            | NO_COPY_NBT
            | CANCELLABLE
            | CHUNK_CACHE
            | CHUNK_MAP
            | CHUNK_ACCESS
            | LEVEL_HEIGHT
            | CHUNK_POS
            | CHUNK_STATUS
            | HEIGHTMAP
            | HEIGHTMAP_TYPES
            | OPAQUE_PREDICATE
            | BIT_STORAGE
            | SIMPLE_BIT_STORAGE
            | SIMPLE_BIT_EXC
            | PALETTED_CONTAINER
            | PALETTED_RO
            | QUART_POS
            | DIMENSION_TYPE
            | BIOME_MANAGER
            | BIOME_RESOLVER
            | GRASS_MODIFIER
            | FLUIDS
            | FLUID
            | FLOWING_FLUID
            | FLUID_STATE
            | EMPTY_BLOCK_GETTER
            | CHUNK_READ_EXC
            | BELOW_ZERO_RETROGEN
    )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    let name = unshaded(name);
    let target = unshaded(target);
    if name == target && native(name) {
        return true;
    }
    matches!(
        (name, target),
        (LEVEL, CHUNK_SYSTEM_LEVEL | LEVEL_HEIGHT)
            | (CHUNK, CHUNK_ACCESS | LEVEL_HEIGHT)
            | (CHUNK_ACCESS, LEVEL_HEIGHT)
            | (PALETTED_CONTAINER, PALETTED_RO)
            | (SIMPLE_BIT_STORAGE, BIT_STORAGE)
            | (FLOWING_FLUID, FLUID)
            | (EMPTY_BLOCK_GETTER, "net/minecraft/world/level/BlockGetter")
            | (OPAQUE_PREDICATE, "java/util/function/Predicate")
            | (
                CHUNK_READ_EXC | SIMPLE_BIT_EXC,
                "java/lang/RuntimeException" | "java/lang/Exception" | "java/lang/Throwable"
            )
    )
}

const STATUSES: [&str; 12] = [
    "EMPTY",
    "STRUCTURE_STARTS",
    "STRUCTURE_REFERENCES",
    "BIOMES",
    "NOISE",
    "SURFACE",
    "CARVERS",
    "FEATURES",
    "INITIALIZE_LIGHT",
    "LIGHT",
    "SPAWN",
    "FULL",
];

fn status_rank(name: &str) -> usize {
    STATUSES.iter().position(|&s| s == name).unwrap_or(0)
}

fn chunk_pos_pack(x: i32, z: i32) -> i64 {
    (i64::from(x as u32)) | (i64::from(z as u32) << 32)
}

fn bit_storage_slot(bits: usize, size: usize, index: i32) -> Result<(usize, usize, u64)> {
    let idx = usize::try_from(index).map_err(|_| Fault::new("java/lang/IndexOutOfBoundsException", index.to_string()))?;
    if idx >= size {
        return Err(Fault::new("java/lang/IndexOutOfBoundsException", idx.to_string()));
    }
    let per_long = 64 / bits.max(1);
    let cell = idx / per_long;
    let offset = (idx - cell * per_long) * bits;
    let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
    Ok((cell, offset, mask))
}

pub(super) fn biome_grass_modifier(key: &str) -> &'static str {
    match key {
        "minecraft:swamp" | "minecraft:mangrove_swamp" => "SWAMP",
        "minecraft:dark_forest" | "minecraft:pale_garden" => "DARK_FOREST",
        _ => "NONE",
    }
}

impl Execution<'_> {
    pub(super) fn fluid_state_value(&mut self, state: BlockState) -> Result<Value> {
        let fluid = state.fluid_state();
        let kind = if fluid.is_empty() {
            "EMPTY"
        } else if fluid.kind().is_water() {
            if fluid.is_source() { "WATER" } else { "FLOWING_WATER" }
        } else if fluid.kind().is_lava() {
            if fluid.is_source() { "LAVA" } else { "FLOWING_LAVA" }
        } else {
            "EMPTY"
        };
        self.named(FLUID_STATE, kind)
    }

    fn biome_holder(&mut self, key: &str) -> Result<Value> {
        let biome = self.named(BIOME, key)?;
        self.named_holder("minecraft:worldgen/biome", key, biome)
    }

    fn loaded_level_chunk(&mut self, level: Value, index: usize, x: i32, z: i32) -> Result<Value> {
        let _ = self.server_mut()?.load_chunk(index, x, z, false);
        let Some(snap) = self.server_mut()?.snapshot(index, x, z) else {
            return Ok(Value::Null);
        };
        let chunk = self.allocate(CHUNK, Data::Chunk(snap))?;
        self.put(chunk, "world", level)?;
        self.put(chunk, "x", Value::Int(x))?;
        self.put(chunk, "z", Value::Int(z))?;
        Ok(chunk)
    }

    pub(super) fn moonrise_field(&mut self, field: Member<'_>) -> Result<Option<Value>> {
        let raw = unshaded(field.class);
        let value = match (raw, field.name) {
            (CHUNK_STATUS, "CODEC") | (BELOW_ZERO_RETROGEN, "CODEC") => {
                self.named(super::codecs::CODEC, raw)?
            }
            (CHUNK_STATUS, name) if STATUSES.contains(&name) => self.named(CHUNK_STATUS, name)?,
            (HEIGHTMAP_TYPES | PRIORITY | REGION_TYPE | GRASS_MODIFIER, name)
                if super::enums::variants(raw).is_some_and(|v| v.contains(&name)) =>
            {
                self.enum_value(raw, name)?
            }
            (FLUIDS, "EMPTY") => self.named(FLUID, "EMPTY")?,
            (FLUIDS, "WATER" | "FLOWING_WATER" | "LAVA" | "FLOWING_LAVA") => self.named(FLOWING_FLUID, field.name)?,
            (EMPTY_BLOCK_GETTER, "INSTANCE") => self.named(EMPTY_BLOCK_GETTER, "INSTANCE")?,
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn chunk_sections(&mut self, chunk: Value) -> Result<Value> {
        let level = self.field(chunk, "world");
        let index = self.level_index(level)?;
        let world = self.server()?.world(index).ok_or_else(|| illegal("world unloaded"))?;
        let x = self.field(chunk, "x").int()?;
        let z = self.field(chunk, "z").int()?;
        let count = world.height / 16;
        let has_snap = self.snapshot_of(chunk).is_some();
        let mut sections = Vec::with_capacity(count as usize);
        for i in 0..count {
            let section = self.chunk_handle(super::registry::blocks::SECTION, level, x, z)?;
            self.put(section, "y", Value::Int((world.min_y >> 4) + i))?;
            self.put(section, "sectionIndex", Value::Int(i))?;
            if has_snap {
                self.put(section, "chunk", chunk)?;
            }
            sections.push(section);
        }
        self.allocate(&format!("[L{};", super::registry::blocks::SECTION), Data::Values(sections))
    }

    fn container_get(&mut self, container: Value, index: i32) -> Result<Value> {
        let mode = self.text(self.field(container, "mode"))?.to_owned();
        let sec = self.field(container, "section").int()?;
        let chunk = self.field(container, "chunk");
        if mode == "blocks" {
            let x = index & 15;
            let z = (index >> 4) & 15;
            let y = (index >> 8) & 15;
            if let Some(snap) = self.snapshot_of(chunk) {
                let id = snap.block_state_id([x, snap.min_y() + sec * 16 + y, z]);
                let state = BlockState::from_id(id).or_else(|| BlockState::from_id(0)).ok_or_else(|| illegal("invalid block state"))?;
                return self.native_state(state);
            }
            let level = self.field(container, "world");
            let world_idx = self.level_index(level)?;
            let cx = self.field(container, "x").int()?;
            let cz = self.field(container, "z").int()?;
            let y_abs = self.field(container, "y").int()? * 16 + y;
            let state = self.visible_block(world_idx, [(cx << 4) + x, y_abs, (cz << 4) + z])?
                .and_then(|b| BlockState::from_id(b.id))
                .or_else(|| BlockState::from_id(0))
                .ok_or_else(|| illegal("invalid block state"))?;
            self.native_state(state)
        } else {
            let qx = (index & 3) as usize;
            let qz = ((index >> 2) & 3) as usize;
            let qy = ((index >> 4) & 3) as usize;
            let key = self
                .snapshot_of(chunk)
                .and_then(|snap| snap.quart_biome(sec as usize, qx, qy, qz))
                .unwrap_or("minecraft:plains");
            self.biome_holder(key)
        }
    }

    fn container_maybe_has(&mut self, container: Value, predicate: Value) -> Result<bool> {
        let mode = self.text(self.field(container, "mode"))?.to_owned();
        let sec = self.field(container, "section").int()?;
        let chunk = self.field(container, "chunk");
        if mode == "blocks" {
            let Some(snap) = self.snapshot_of(chunk) else {
                return Ok(true);
            };
            let sec_y = (snap.min_y() >> 4) + sec;
            if snap.empty(sec_y) {
                let air = Block::from_name("minecraft:air").ok_or_else(|| illegal("missing air"))?.default_state();
                let value = self.native_state(air)?;
                return Ok(self.virtual_call(predicate, "test", "(Ljava/lang/Object;)Z", &[value])?.truth());
            }
            let base_y = snap.min_y() + sec * 16;
            let mut seen = HashSet::new();
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let id = snap.block_state_id([x, base_y + y, z]);
                        if seen.insert(id) {
                            let state = BlockState::from_id(id).ok_or_else(|| illegal("invalid block state"))?;
                            let value = self.native_state(state)?;
                            if self.virtual_call(predicate, "test", "(Ljava/lang/Object;)Z", &[value])?.truth() {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
            Ok(false)
        } else {
            let Some(snap) = self.snapshot_of(chunk) else {
                let holder = self.biome_holder("minecraft:plains")?;
                return Ok(self.virtual_call(predicate, "test", "(Ljava/lang/Object;)Z", &[holder])?.truth());
            };
            let mut seen = HashSet::new();
            for qy in 0..4 {
                for qz in 0..4 {
                    for qx in 0..4 {
                        let key = snap.quart_biome(sec as usize, qx, qy, qz).unwrap_or("minecraft:plains");
                        if seen.insert(key) {
                            let holder = self.biome_holder(key)?;
                            if self.virtual_call(predicate, "test", "(Ljava/lang/Object;)Z", &[holder])?.truth() {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
            Ok(false)
        }
    }

    pub(super) fn moonrise_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let first = || arg(args, 0);
        let raw_class = unshaded(m.class);
        let result = match (raw_class, m.name) {
            (LEVEL | CHUNK_SYSTEM_LEVEL, "moonrise$getChunkTaskScheduler") => {
                let scheduler = self.new_object(CHUNK_SCHEDULER)?;
                self.put(scheduler, "world", this)?;
                let lock = self.new_object(AREA_LOCK)?;
                let holders = self.new_object(HOLDER_MANAGER)?;
                self.put(holders, "world", this)?;
                let queue = self.new_object(LOAD_QUEUE)?;
                self.put(scheduler, &format!("{CHUNK_SCHEDULER}.schedulingLockArea"), lock)?;
                self.put(scheduler, &format!("{CHUNK_SCHEDULER}.chunkHolderManager"), holders)?;
                self.put(scheduler, &format!("{CHUNK_SCHEDULER}.loadExecutor"), queue)?;
                scheduler
            }
            (LEVEL, "getChunkSource") => {
                let cache = self.new_object(CHUNK_CACHE)?;
                self.put(cache, "world", this)?;
                let map = self.new_object(CHUNK_MAP)?;
                self.put(map, "world", this)?;
                self.put(cache, &format!("{CHUNK_CACHE}.chunkMap"), map)?;
                cache
            }
            (CHUNK_CACHE, "getGenerator") => {
                let world = self.server()?.world(self.level_index(self.field(this, "world"))?).ok_or_else(|| illegal("world unloaded"))?;
                self.named("net/minecraft/world/level/chunk/ChunkGenerator", &world.key)?
            }
            (LEVEL, "dimensionType") => {
                let world = self.server()?.world(self.level_index(this)?).ok_or_else(|| illegal("world unloaded"))?;
                self.named(DIMENSION_TYPE, &world.key)?
            }
            (LEVEL, "getBiomeManager") => {
                let manager = self.new_object(BIOME_MANAGER)?;
                self.put(manager, "world", this)?;
                manager
            }
            (LEVEL, "getUncachedNoiseBiome") => {
                let (qx, qy, qz) = (first()?.int()?, arg(args, 1)?.int()?, arg(args, 2)?.int()?);
                let index = self.level_index(this)?;
                let cx = qx >> 2;
                let cz = qz >> 2;
                let key = if let Some(snap) = self.server_mut()?.snapshot(index, cx, cz) {
                    let sec = ((qy << 2) - snap.min_y()) >> 4;
                    let key = usize::try_from(sec)
                        .ok()
                        .and_then(|s| snap.quart_biome(s, (qx & 3) as usize, (qy & 3) as usize, (qz & 3) as usize));
                    key.unwrap_or("minecraft:plains")
                } else {
                    "minecraft:plains"
                };
                self.biome_holder(key)?
            }
            (MINECRAFT_SERVER, "isSameThread") => (!self.background && self.active_worker().is_none()).into(),
            (MINECRAFT_SERVER, "execute") => {
                if !self.background && self.active_worker().is_none() {
                    self.virtual_call(first()?, "run", "()V", &[])?;
                } else {
                    self.schedule(first()?, 1, None, true, false, scheduler::TASK)?;
                }
                Null
            }
            (AREA_LOCK, "lock") => {
                let node = self.new_object(AREA_NODE)?;
                self.put(node, "x", first()?)?;
                self.put(node, "z", arg(args, 1)?)?;
                node
            }
            (AREA_LOCK, "unlock") => Null,
            (HOLDER_MANAGER, "getChunkHolder") => {
                let level = self.field(this, "world");
                let index = self.level_index(level)?;
                let (x, z) = (first()?.int()?, arg(args, 1)?.int()?);
                let server = self.server()?;
                if server.has_chunk(index, x, z) || server.generated_chunk(index, x, z) {
                    let holder = self.new_object(NEW_HOLDER)?;
                    self.put(holder, "level", level)?;
                    self.put(holder, "x", Int(x))?;
                    self.put(holder, "z", Int(z))?;
                    holder
                } else {
                    Null
                }
            }
            (NEW_HOLDER, "getChunkIfPresentUnchecked") => {
                let level = self.field(this, "level");
                let index = self.level_index(level)?;
                let (x, z) = (self.field(this, "x").int()?, self.field(this, "z").int()?);
                if self.server()?.has_chunk(index, x, z) || self.server()?.generated_chunk(index, x, z) {
                    self.loaded_level_chunk(level, index, x, z)?
                } else {
                    Null
                }
            }
            (LOAD_QUEUE, "createTask") => {
                let task = self.new_object(PRIORITISED_TASK)?;
                self.put(task, "runnable", first()?)?;
                task
            }
            (PRIORITISED_TASK, "queue") => {
                let runnable = self.field(this, "runnable");
                if runnable != Null {
                    self.virtual_call(runnable, "run", "()V", &[])?;
                }
                true.into()
            }
            (PLATFORM_HOOKS, "get") => self.named(PLATFORM_HOOKS, "paper")?,
            (PLATFORM_HOOKS, "scheduleChunkLoad") => {
                let level = first()?;
                let index = self.level_index(level)?;
                let (x, z) = (arg(args, 1)?.int()?, arg(args, 2)?.int()?);
                let consumer = arg(args, 6)?;
                let chunk = self.loaded_level_chunk(level, index, x, z)?;
                self.virtual_call(consumer, "accept", "(Ljava/lang/Object;)V", &[chunk])?;
                Null
            }
            (REGION_IO, "loadDataAsync") => {
                let consumer = arg(args, 4)?;
                self.virtual_call(consumer, "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[Null, Null])?;
                self.new_object(CANCELLABLE)?
            }
            (CANCELLABLE, "cancel") => false.into(),
            (CHUNK_MAP, "upgradeChunkTag") => first()?,
            (LEVEL_HEIGHT, "create") => {
                let obj = self.new_object(LEVEL_HEIGHT)?;
                self.put(obj, "minY", first()?)?;
                self.put(obj, "height", arg(args, 1)?)?;
                obj
            }
            (LEVEL | CHUNK | CHUNK_ACCESS | LEVEL_HEIGHT, "getMinY" | "getHeight") => {
                let is_height = m.name == "getHeight";
                if let Some(snap) = self.snapshot_of(this) {
                    Int(if is_height { snap.height() } else { snap.min_y() })
                } else {
                    let field = if is_height { "height" } else { "minY" };
                    if raw_class == LEVEL_HEIGHT && self.object(this)?.get(field).is_some() {
                        self.field(this, field)
                    } else {
                        let level = if self.vm.heap.class(this).ok() == Some(LEVEL) {
                            this
                        } else {
                            self.field(this, "world")
                        };
                        let world = self
                            .server()?
                            .world(self.level_index(level)?)
                            .ok_or_else(|| illegal("world unloaded"))?;
                        Int(if is_height { world.height } else { world.min_y })
                    }
                }
            }
            (LEVEL | CHUNK | CHUNK_ACCESS | LEVEL_HEIGHT, "getMinSectionY" | "getMaxSectionY" | "getSectionsCount"
                | "getMaxY" | "getSectionIndex" | "getSectionIndexFromSectionY" | "getSectionYFromSectionIndex"
                | "isInsideBuildHeight" | "isOutsideBuildHeight") => {
                let min_y = self.virtual_call(this, "getMinY", "()I", &[])?.int()?;
                let min_section = min_y >> 4;
                match m.name {
                    "getMinSectionY" => Int(min_section),
                    "getSectionIndex" => Int((first()?.int()? >> 4).wrapping_sub(min_section)),
                    "getSectionIndexFromSectionY" => Int(first()?.int()?.wrapping_sub(min_section)),
                    "getSectionYFromSectionIndex" => Int(first()?.int()?.wrapping_add(min_section)),
                    _ => {
                        let height = self.virtual_call(this, "getHeight", "()I", &[])?.int()?;
                        let max_y = min_y.wrapping_add(height).wrapping_sub(1);
                        match m.name {
                            "getMaxY" => Int(max_y),
                            "getMaxSectionY" => Int(max_y >> 4),
                            "getSectionsCount" => Int((max_y >> 4) - min_section + 1),
                            _ => {
                                let y = match first()? {
                                    Int(y) => y,
                                    pos => self.virtual_call(pos, "getY", "()I", &[])?.int()?,
                                };
                                ((min_y..=max_y).contains(&y) == (m.name == "isInsideBuildHeight")).into()
                            }
                        }
                    }
                }
            }
            (CHUNK | CHUNK_ACCESS, "getPos") => {
                let x = self.field(this, "x");
                let z = self.field(this, "z");
                let pos = self.new_object(CHUNK_POS)?;
                self.put(pos, "x", x)?;
                self.put(pos, "z", z)?;
                pos
            }
            (CHUNK | CHUNK_ACCESS, "getPersistedStatus") => self.named(CHUNK_STATUS, "FULL")?,
            (CHUNK | CHUNK_ACCESS, "getBelowZeroRetrogen") => Null,
            (CHUNK | CHUNK_ACCESS, "hasPrimedHeightmap") => true.into(),
            (CHUNK | CHUNK_ACCESS, "getOrCreateHeightmapUnprimed") => {
                let key = self.text(first()?)?.to_owned();
                let words = self.snapshot_of(this).and_then(|snap| snap.heightmap_raw(&key)).unwrap_or_default();
                let array = self.allocate("[J", Data::Values(words.into_iter().map(Long).collect()))?;
                let heightmap = self.new_object(HEIGHTMAP)?;
                self.put(heightmap, "data", array)?;
                heightmap
            }
            (HEIGHTMAP, "getRawData") => self.field(this, "data"),
            (HEIGHTMAP_TYPES, "getSerializationKey") => self.string(self.text(this)?.to_owned())?,
            (HEIGHTMAP_TYPES, "isOpaque") => {
                let kind = self.text(this)?.to_owned();
                self.allocate(OPAQUE_PREDICATE, Data::Text(kind))?
            }
            (OPAQUE_PREDICATE, "test") => {
                let kind = self.text(this)?.to_owned();
                let id = self.state_id(first()?)?;
                let state = BlockState::from_id(id).ok_or_else(|| illegal("invalid block state"))?;
                let matched = match kind.as_str() {
                    "WORLD_SURFACE" | "WORLD_SURFACE_WG" => !state.is_air(),
                    "OCEAN_FLOOR" | "OCEAN_FLOOR_WG" => state.blocks_motion_in_heightmap(),
                    "MOTION_BLOCKING_NO_LEAVES" => {
                        state.blocks_motion_in_heightmap_no_leaves() || !state.fluid_state().is_empty()
                    }
                    _ => state.blocks_motion_in_heightmap() || !state.fluid_state().is_empty(),
                };
                matched.into()
            }
            (CHUNK_POS, "<init>") => {
                self.put(this, "x", first()?)?;
                self.put(this, "z", arg(args, 1)?)?;
                Null
            }
            (CHUNK_POS, "x" | "getX") => self.field(this, "x"),
            (CHUNK_POS, "z" | "getZ") => self.field(this, "z"),
            (CHUNK_POS, "getMinBlockX") => Int(self.field(this, "x").int()? << 4),
            (CHUNK_POS, "getMinBlockZ") => Int(self.field(this, "z").int()? << 4),
            (CHUNK_POS, "pack") => {
                let x = self.field(this, "x").int()?;
                let z = self.field(this, "z").int()?;
                Long(chunk_pos_pack(x, z))
            }
            (CHUNK_POS, "equals") => {
                let other = first()?;
                (other != Null
                    && self.vm.heap.class(other).ok() == Some(CHUNK_POS)
                    && self.field(this, "x") == self.field(other, "x")
                    && self.field(this, "z") == self.field(other, "z"))
                    .into()
            }
            (CHUNK_POS, "hashCode") => {
                let (x, z) = (self.field(this, "x").int()?, self.field(this, "z").int()?);
                let i = 1664525i32.wrapping_mul(x).wrapping_add(1013904223);
                let j = 1664525i32.wrapping_mul(z ^ -559038737).wrapping_add(1013904223);
                Int(i ^ j)
            }
            (CHUNK_POS, "toString") => {
                let (x, z) = (self.field(this, "x").int()?, self.field(this, "z").int()?);
                self.string(format!("[{x}, {z}]"))?
            }
            (CHUNK_STATUS, "isOrAfter") => {
                let target = self.text(first()?)?;
                let current = self.text(this)?;
                (status_rank(current) >= status_rank(target)).into()
            }
            (super::registry::blocks::SECTION, "getStates" | "getBiomes") => {
                let mode = if m.name == "getStates" { "blocks" } else { "biomes" };
                let container = self.new_object(PALETTED_CONTAINER)?;
                let mode_val = self.string(mode)?;
                self.put(container, "mode", mode_val)?;
                self.put(container, "chunk", self.field(this, "chunk"))?;
                self.put(container, "section", self.field(this, "sectionIndex"))?;
                self.put(container, "world", self.field(this, "world"))?;
                self.put(container, "x", self.field(this, "x"))?;
                self.put(container, "y", self.field(this, "y"))?;
                self.put(container, "z", self.field(this, "z"))?;
                container
            }
            (PALETTED_CONTAINER | PALETTED_RO, "copy") => this,
            (PALETTED_CONTAINER | PALETTED_RO, "get") => self.container_get(this, first()?.int()?)?,
            (PALETTED_CONTAINER | PALETTED_RO, "maybeHas") => self.container_maybe_has(this, first()?)?.into(),
            (SIMPLE_BIT_STORAGE, "<init>") => {
                let bits = first()?.int()?.max(1) as usize;
                let size = arg(args, 1)?.int()?.max(0) as usize;
                let array = if let Some(&raw) = args.get(2) {
                    raw
                } else {
                    let per_long = 64 / bits;
                    let longs = size.div_ceil(per_long);
                    self.allocate("[J", Data::Values(vec![Long(0); longs]))?
                };
                self.put(this, "bits", Int(bits as i32))?;
                self.put(this, "size", Int(size as i32))?;
                self.put(this, "data", array)?;
                Null
            }
            (SIMPLE_BIT_STORAGE | BIT_STORAGE, "get") => {
                let bits = self.field(this, "bits").int()? as usize;
                let size = self.field(this, "size").int()? as usize;
                let (cell, offset, mask) = bit_storage_slot(bits, size, first()?.int()?)?;
                let array = self.field(this, "data");
                let word = self.vm.heap.values(array)?.get(cell).copied().unwrap_or(Long(0)).long()? as u64;
                Int(((word >> offset) & mask) as i32)
            }
            (SIMPLE_BIT_STORAGE | BIT_STORAGE, "set") => {
                let bits = self.field(this, "bits").int()? as usize;
                let size = self.field(this, "size").int()? as usize;
                let (cell, offset, mask) = bit_storage_slot(bits, size, first()?.int()?)?;
                let val = arg(args, 1)?.int()? as u64;
                let array = self.field(this, "data");
                if let Some(slot) = self.vm.heap.values_mut(array)?.get_mut(cell) {
                    let word = slot.long()? as u64;
                    let next = (word & !(mask << offset)) | ((val & mask) << offset);
                    *slot = Long(next as i64);
                }
                Null
            }
            (SIMPLE_BIT_STORAGE | BIT_STORAGE, "getRaw") => self.field(this, "data"),
            (QUART_POS, "fromBlock" | "toSection") => Int(first()?.int()? >> 2),
            (QUART_POS, "toBlock") => Int(first()?.int()? << 2),
            (DIMENSION_TYPE, "minY" | "height" | "logicalHeight" | "hasSkyLight" | "hasCeiling" | "coordinateScale" | "ambientLight" | "hasFixedTime" | "hasEnderDragonFight")
                if let Some((_, kind)) = calcite_data::DimensionType::named(self.text(this)?) => match m.name {
                    "minY" => Int(kind.min_y),
                    "height" => Int(kind.height),
                    "logicalHeight" => Int(kind.logical_height),
                    "hasSkyLight" => kind.has_skylight.into(),
                    "hasCeiling" => kind.has_ceiling.into(),
                    "coordinateScale" => Value::Double(kind.coordinate_scale),
                    "ambientLight" => Value::Float(kind.ambient_light),
                    "hasFixedTime" => kind.has_fixed_time.into(),
                    _ => kind.has_ender_dragon_fight.into(),
                },
            (DIMENSION_TYPE, "hasCeiling") => (self.text(this)? == "minecraft:the_nether").into(),
            (DIMENSION_TYPE, "getStorageFolder") => {
                let key = first()?;
                let root_str = self.text(arg(args, 1)?)?.to_owned();
                let id = self.text(self.field(key, "id"))?.to_owned();
                let (namespace, name) = id.split_once(':').unwrap_or(("minecraft", &id));
                let path = PathBuf::from(&root_str).join("dimensions").join(namespace).join(name);
                self.allocate("java/nio/file/Path", Data::Text(path.to_string_lossy().into_owned()))?
            }
            (BIOME_MANAGER, "obfuscateSeed") => {
                let digest = crate::java::digest::bytes("SHA-256", &first()?.long()?.to_le_bytes())?;
                Value::Long(i64::from_le_bytes(digest[..8].try_into().map_err(|_| Fault::invalid("short digest"))?))
            }
            (BIOME_MANAGER, "withDifferentSource") => {
                let manager = self.new_object(BIOME_MANAGER)?;
                self.put(manager, "world", self.field(this, "world"))?;
                self.put(manager, "resolver", first()?)?;
                manager
            }
            (BIOME_MANAGER, "getBiome") => {
                let [x, y, z] = self.position_from(args)?;
                let (qx, qy, qz) = (x >> 2, y >> 2, z >> 2);
                let resolver = self.field(this, "resolver");
                if resolver != Null {
                    let holder_desc = format!("(III)L{HOLDER};");
                    self.virtual_call(resolver, "getNoiseBiome", &holder_desc, &[Int(qx), Int(qy), Int(qz)])?
                } else {
                    let world = self.field(this, "world");
                    self.moonrise_api(Member::new(LEVEL, "getUncachedNoiseBiome", &format!("(III)L{HOLDER};")), world, &[Int(qx), Int(qy), Int(qz)])?
                        .unwrap_or(Null)
                }
            }
            (CHUNK_ACCESS, "getSections") => self.chunk_sections(this)?,
            (GRASS_MODIFIER, "modifyColor") => {
                let base = arg(args, 2)?.int()?;
                match self.text(this)? {
                    "DARK_FOREST" => Int(((base & 0xFEFEFE) + 0x28340A) >> 1),
                    "SWAMP" => Int(0x6A7039),
                    _ => Int(base),
                }
            }
            (FLUID | FLOWING_FLUID, "defaultFluidState") => {
                let name = self.text(this)?.to_owned();
                self.named(FLUID_STATE, &name)?
            }
            (FLUID_STATE, "isEmpty") => (self.text(this)? == "EMPTY").into(),
            (FLUID_STATE, "getType") => {
                let name = self.text(this)?.to_owned();
                let class = if name == "EMPTY" { FLUID } else { FLOWING_FLUID };
                self.named(class, &name)?
            }
            (FLUID_STATE, "createLegacyBlock") => {
                let name = match self.text(this)? {
                    "WATER" | "FLOWING_WATER" => "minecraft:water",
                    "LAVA" | "FLOWING_LAVA" => "minecraft:lava",
                    _ => "minecraft:air",
                };
                let state = Block::from_name(name).ok_or_else(|| illegal("missing fluid block"))?.default_state();
                self.native_state(state)?
            }
            (CHUNK_READ_EXC, "<init>") => {
                if let Some(&msg) = args.first() {
                    self.put(this, "detailMessage", msg)?;
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
