use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use calcite_anvil::ChunkRecord;
use calcite_data::DimensionType;
use calcite_nbt::Compound;
use calcite_world::{Chunk, ChunkStorage, ReadFailure, SavedParts, serialize};

use super::chunk_report::{ChunkReporter, Storage};
use super::loader::{Read, Request};
use super::region_log::{log_region_reports, log_stream_problem};
use super::save_pacing::{Next, Pacing};
use super::workers::{Dispatch, Work};
use super::proto::{Proto, serialize_proto};
use crate::log::{self, IO_THREAD};
use crate::performance::{self, Area, Performance};
use crate::nbt_strings;

pub enum Payload {
    Full { chunk: Arc<Chunk>, parts: SavedParts },
    Proto(Box<Proto>, Compound),
}

pub struct SaveJob {
    pub level: usize,
    pub pos: (i32, i32),
    pub payload: Payload,
    pub game_time: i64,
}

pub struct EntityRead {
    pub level: usize,
    pub pos: (i32, i32),
    pub nbt: Result<Option<Compound>, String>,
}

enum Message {
    Read(Request),
    Save(SaveJob),
    ReadEntities(usize, (i32, i32)),
    SaveEntities(usize, (i32, i32), Option<Compound>),
    Flush(Sender<()>),
    Scan(usize, (i32, i32), Sender<Scanned>),
    AddLevel(LevelFiles),
    CloseLevel(usize),
    Stop,
}

pub type Scanned = Result<Option<Compound>, String>;

#[derive(Clone)]
pub struct IoHandle(SyncSender<Message>);

impl IoHandle {
    pub fn read(&self, request: Request) {
        self.0.send(Message::Read(request)).expect("chunk IO stopped before the read was submitted");
    }

    pub fn scan(&self, level: usize, pos: (i32, i32)) -> Scanned {
        let (reply, answer) = channel();
        self.0.send(Message::Scan(level, pos, reply)).map_err(|_| "the chunk IO thread has stopped".to_owned())?;
        answer.recv().map_err(|_| "the chunk IO thread has stopped".to_owned())?
    }
}

pub struct LevelFiles {
    pub regions: PathBuf,
    pub entities: PathBuf,
    pub dimension_type: &'static DimensionType,
    pub reporter: ChunkReporter,
}

pub struct ChunkIo {
    jobs: Option<SyncSender<Message>>,
    entity_reads: Receiver<EntityRead>,
    thread: Option<JoinHandle<()>>,
}

impl ChunkIo {
    pub fn start(levels: Vec<LevelFiles>, reads: Dispatch, performance: Arc<Performance>) -> std::io::Result<ChunkIo> {
        let (jobs, waiting) = sync_channel(256);
        let (entities, entity_reads) = channel();
        let thread = thread::Builder::new()
            .name("Chunk IO".to_owned())
            .spawn(move || work(&waiting, levels, (&reads, &entities), &performance))?;
        Ok(ChunkIo {
            jobs: Some(jobs),
            entity_reads,
            thread: Some(thread),
        })
    }

    pub fn handle(&self) -> Option<IoHandle> {
        self.jobs.clone().map(IoHandle)
    }

