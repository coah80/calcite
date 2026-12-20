use std::time::Duration;

use calcite_data::game_rule_ids::SPAWN_MOBS;

use super::chunk_io::{EntityRead, Payload, SaveJob};
use super::chunk_map::{ChunkStatus, KINDS, RULES, Step};
use super::generation::OriginalMobs;
use calcite_nbt::Compound;

use super::loader::load_entities;
use super::proto::Proto;
use super::chunk_link::ChunkLink;
use super::workers::{Background, Crashes};
use super::{Level, LoadedEntities, Slot, World};

const CHUNK_WAIT: Duration = Duration::from_secs(1);
const ENTITY_WAIT: Duration = Duration::from_millis(10);

impl World {
    pub fn receive_background(&mut self) -> Vec<LoadedEntities> {
        while let Some(result) = self.workers.try_next(Crashes::Surface) {
            self.apply_background(result);
        }
        let reads: Vec<EntityRead> = self.io.entity_reads().collect();
        for read in reads {
            self.keep_entity_read(read);
        }
        std::mem::take(&mut self.loaded_entities)
    }

    fn keep_entity_read(&mut self, EntityRead { level, pos, nbt }: EntityRead) {
        if self.levels[level].plugin_events.unloaded { return; }
        let entities = load_entities(nbt, pos.0, pos.1, &self.levels[level].reporter);
        self.loaded_entities.push(LoadedEntities { level, chunk: pos, stored: entities.is_some(), entities: entities.unwrap_or_default() });
    }

    pub fn poll_background(&mut self) -> Option<Vec<LoadedEntities>> {
        let result = self.workers.try_next(Crashes::Surface)?;
        self.apply_background(result);
        Some(self.receive_background())
    }

    pub fn wait_for_entities(&mut self) -> Vec<LoadedEntities> {
        if !self.has_light_work() && let Some(read) = self.io.next_entity_read(ENTITY_WAIT) {
            self.keep_entity_read(read);
        }
        while let Some(result) = self.workers.try_next(Crashes::Surface) {
            self.apply_background(result);
        }
        self.update_light();
        self.update_chunk_maps();
        self.receive_background()
    }

    pub fn wait_for_chunk(&mut self) {
        self.pump_chunk(Crashes::Surface);
    }

    pub(super) fn block_on_chunk(&mut self) {
        self.pump_chunk(Crashes::Hold);
    }

    fn pump_chunk(&mut self, crashes: Crashes) {
        let progressed = self.update_chunk_maps();
        if !progressed && let Some(result) = self.workers.wait(CHUNK_WAIT, crashes) {
            self.apply_background(result);
        }
        while let Some(result) = self.workers.try_next(crashes) {
            self.apply_background(result);
        }
        self.update_light();
        self.update_chunk_maps();
    }

    fn apply_background(&mut self, result: Background) {
        let level = result.level();
        if !self.levels[level].plugin_events.unloaded { self.levels[level].apply_background(result); }
    }

    pub(super) fn attach_links(&mut self) {
        for index in 0..self.levels.len() {
            self.attach_link(index);
        }
    }

    pub(super) fn attach_link(&mut self, index: usize) {
        let Some(io) = self.io.handle() else {
            return;
        };
        let mobs = self.original_mobs();
        let level = &mut self.levels[index];
        level.attach(ChunkLink::new(index, self.workers.sender(), io, self.workers.results(), mobs, level.world_seed));
    }

    fn original_mobs(&self) -> OriginalMobs {
        OriginalMobs {
            spawn: self.hooks.spawn_original,
            spawn_debug: self.hooks.spawn_debug,
            spawn_mobs: self.rules.boolean(SPAWN_MOBS),
        }
    }

    pub fn update_chunk_maps(&mut self) -> bool {
        let mobs = self.original_mobs();
        let mut progressed = false;
        for index in 0..self.levels.len() {
            progressed |= self.update_chunk_map(index, mobs);
        }
        progressed
    }

    fn update_chunk_map(&mut self, index: usize, mobs: OriginalMobs) -> bool {
        !self.levels[index].plugin_events.unloaded && self.levels[index].update_chunk_map(mobs)
    }

