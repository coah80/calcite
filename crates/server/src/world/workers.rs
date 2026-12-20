use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::thread;
use std::time::Duration;


use crate::crash_report::Crash;
use crate::log;
use crate::performance::{self, Area, Performance};
use crate::wake::Wake;

use super::chunk_map::{ChunkPos, Step};
use super::light::LightEdits;
use super::loader::{Finished, Read, Source, finish};
use calcite_structures::StructureStart;
use calcite_worldgen::chunk::PoiChange;

use super::proto::{Draft, Proto};

const JAVA_THREAD_ID: u32 = 0;
const JAVA_PRIORITY: u32 = 5;
const JAVA_GROUP: &str = "main";
const IDLE_EXIT: Duration = Duration::from_secs(10);

pub type Job = Box<dyn FnOnce() -> Generated + Send>;

pub enum Returned {
    Draft(Box<Draft>),
    Settled(Box<Proto>, LightEdits),
}

pub enum Output {
    Starts(Vec<StructureStart>),
    Chunks(Vec<(ChunkPos, Returned)>),
    Decorated(Vec<(ChunkPos, Returned)>, usize, Vec<PoiChange>),
    Proto(Box<Proto>),
    Abandoned(Vec<(ChunkPos, Returned)>, Option<Box<dyn Any + Send>>),
}

impl Output {
    fn take_crash(&mut self) -> Option<Box<dyn Any + Send>> {
        match self {
            Output::Abandoned(_, crash) => crash.take(),
            _ => None,
        }
    }
}

pub struct Generated {
    pub level: usize,
    pub step: Step,
    pub output: Output,
}

pub enum Work {
    Parse(Read),
    Generate(Job),
    Save(Box<dyn FnOnce() + Send>),
    Packet(usize, Box<dyn FnOnce() + Send>),
}

impl Work {
    fn area(&self) -> Area {
        match self {
            Work::Parse(_) => Area::SavedWorld,
            Work::Generate(_) => Area::NewTerrain,
            Work::Save(_) => Area::Saving,
            Work::Packet(..) => Area::Compression,
        }
    }
}

#[derive(Default)]
struct Queues {
    running: [usize; 4],
    waiting: [VecDeque<Queued>; 4],
    live: usize,
    cursor: usize,
    packet_bytes: usize,
    submitted: u64,
    published: u64,
    completed: BTreeMap<u64, (Option<Background>, Option<Box<dyn Any + Send>>)>,
}

struct Queued {
    order: Option<u64>,
    work: Work,
}

#[derive(Clone)]
pub struct Dispatch(Arc<Dispatcher>);

struct Dispatcher {
    available: Condvar,
    capacity: Condvar,
    queues: Mutex<Queues>,
    threads: usize,
    performance: Arc<Performance>,
    crew: Crew,
}

struct Crew {
    finished: Sender<Sent>,
    dimensions: RwLock<Vec<Arc<Source>>>,
    wake: Wake,
    hired: AtomicUsize,
}

impl Queues {
    fn reserve(&mut self) -> u64 {
        let next = self.submitted;
        self.submitted += 1;
        next
    }
}

impl Dispatch {
    pub fn reserve_read(&self) -> u64 {
        self.0.queues().reserve()
    }

    pub fn send(&self, work: Work) {
        let dispatcher = &self.0;
        let area = work.area();
        let mut queues = dispatcher.queues();
        let order = match &work {
            Work::Packet(bytes, _) => {
                let slot = Area::Compression as usize;
                while queues.packet_bytes > 0 && (queues.packet_bytes.saturating_add(*bytes) > 16 * 1024 * 1024
                    || queues.waiting[slot].len() + queues.running[slot] >= 128)
                {
                    queues = dispatcher.capacity.wait(queues).expect("packet queue lock");
                }
                queues.packet_bytes += bytes;
                None
            }
            Work::Save(_) => None,
            Work::Parse(read) => Some(read.request.order),
            Work::Generate(_) => Some(queues.reserve()),
        };
        queues.waiting[area as usize].push_back(Queued { order, work });
        self.staff(&mut queues);
        dispatcher.available.notify_one();
    }

    fn staff(&self, queues: &mut Queues) {
        let wanted = Area::ALL.into_iter().map(|area| {
            let slot = area as usize;
            (queues.running[slot] + queues.waiting[slot].len()).min(self.0.limit(area))
        }).sum::<usize>().min(self.0.threads);
        while queues.live < wanted {
            if let Err(error) = self.hire() {
                log::error(&format!("Couldn't start a chunk worker thread: {error}"));
                return;
            }
            queues.live += 1;
        }
    }

