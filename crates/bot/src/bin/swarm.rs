use std::collections::HashMap;
use std::env;
use std::f64::consts::{PI, TAU};
use std::net::SocketAddr;
use std::process::exit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use calcite_bot::session::{Session, teleported};
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::play::{self, MovePlayer, Position};
use calcite_protocol::Reader;

const TICK: Duration = Duration::from_millis(50);
const WALK_PER_TICK: f64 = 0.2;
const TURN_EVERY_TICKS: u32 = 100;
const CLIMB: f64 = 1.25;
const SAFE_DROP: f64 = 3.0;
const HALF_WIDTH: f64 = 0.299;
const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
const MIN_Y: f64 = -64.0;
const MOTION_BLOCKING: i32 = 4;
const PERFORM_RESPAWN: i32 = 0;
const VIEW_DISTANCE: i8 = 10;
const CHUNKS_PER_TICK: f32 = 25.0;
const SETTLE: Duration = Duration::from_secs(30);

static PLAYING: AtomicUsize = AtomicUsize::new(0);
static LOST: AtomicUsize = AtomicUsize::new(0);
static DEATHS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct Ground {
    chunks: HashMap<(i32, i32), Box<[u16; 256]>>,
}

impl Ground {
    fn load(&mut self, reader: &mut Reader) -> Option<()> {
        let (x, z) = (reader.i32().ok()?, reader.i32().ok()?);
        for _ in 0..reader.varint().ok()? {
            let kind = reader.varint().ok()?;
            let count = usize::try_from(reader.varint().ok()?).ok()?;
            let mut longs = Vec::with_capacity(count);
            for _ in 0..count {
                longs.push(reader.i64().ok()? as u64);
            }
            if kind == MOTION_BLOCKING && count > 0 {
                let per_long = 256usize.div_ceil(count);
                let bits = 64 / per_long;
                let mut heights = Box::new([0; 256]);
                for (column, height) in heights.iter_mut().enumerate() {
                    *height = longs.get(column / per_long).map_or(0, |long| (long >> ((column % per_long) * bits) & ((1 << bits) - 1)) as u16);
                }
                self.chunks.insert((x, z), heights);
            }
        }
        Some(())
    }

    fn forget(&mut self, reader: &mut Reader) -> Option<()> {
        let packed = reader.i64().ok()?;
        self.chunks.remove(&(packed as i32, (packed >> 32) as i32));
        Some(())
    }

    fn top(&self, x: f64, z: f64) -> Option<f64> {
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        let heights = self.chunks.get(&(x >> 4, z >> 4))?;
        Some(MIN_Y + f64::from(heights[((z & 15) * 16 + (x & 15)) as usize]))
    }

    fn floor(&self, x: f64, z: f64) -> Option<f64> {
        let mut floor = f64::NEG_INFINITY;
        for (dx, dz) in [(-HALF_WIDTH, -HALF_WIDTH), (-HALF_WIDTH, HALF_WIDTH), (HALF_WIDTH, -HALF_WIDTH), (HALF_WIDTH, HALF_WIDTH)] {
            floor = floor.max(self.top(x + dx, z + dz)?);
        }
        Some(floor)
    }
}

struct Walker {
    position: Option<Position>,
    falling: f64,
    footing: f64,
    on_ground: bool,
    dead: bool,
    respawning: bool,
    heading: f64,
    ticks: u32,
    seed: u64,
}

impl Walker {
    fn random(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.seed >> 11) as f64 / (1u64 << 53) as f64
    }

    fn step(&mut self, ground: &Ground) -> Option<Vec<u8>> {
        if self.dead {
            return None;
        }
        self.position.as_ref()?;
        if self.ticks.is_multiple_of(TURN_EVERY_TICKS) {
            self.heading += (self.random() - 0.5) * TAU / 4.0;
        }
        self.ticks += 1;
        let turn = PI / 2.0 + self.random() * PI;
        let position = self.position.as_mut()?;
        let (x, z) = (position.x - self.heading.sin() * WALK_PER_TICK, position.z + self.heading.cos() * WALK_PER_TICK);
        match ground.floor(x, z) {
            Some(floor) if floor <= position.y + CLIMB && floor >= self.footing - SAFE_DROP => {
                position.x = x;
                position.z = z;
            }
            Some(_) => self.heading += turn,
            None => {}
        }
        if let Some(floor) = ground.floor(position.x, position.z) {
            if floor >= position.y {
                position.y = floor;
                self.falling = 0.0;
            } else {
                self.falling = (self.falling - GRAVITY) * DRAG;
                position.y = (position.y + self.falling).max(floor);
            }
            self.on_ground = position.y <= floor;
            if self.on_ground {
                self.falling = 0.0;
                self.footing = position.y;
            }
        }
        position.yaw = self.heading.to_degrees() as f32;
        Some(play::move_player(&MovePlayer {
            position: Some([position.x, position.y, position.z]),
            rotation: Some([position.yaw, 0.0]),
            on_ground: self.on_ground,
            horizontal_collision: false,
        }))
    }
}

