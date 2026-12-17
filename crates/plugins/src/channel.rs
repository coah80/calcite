use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

pub enum LoginAction {
    Verify {
        id: u128,
        name: String,
        properties: Vec<crate::ProfileProperty>,
    },
    Disconnect(String),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Inbound {
    Handshake,
    Hello,
    Play,
    Other,
}

pub struct PacketChannel {
    pub(crate) token: u128,
    pub(crate) local: SocketAddr,
    pub(crate) remote: SocketAddr,
    flags: AtomicU8,
    address: Mutex<SocketAddr>,
    login: Mutex<Option<LoginAction>>,
    send: Box<dyn Fn(bool, Vec<u8>) -> bool + Send + Sync>,
}

const INBOUND: u8 = 1;
const OUTBOUND: u8 = 2;
const INITIALIZED: u8 = 4;
const CLOSED: u8 = 8;
const PLAY: u8 = 16;
const HELLO: u8 = 32;
const HANDSHAKE: u8 = 64;
const TERMINAL: u8 = 128;
const PHASE: u8 = PLAY | HELLO | HANDSHAKE | TERMINAL;

impl PacketChannel {
    pub fn new(
        token: u64,
        local: SocketAddr,
        remote: SocketAddr,
        send: impl Fn(bool, Vec<u8>) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            token: u128::from(token),
            local,
            remote,
            flags: AtomicU8::new(HANDSHAKE),
            address: Mutex::new(remote),
            login: Mutex::new(None),
            send: Box::new(send),
        }
    }

    pub(crate) fn emit(&self, inbound: bool, frame: Vec<u8>) -> bool {
        !self.closed() && (self.send)(inbound, frame)
    }

    pub fn initialized(&self) -> bool {
        self.flags.load(Ordering::Acquire) & INITIALIZED != 0
    }

    pub fn intercepts(&self, inbound: bool) -> bool {
        let mask = if inbound { INBOUND } else { OUTBOUND };
        self.flags.load(Ordering::Acquire) & mask != 0
    }

    pub fn closed(&self) -> bool {
        self.flags.load(Ordering::Acquire) & CLOSED != 0
    }

    fn phase(&self, flag: u8) {
        let _ = self
            .flags
            .try_update(Ordering::Release, Ordering::Relaxed, |old| {
                Some(old & !PHASE | flag)
            });
    }

    pub(crate) fn suspend_reads(&self) {
        self.flags.fetch_or(TERMINAL, Ordering::Release);
    }

    pub fn reads_suspended(&self) -> bool {
        self.flags.load(Ordering::Acquire) & TERMINAL != 0
    }

    pub fn enter_play(&self) {
        self.phase(PLAY);
    }

    pub fn enter_hello(&self) {
        self.phase(HELLO);
    }

    pub fn end_initial_packet(&self) {
        self.phase(0);
    }

    pub(crate) fn inbound(&self) -> Inbound {
        match self.flags.load(Ordering::Acquire) & (PHASE & !TERMINAL) {
            HANDSHAKE => Inbound::Handshake,
            HELLO => Inbound::Hello,
            PLAY => Inbound::Play,
            _ => Inbound::Other,
        }
    }

    pub(crate) fn set_address(&self, address: SocketAddr) {
        *self
            .address
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = address;
    }

    pub fn address(&self) -> SocketAddr {
        *self
            .address
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn decide_login(&self, action: LoginAction) -> bool {
        let mut pending = self
            .login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.inbound() != Inbound::Hello || pending.is_some() {
            return false;
        }
        *pending = Some(action);
        true
    }

    pub fn take_login(&self) -> Option<LoginAction> {
        self.login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub(crate) fn close(&self) {
        self.flags.fetch_or(CLOSED, Ordering::Release);
    }

    pub(crate) fn observe(&self, inbound: bool, outbound: bool) {
        let flags = INITIALIZED | u8::from(inbound) * INBOUND | u8::from(outbound) * OUTBOUND;
        let mut old = self.flags.load(Ordering::Relaxed);
        while let Err(actual) = self.flags.compare_exchange_weak(
            old,
            old & (CLOSED | PHASE) | flags,
            Ordering::Release,
            Ordering::Relaxed,
        ) {
            old = actual;
        }
    }
}