    pub fn tick_chunk_map(&mut self, index: usize, purge: bool) {
        let level = &mut self.levels[index];
        for pos in level.chunk_reads.take() {
            level.chunk_map.add_ticket(pos, KINDS.unknown, RULES.levels.full);
        }
        if purge {
            level.chunk_map.purge_tickets();
        }
        level.chunk_map.stage_player_tickets();
        if level.generator.worldgen().is_some_and(|worldgen| worldgen.trim_idle_caches()) {
            self.templates.lock().forget_reloadable();
        }
        let mobs = self.original_mobs();
        self.update_chunk_map(index, mobs);
    }

    pub fn read_entities(&self, level: usize, pos: (i32, i32)) {
        self.io.read_entities(level, pos);
    }

    pub fn save_entities(&self, level: usize, pos: (i32, i32), tag: Option<Compound>) {
        self.io.save_entities(level, pos, tag);
    }

    pub fn release_player_tickets(&mut self) {
        for level in &mut self.levels {
            level.chunk_map.release_player_tickets();
        }
    }

    pub fn process_unload(&mut self, index: usize, pos: (i32, i32), save: bool) {
        if let Some(job) = self.levels[index].unload(index, pos, self.data.game_time, save) { self.io.save(job); }
    }

    pub fn unload_requested(&mut self, index: usize, pos: (i32, i32), save: bool, request: bool) -> bool {
        let Some(level) = self.levels.get_mut(index) else { return false };
        if level.loaded_chunk(pos.0, pos.1).is_none() || level.chunk_map.is_forced(pos) { return false; }
        if !level.chunk_map.release_loaded(pos) { return false; }
        if request { return true; }
        if !level.chunk_map.take_drop(pos) { return false; }
        if let Some(job) = level.unload(index, pos, self.data.game_time, save) { self.io.save(job); }
        true
    }

    pub fn save_protos(&mut self) {
        let game_time = self.data.game_time;
        for index in 0..self.levels.len() {
            let drafts: Vec<(i32, i32)> = self.levels[index].drafts.keys().copied().collect();
            for pos in drafts {
                self.levels[index].settle(pos);
            }
            let held: Vec<(i32, i32)> = self.levels[index].protos.keys().copied().collect();
            for pos in held {
                self.levels[index].sync_column_light(pos);
            }
            let mut protos: Vec<((i32, i32), Proto)> = self.levels[index].protos.drain().collect();
            protos.sort_unstable_by_key(|(pos, _)| *pos);
            for (pos, proto) in protos {
                if let Some(job) = self.levels[index].proto_job(index, pos, proto, game_time) {
                    self.io.save(job);
                }
            }
        }
    }
}

impl Level {
    pub(super) fn step_finished(&mut self, step: Step) {
        if step.status == ChunkStatus::InitializeLight && !step.loading {
            self.light_generated(step.pos, true);
        }
        let persisted = self.persisted_status(step.pos).unwrap_or(step.status);
        self.chunk_map.step_finished(step, persisted);
    }

    fn unload(&mut self, index: usize, pos: (i32, i32), game_time: i64, save: bool) -> Option<SaveJob> {
        self.settle(pos);
        self.lent_noise.returned(pos);
        self.blending.forget(pos);
        self.sync_column_light(pos);
        if let Some(proto) = self.protos.remove(&pos) {
            self.forget_light(pos);
            let job = if save { self.proto_job(index, pos, proto, game_time) } else { None };
            self.structures.remove(pos);
            return job;
        }
        let job = if save { self.save(index, pos, game_time) } else { None };
        self.structures.remove(pos);
        self.set_chunk_removed(pos);
        if let Some(Slot::Loaded { entities, .. }) = self.chunks.remove(&pos) {
            for entity in entities.iter() {
                self.tickers.remove(entity.pos);
                self.game_listeners.unbind(entity.pos);
            }
        }
        self.remove_tick_containers(pos);
        self.saving.forget(pos);
        self.forget_light(pos);
        job
    }

    fn proto_job(&mut self, level: usize, pos: (i32, i32), proto: Proto, game_time: i64) -> Option<SaveJob> {
        if !proto.unsaved {
            return None;
        }
        let full = proto.status == ChunkStatus::Full;
        if !full && (self.saving.existing_chunk_full(pos) || proto.status == ChunkStatus::Empty && !self.structures.has_valid_start(pos)) {
            return None;
        }
        self.saving.mark_stored(pos, full);
        let structures = self.structures.save(pos);
        Some(SaveJob {
            level,
            pos,
            payload: Payload::Proto(Box::new(proto), structures),
            game_time,
        })
    }
}