    pub fn save(&self, job: SaveJob) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::Save(job));
        }
    }

    pub fn close_level(&self, index: usize) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::CloseLevel(index));
            self.flush();
        }
    }

    pub fn add_level(&self, files: LevelFiles) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::AddLevel(files));
        }
    }

    pub fn read_entities(&self, level: usize, pos: (i32, i32)) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::ReadEntities(level, pos));
        }
    }

    pub fn save_entities(&self, level: usize, pos: (i32, i32), tag: Option<Compound>) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::SaveEntities(level, pos, tag));
        }
    }

    pub fn entity_reads(&self) -> impl Iterator<Item = EntityRead> + '_ {
        self.entity_reads.try_iter()
    }

    pub fn next_entity_read(&self, timeout: Duration) -> Option<EntityRead> {
        self.entity_reads.recv_timeout(timeout).ok()
    }

    pub fn flush(&self) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        let (done, finished) = channel();
        if jobs.send(Message::Flush(done)).is_ok() {
            let _ = finished.recv();
        }
    }

    pub fn close(&mut self) {
        if let Some(jobs) = self.jobs.take() {
            let _ = jobs.send(Message::Stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn work(waiting: &Receiver<Message>, levels: Vec<LevelFiles>, (reads, entity_reads): (&Dispatch, &Sender<EntityRead>), performance: &Performance) {
    let mut io = Io {
        levels, reads, entity_reads, performance, storages: HashMap::new(),
        entity_storages: HashMap::new(), failed: BTreeMap::new(),
    };
    let mut pacing = Pacing::new();
    let mut ahead = None;
    loop {
        let next = ahead.take().map(Next::Received)
            .unwrap_or_else(|| pacing.next(waiting, calcite_allocator::release_thread_frees));
        let first = match next {
            Next::Closed => {
                io.drain(pacing.take_all());
                break;
            }
            Next::Received(message) if !message.writes() => {
                io.drain(pacing.take_matching(|pending| message.waits_for(pending)));
                if !io.handle(message) {
                    break;
                }
                continue;
            }
            Next::Received(message) if pacing.resting() => {
                pacing.defer(message);
                continue;
            }
            Next::Received(message) | Next::Deferred(message) => message,
        };
        let started = Instant::now();
        if let Message::Save(job) = first {
            let mut jobs = vec![job];
            while jobs.len() < BATCH {
                let next = if pacing.resting() {
                    pacing.pop_if(|message| matches!(message, Message::Save(_)))
                } else {
                    waiting.try_recv().ok()
                };
                match next {
                    Some(Message::Save(job)) => jobs.push(job),
                    other => {
                        ahead = other;
                        break;
                    }
                }
            }
            io.save(jobs);
        } else {
            io.handle(first);
        }
        pacing.rest(performance::rest_after(started.elapsed(), performance.share(Area::Saving)));
    }
    io.retry_failed();
    io.close();
}

impl Message {
    fn writes(&self) -> bool {
        matches!(self, Message::Save(_) | Message::SaveEntities(..))
    }

    fn waits_for(&self, pending: &Message) -> bool {
        match (self, pending) {
            (Message::Flush(_) | Message::CloseLevel(_) | Message::Stop, _) => true,
            (Message::Read(request), Message::Save(job)) => job.level == request.level && job.pos == (request.x, request.z),
            (Message::Scan(level, pos, _), Message::Save(job)) => job.level == *level && job.pos == *pos,
            (Message::ReadEntities(level, pos), Message::SaveEntities(saved, at, _)) => saved == level && at == pos,
            _ => false,
        }
    }
}

const BATCH: usize = 32;
type Key = (usize, (i32, i32));

enum Failed {
    Encoded(ChunkRecord),
    Unencoded(Compound),
}

pub enum Input {
    Record(Result<Option<ChunkRecord>, ReadFailure>),
    Pending(Result<Compound, ReadFailure>),
}

impl Input {
    pub fn decode(self, pos: (i32, i32), warn: bool) -> Scanned {
        let decoded = match self {
            Self::Pending(tag) => tag.map(Some),
            Self::Record(raw) => raw.and_then(|record| record.as_ref().map(ChunkStorage::decode).transpose()),
        };
        match decoded {
            Ok(chunk) => Ok(chunk),
            Err(ReadFailure::Stream(error)) => {
                log_stream_problem(IO_THREAD, pos, &error);
                Ok(None)
            }
            Err(ReadFailure::Broken(error)) => {
                if warn {
                    log::warn_from(IO_THREAD, &format!("Failed to read chunk [{}, {}]\n{error}", pos.0, pos.1));
                }
                Err(error)
            }
        }
    }
}

struct Io<'a> {
    levels: Vec<LevelFiles>,
    reads: &'a Dispatch,
    entity_reads: &'a Sender<EntityRead>,
    performance: &'a Performance,
    storages: HashMap<usize, ChunkStorage>,
    entity_storages: HashMap<usize, ChunkStorage>,
    failed: BTreeMap<Key, Failed>,
}

impl Io<'_> {
    fn drain(&mut self, messages: Vec<Message>) {
        let mut jobs = Vec::new();
        for message in messages {
            if let Message::Save(job) = message {
                jobs.push(job);
                if jobs.len() == BATCH {
                    self.save(std::mem::take(&mut jobs));
                }
            } else {
                self.save(std::mem::take(&mut jobs));
                self.handle(message);
            }
        }
        self.save(jobs);
    }

    fn save(&mut self, mut jobs: Vec<SaveJob>) {
        if jobs.is_empty() {
            return;
        }
        let mut seen = std::collections::HashSet::with_capacity(jobs.len());
        jobs.reverse();
        jobs.retain(|job| seen.insert((job.level, job.pos)));
        jobs.reverse();
        jobs.sort_by_key(|job| (job.level, job.pos.0 >> 5, job.pos.1 >> 5));
        let deflate = self.performance.deflate_level();
        let mut pending = Vec::with_capacity(jobs.len());
        for job in jobs {
            let dimension = self.levels[job.level].dimension_type;
            let (reply, result) = channel();
            pending.push(((job.level, job.pos), result));
            self.reads.send(Work::Save(Box::new(move || {
                let tag = match job.payload {
                    Payload::Full { chunk, parts } => serialize(&chunk, dimension, parts, job.game_time),
                    Payload::Proto(proto, structures) => serialize_proto(&proto, structures, dimension, job.game_time),
                };
                let (record, oversized) = ChunkStorage::encode(&tag, deflate);
                let _ = reply.send((record.map_err(|error| (error, tag)), oversized));
            })));
        }
        let mut ready = Vec::with_capacity(pending.len());
        for (key, result) in pending {
            let (record, oversized) = result.recv().expect("chunk encoder terminated");
            nbt_strings::report_from_io(&oversized);
            self.failed.remove(&key);
            match record {
                Ok(record) => ready.push((key, record)),
                Err((error, tag)) => self.failure(key, Failed::Unencoded(tag), &error),
            }
        }
        self.commit(ready);
    }

    fn commit(&mut self, records: Vec<(Key, ChunkRecord)>) {
        let mut groups = records.into_iter().peekable();
        while let Some(first) = groups.next() {
            let (level, (x, z)) = first.0;
            let mut group = vec![first];
            while groups.peek().is_some_and(|((other, (a, b)), _)| {
                (*other, a >> 5, b >> 5) == (level, x >> 5, z >> 5)
            }) {
                group.push(groups.next().expect("peeked record"));
            }
            let storage = self.storages.entry(level)
                .or_insert_with(|| ChunkStorage::reporting(self.levels[level].regions.clone()));
            let batch: Vec<_> = group.iter().map(|((_, (x, z)), record)| (*x, *z, record)).collect();
            let written = storage.write_records(&batch);
            log_region_reports(storage);
            if let Err(error) = written {
                for (key, record) in group {
                    self.failure(key, Failed::Encoded(record), &error);
                }
            }
        }
    }

    fn failure(&mut self, key: Key, pending: Failed, error: &str) {
        let (level, (x, z)) = key;
        self.failed.insert(key, pending);
        log::error_from(IO_THREAD, &format!("Failed to store chunk [{x}, {z}]\n{error}"));
        self.levels[level].reporter.save_failed(IO_THREAD, Storage::Chunk, (x, z), error);
    }

    fn retry_failed(&mut self) {
        for (key, pending) in std::mem::take(&mut self.failed) {
            let record = match pending {
                Failed::Encoded(record) => record,
                Failed::Unencoded(tag) => match ChunkStorage::encode(&tag, self.performance.deflate_level()).0 {
                    Ok(record) => record,
                    Err(error) => {
                        self.failure(key, Failed::Unencoded(tag), &error);
                        continue;
                    }
                },
            };
            self.commit(vec![(key, record)]);
        }
    }

    fn input(&mut self, level: usize, pos: (i32, i32)) -> Input {
        if let Some(failed) = self.failed.get(&(level, pos)) {
            return match failed {
                Failed::Encoded(record) => Input::Pending(ChunkStorage::decode(record)),
                Failed::Unencoded(tag) => Input::Pending(Ok(tag.clone())),
            };
        }
        let storage = self.storages.entry(level).or_insert_with(|| ChunkStorage::reporting(self.levels[level].regions.clone()));
        read(storage, pos)
    }

    fn handle(&mut self, message: Message) -> bool {
        let levels = &self.levels;
        match message {
            Message::Read(request) => {
                let record = self.input(request.level, (request.x, request.z));
                self.reads.send(Work::Parse(Read { request, record }));
            }
            Message::Save(job) => self.save(vec![job]),
            Message::ReadEntities(level, (x, z)) => {
                let storage = self.entity_storages.entry(level).or_insert_with(|| ChunkStorage::reporting(levels[level].entities.clone()));
                let nbt = read(storage, (x, z)).decode((x, z), true);
                let _ = self.entity_reads.send(EntityRead { level, pos: (x, z), nbt });
            }
            Message::SaveEntities(level, (x, z), tag) => {
                let deflate_level = self.performance.deflate_level();
                let storage = self.entity_storages.entry(level).or_insert_with(|| ChunkStorage::reporting(levels[level].entities.clone()));
                storage.set_deflate_level(deflate_level);
                let written = match tag {
                    Some(tag) => storage.write(x, z, &tag),
                    None => storage.clear(x, z),
                };
                log_region_reports(storage);
                nbt_strings::report_from_io(&storage.take_oversized());
                if let Err(error) = written {
                    log::error_from(IO_THREAD, &format!("Failed to store chunk [{x}, {z}]\n{error}"));
                    log::error_from(IO_THREAD, &format!("Failed to store entity chunk [{x}, {z}]\n{error}"));
                    levels[level].reporter.save_failed(IO_THREAD, Storage::Entities, (x, z), &error);
                }
            }
            Message::Flush(done) => {
                self.retry_failed();
                let _ = done.send(());
            }
            Message::Scan(level, (x, z), reply) => {
                let _ = reply.send(self.input(level, (x, z)).decode((x, z), false));
            }
            Message::AddLevel(files) => self.levels.push(files),
            Message::CloseLevel(index) => {
                self.storages.remove(&index);
                self.entity_storages.remove(&index);
            }
            Message::Stop => return false,
        }
        true
    }

    fn close(&mut self) {
        for storage in self.storages.values_mut().chain(self.entity_storages.values_mut()) {
            log_region_reports(storage);
            if let Err(error) = storage.close() {
                log::error(&format!("Failed to close a region file\n{error}"));
            }
        }
    }
}

fn read(storage: &mut ChunkStorage, pos: (i32, i32)) -> Input {
    let read = storage.read_record(pos.0, pos.1);
    log_region_reports(storage);
    if storage.take_mixed_streams() {
        log::warn_from(IO_THREAD, "Chunk has both internal and external streams");
    }
    Input::Record(read)
}