struct Clock {
    first: Option<(i64, Instant)>,
    last: Option<(i64, Instant)>,
}

fn run(address: SocketAddr, name: &str, index: u64, measure_from: Instant, until: Instant) -> Result<Clock, String> {
    let mut session = Session::login(address, name, VIEW_DISTANCE, CHUNKS_PER_TICK)?;
    let mut walker = Walker { position: None, falling: 0.0, footing: 0.0, on_ground: true, dead: false, respawning: false, heading: 0.0, ticks: 0, seed: index };
    let mut ground = Ground::default();
    walker.heading = walker.random() * TAU;
    let mut next_tick = Instant::now() + TICK;
    let mut clock = Clock { first: None, last: None };
    while Instant::now() < until {
        let packet = session.poll(next_tick.saturating_duration_since(Instant::now()))?;
        if Instant::now() >= next_tick {
            next_tick += TICK;
            if let Some(movement) = walker.step(&ground) {
                session.client.send_together(&[movement, play::client_tick_end()]).map_err(|error| error.to_string())?;
            }
        }
        let Some(packet) = packet else { continue };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().map_err(|error| format!("{error:?}"))?;
        match id {
            play_out::SET_TIME if Instant::now() >= measure_from => {
                let reading = (reader.i64().map_err(|error| format!("{error:?}"))?, Instant::now());
                clock.first.get_or_insert(reading);
                clock.last = Some(reading);
            }
            play_out::PLAYER_POSITION => {
                let (teleport, position) = teleported(walker.position.as_ref(), &mut reader).ok_or("bad teleport")?;
                session.send(&play::accept_teleportation(teleport, &position))?;
                if walker.position.is_none() {
                    session.send(&play::player_loaded())?;
                    PLAYING.fetch_add(1, Ordering::Relaxed);
                } else if walker.respawning {
                    session.send(&play::player_loaded())?;
                    walker.respawning = false;
                    walker.dead = false;
                }
                walker.footing = position.y;
                walker.position = Some(position);
                walker.falling = 0.0;
            }
            play_out::LEVEL_CHUNK_WITH_LIGHT => {
                ground.load(&mut reader).ok_or("bad chunk")?;
            }
            play_out::FORGET_LEVEL_CHUNK => {
                ground.forget(&mut reader).ok_or("bad forget")?;
            }
            play_out::PLAYER_COMBAT_KILL => {
                walker.dead = true;
                session.send(&play::client_command(PERFORM_RESPAWN))?;
            }
            play_out::RESPAWN => {
                walker.respawning = true;
                DEATHS.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }
    Ok(clock)
}

fn main() {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [address, count, seconds, gap] = &arguments[..] else {
        eprintln!("usage: swarm <address> <players> <seconds> <milliseconds between joins>");
        exit(2);
    };
    let parse = |text: &str, what: &str| -> u64 {
        text.parse().unwrap_or_else(|_| {
            eprintln!("{what} must be a whole number: {text}");
            exit(2);
        })
    };
    let address: SocketAddr = address.parse().unwrap_or_else(|_| {
        eprintln!("address must look like 127.0.0.1:25565: {address}");
        exit(2);
    });
    let (count, seconds, gap) = (parse(count, "players"), parse(seconds, "seconds"), parse(gap, "gap"));
    let joined = Instant::now() + Duration::from_millis(count * gap);
    let (measure_from, until) = (joined + SETTLE, joined + Duration::from_secs(seconds));
    let mut bots = Vec::new();
    for index in 0..count {
        bots.push(thread::spawn(move || {
            let name = format!("Bot{index}");
            match run(address, &name, index, measure_from, until) {
                Ok(Clock { first: Some((start, from)), last: Some((end, to)) }) if to > from => Some((end - start) as f64 / (to - from).as_secs_f64()),
                Ok(_) => None,
                Err(reason) => {
                    LOST.fetch_add(1, Ordering::Relaxed);
                    eprintln!("{name} lost: {reason}");
                    None
                }
            }
        }));
        thread::sleep(Duration::from_millis(gap));
    }
    println!("all {count} started, {} playing", PLAYING.load(Ordering::Relaxed));
    let rates: Vec<f64> = bots.into_iter().filter_map(|bot| bot.join().ok().flatten()).collect();
    if rates.is_empty() {
        println!("no player saw the clock after {} s", SETTLE.as_secs());
    } else {
        let lowest = rates.iter().copied().fold(f64::INFINITY, f64::min);
        println!("players saw {:.2} ticks per second on average, {lowest:.2} at the lowest, over {} players", rates.iter().sum::<f64>() / rates.len() as f64, rates.len());
    }
    println!("{} of {count} played, {} lost, {} deaths", PLAYING.load(Ordering::Relaxed), LOST.load(Ordering::Relaxed), DEATHS.load(Ordering::Relaxed));
}
