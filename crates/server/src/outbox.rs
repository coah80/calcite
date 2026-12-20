use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use crate::messages::Command;

thread_local! {
    static GAME_THREAD: Cell<bool> = const { Cell::new(false) };
}

pub fn mark_game_thread() {
    GAME_THREAD.with(|game| game.set(true));
}

fn on_game_thread() -> bool {
    GAME_THREAD.with(Cell::get)
}

#[derive(Default)]
struct Queue {
    commands: Vec<Command>,
    held: bool,
    woken: bool,
    closed: bool,
}

fn command_bytes(command: &Command) -> usize {
    match command {
        Command::Send(packet) | Command::SendOr(packet, _) | Command::FinishLogin(packet, _) => packet.len(),
        Command::Filtered { inbound: false, packet } => packet.len(),
        Command::SendShared(packet) => packet.bytes().len(),
        Command::SendChunk(packet) => packet.len,
        _ => 0,
    }
}

#[derive(Default)]
struct State {
    queue: Mutex<Queue>,
    ready: Notify,
    queued: AtomicUsize,
    buffered: AtomicUsize,
}

#[derive(Clone, Default)]
pub struct Outbox(Arc<State>);

pub struct Closed;

impl Outbox {
    pub fn new() -> Outbox {
        Outbox::default()
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.0.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn send(&self, command: Command) -> Result<(), Closed> {
        let mut queue = self.queue();
        if queue.closed {
            return Err(Closed);
        }
        self.0.queued.fetch_add(command_bytes(&command), Ordering::Relaxed);
        queue.commands.push(command);
        if !queue.woken && !(queue.held && on_game_thread()) {
            queue.woken = true;
            drop(queue);
            self.0.ready.notify_one();
        }
        Ok(())
    }

    pub fn hold(&self) {
        self.queue().held = true;
    }

    pub fn release(&self) {
        let mut queue = self.queue();
        queue.held = false;
        if !queue.woken && !queue.commands.is_empty() {
            queue.woken = true;
            drop(queue);
            self.0.ready.notify_one();
        }
    }

    pub fn take(&self) -> Vec<Command> {
        let mut queue = self.queue();
        self.0.queued.store(0, Ordering::Relaxed);
        std::mem::take(&mut queue.commands)
    }

    pub(crate) fn swap(&self, spare: &mut Vec<Command>) {
        let mut queue = self.queue();
        queue.woken = false;
        std::mem::swap(&mut queue.commands, spare);
        let moved = self.0.queued.load(Ordering::Relaxed);
        self.0.buffered.fetch_add(moved, Ordering::Relaxed);
        self.0.queued.store(0, Ordering::Relaxed);
    }

    pub(crate) fn set_buffered(&self, bytes: usize) {
        self.0.buffered.store(bytes, Ordering::Relaxed);
    }

    pub fn backlog(&self) -> usize {
        self.0.queued.load(Ordering::Relaxed).saturating_add(self.0.buffered.load(Ordering::Relaxed))
    }

    pub(crate) async fn ready(&self) {
        self.0.ready.notified().await;
    }

    pub(crate) fn close(&self) {
        let mut queue = self.queue();
        queue.closed = true;
        queue.commands.clear();
        self.0.queued.store(0, Ordering::Relaxed);
        self.0.buffered.store(0, Ordering::Relaxed);
    }
}