    fn hire(&self) -> std::io::Result<()> {
        let index = self.0.crew.hired.fetch_add(1, Ordering::Relaxed);
        let dispatch = self.clone();
        thread::Builder::new().name(format!("Worker-Main-{index}")).spawn(move || work_loop(&dispatch)).map(drop)
    }

    fn next_work(&self) -> Option<Queued> {
        let mut queues = self.0.queues();
        loop {
            for offset in 0..Area::ALL.len() {
                let slot = (queues.cursor + offset) % Area::ALL.len();
                if queues.running[slot] < self.0.limit(Area::ALL[slot])
                    && let Some(job) = queues.waiting[slot].pop_front()
                {
                    queues.running[slot] += 1;
                    queues.cursor = slot + 1;
                    return Some(job);
                }
            }
            let (next, timeout) = self.0.available.wait_timeout(queues, IDLE_EXIT).expect("worker queue lock");
            queues = next;
            if timeout.timed_out() && queues.waiting.iter().all(VecDeque::is_empty) {
                queues.live -= 1;
                return None;
            }
        }
    }

    fn finished(&self, area: Area, bytes: usize, order: Option<u64>, result: Option<Background>, crash: Option<Box<dyn Any + Send>>) {
        let mut queues = self.0.queues();
        queues.running[area as usize] -= 1;
        if area == Area::Compression {
            queues.packet_bytes -= bytes;
            self.0.capacity.notify_one();
        }
        let Some(order) = order else {
            if let Some(panic) = crash {
                let _ = self.0.crew.finished.send(Sent::Crashed(panic));
                self.0.crew.wake.wake();
            }
            return;
        };
        queues.completed.insert(order, (result, crash));
        let mut next = queues.published;
        while let Some((result, crash)) = queues.completed.remove(&next) {
            for message in result.map(Sent::Done).into_iter().chain(crash.map(Sent::Crashed)) {
                let _ = self.0.crew.finished.send(message);
            }
            next += 1;
        }
        let progressed = next != queues.published;
        queues.published = next;
        drop(queues);
        if progressed {
            self.0.crew.wake.wake();
        }
    }
}

impl Dispatcher {
    fn queues(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().expect("no thread panics while it hands out chunk work")
    }

    fn limit(&self, area: Area) -> usize {
        performance::limit(self.threads, self.performance.share(area))
    }
}

pub enum Background {
    Loaded(Finished),
    Generated(Generated),
}

impl Background {
    pub fn level(&self) -> usize {
        match self {
            Background::Loaded(finished) => finished.level,
            Background::Generated(generated) => generated.level,
        }
    }
}

pub struct Relayed(pub Box<dyn Any + Send>);

enum Sent {
    Done(Background),
    Crashed(Box<dyn Any + Send>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Crashes {
    Surface,
    Hold,
}

pub struct Results {
    receiver: Mutex<Receiver<Sent>>,
    stash: Mutex<VecDeque<Background>>,
    delayed: Mutex<Option<Box<dyn Any + Send>>>,
}

impl Results {
    fn receiver(&self) -> MutexGuard<'_, Receiver<Sent>> {
        self.receiver.lock().expect("no thread panics while it waits for chunk results")
    }

    fn stash(&self) -> MutexGuard<'_, VecDeque<Background>> {
        self.stash.lock().expect("no thread panics while it keeps chunk results")
    }

    fn delayed(&self) -> MutexGuard<'_, Option<Box<dyn Any + Send>>> {
        self.delayed.lock().expect("no thread panics while it keeps a worker's crash")
    }

    fn keep(&self, sent: Sent) -> Option<Background> {
        match sent {
            Sent::Done(result) => Some(result),
            Sent::Crashed(panic) => {
                self.delayed().get_or_insert(panic);
                None
            }
        }
    }

    fn throw_delayed(&self) {
        let delayed = self.delayed().take();
        if let Some(panic) = delayed {
            resume_unwind(Box::new(Relayed(panic)));
        }
    }

    fn take(&self, crashes: Crashes, receive: impl FnOnce(&Receiver<Sent>) -> Option<Sent>) -> Option<Background> {
        if crashes == Crashes::Surface {
            self.throw_delayed();
        }
        let stashed = self.stash().pop_front();
        if stashed.is_some() {
            return stashed;
        }
        let sent = receive(&self.receiver())?;
        let result = self.keep(sent);
        if crashes == Crashes::Surface {
            self.throw_delayed();
        }
        result
    }

    fn stashed_for(&self, level: usize) -> Option<Background> {
        let mut stash = self.stash();
        let index = stash.iter().position(|result| result.level() == level)?;
        stash.remove(index)
    }

    pub fn wait_for(&self, level: usize, timeout: Duration) -> Option<Background> {
        self.stashed_for(level).or_else(|| {
            let sent = self.receiver().recv_timeout(timeout).ok()?;
            self.of_level(sent, level)
        })
    }

    pub fn ready_for(&self, level: usize) -> Option<Background> {
        self.stashed_for(level).or_else(|| {
            let sent = self.receiver().try_recv().ok()?;
            self.of_level(sent, level)
        })
    }

    fn of_level(&self, sent: Sent, level: usize) -> Option<Background> {
        let result = self.keep(sent)?;
        if result.level() == level {
            return Some(result);
        }
        self.stash().push_back(result);
        None
    }
}

pub struct Workers {
    work: Dispatch,
    results: Arc<Results>,
}

impl Workers {
    pub fn start(dimensions: Vec<Source>, threads: usize, wake: &Wake, performance: Arc<Performance>) -> std::io::Result<Workers> {
        let (finished, results) = channel();
        let dimensions = RwLock::new(dimensions.into_iter().map(Arc::new).collect());
        let crew = Crew { finished, dimensions, wake: wake.clone(), hired: AtomicUsize::new(0) };
        let work = Dispatch(Arc::new(Dispatcher {
            available: Condvar::new(), capacity: Condvar::new(), queues: Mutex::default(), threads, performance, crew,
        }));
        work.hire()?;
        work.0.queues().live = 1;
        Ok(Workers { work, results: Arc::new(Results { receiver: Mutex::new(results), stash: Mutex::default(), delayed: Mutex::default() }) })
    }

    pub fn add_dimension(&self, source: Source) {
        self.work.0.crew.dimensions.write().expect("no thread panics while it holds the dimension list").push(Arc::new(source));
    }

    pub fn sender(&self) -> Dispatch {
        self.work.clone()
    }

    pub fn results(&self) -> Arc<Results> {
        Arc::clone(&self.results)
    }

    pub fn try_next(&self, crashes: Crashes) -> Option<Background> {
        self.results.take(crashes, |receiver| receiver.try_recv().ok())
    }

    pub fn wait(&self, timeout: Duration, crashes: Crashes) -> Option<Background> {
        self.results.take(crashes, |receiver| receiver.recv_timeout(timeout).ok())
    }
}

fn work_loop(dispatch: &Dispatch) {
    let crew = &dispatch.0.crew;
    while let Some(Queued { order, work }) = dispatch.next_work() {
        let area = work.area();
        let bytes = if let Work::Packet(len, _) = &work { *len } else { 0 };
        let outcome = catch_unwind(AssertUnwindSafe(|| match work {
            Work::Parse(read) => {
                let sources = crew.dimensions.read().expect("dimension list lock");
                let source = Arc::clone(&sources[read.request.level]);
                drop(sources);
                Some(Background::Loaded(finish(read, &source)))
            }
            Work::Generate(job) => Some(Background::Generated(job())),
            Work::Save(job) | Work::Packet(_, job) => {
                job();
                None
            }
        }));
        let (result, crash) = match outcome {
            Ok(Some(Background::Generated(mut generated))) => {
                let crash = generated.output.take_crash();
                (Some(Background::Generated(generated)), crash)
            }
            Ok(result) => (result, None),
            Err(panic) => (None, Some(panic)),
        };
        if let Some(panic) = &crash {
            report_caught(panic.as_ref());
        }
        dispatch.finished(area, bytes, order, result, crash);
    }
}

fn report_caught(panic: &(dyn Any + Send)) {
    let current = thread::current();
    let name = current.name().unwrap_or_default();
    let trace = Crash::of(panic).trace();
    log::error_from(name, &format!("Caught exception in thread Thread[#{JAVA_THREAD_ID},{name},{JAVA_PRIORITY},{JAVA_GROUP}]\n{trace}"));
}
