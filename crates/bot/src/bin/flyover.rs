use std::env;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::net::SocketAddr;
use std::process::exit;
use std::time::{Duration, Instant};

use calcite_bot::session::{Session, teleport};
use calcite_data::packets::play::clientbound as play_out;
use calcite_data::{BlockState, NO_MAP_COLOR, water_map_color};
use calcite_protocol::play::{self, MovePlayer};
use calcite_protocol::Reader;

const TICK: Duration = Duration::from_millis(50);
const VIEW_DISTANCE: i8 = 32;
const CHUNKS_PER_TICK: f32 = 64.0;
const CLIMB_PER_TICK: f64 = 5.0;
const WORLD_SURFACE: i32 = 1;
const MIN_Y: i32 = -64;
const SECTION_ENTRIES: usize = 4096;
const MAX_INDIRECT_BITS: u8 = 8;

struct Flight {
    speed: f64,
    altitude: f64,
    settle: Duration,
    length: Duration,
}

struct Column {
    color: u8,
    height: i16,
    depth: u8,
}

fn packed(reader: &mut Reader, entries: usize, max_indirect: u8) -> Option<Vec<u32>> {
    let bits = reader.u8().ok()?;
    if bits > 32 {
        return None;
    }
    if bits == 0 {
        let value = u32::try_from(reader.varint().ok()?).ok()?;
        return Some(vec![value; entries]);
    }
    let palette = if bits <= max_indirect {
        let size = usize::try_from(reader.varint().ok()?).ok()?;
        let mut palette = Vec::with_capacity(size);
        for _ in 0..size {
            palette.push(u32::try_from(reader.varint().ok()?).ok()?);
        }
        Some(palette)
    } else {
        None
    };
    let per_long = 64 / usize::from(bits);
    let longs = entries.div_ceil(per_long);
    let mask = (1u64 << bits) - 1;
    let mut raw = Vec::with_capacity(longs);
    for _ in 0..longs {
        raw.push(reader.i64().ok()? as u64);
    }
    let mut values = Vec::with_capacity(entries);
    for index in 0..entries {
        let value = (raw[index / per_long] >> ((index % per_long) * usize::from(bits)) & mask) as u32;
        values.push(match &palette {
            Some(palette) => *palette.get(value as usize)?,
            None => value,
        });
    }
    Some(values)
}

fn surface(heightmaps: &[(i32, Vec<u64>)]) -> Option<Vec<i32>> {
    let (_, longs) = heightmaps.iter().find(|(kind, _)| *kind == WORLD_SURFACE)?;
    let per_long = 256usize.div_ceil(longs.len());
    let bits = 64 / per_long;
    Some((0..256).map(|column| (longs[column / per_long] >> ((column % per_long) * bits) & ((1 << bits) - 1)) as i32 + MIN_Y).collect())
}

fn color_of(state: u32) -> u8 {
    u16::try_from(state).ok().and_then(BlockState::from_id).map_or(NO_MAP_COLOR, BlockState::map_color)
}

fn columns(reader: &mut Reader) -> Option<(i32, i32, Vec<Column>)> {
    let (x, z) = (reader.i32().ok()?, reader.i32().ok()?);
    let mut heightmaps = Vec::new();
    for _ in 0..reader.varint().ok()? {
        let kind = reader.varint().ok()?;
        let count = usize::try_from(reader.varint().ok()?).ok()?;
        let mut longs = Vec::with_capacity(count);
        for _ in 0..count {
            longs.push(reader.i64().ok()? as u64);
        }
        heightmaps.push((kind, longs));
    }
    let tops = surface(&heightmaps)?;
    let length = usize::try_from(reader.varint().ok()?).ok()?;
    let mut sections = Reader::new(reader.bytes(length).ok()?);
    let mut blocks = Vec::new();
    while sections.remaining() > 0 {
        sections.u16().ok()?;
        sections.u16().ok()?;
        blocks.push(packed(&mut sections, SECTION_ENTRIES, MAX_INDIRECT_BITS)?);
        packed(&mut sections, SECTION_ENTRIES, MAX_INDIRECT_BITS)?;
    }
    let state = |column: usize, y: i32| -> u32 {
        let offset = y - MIN_Y;
        if offset < 0 {
            return 0;
        }
        blocks.get((offset / 16) as usize).map_or(0, |section| section[((offset % 16) as usize * 16 + column / 16) * 16 + column % 16])
    };
    let water = water_map_color();
    let mut found = Vec::with_capacity(256);
    for (column, top) in tops.iter().enumerate() {
        let mut y = top - 1;
        let mut color = NO_MAP_COLOR;
        while y >= MIN_Y {
            color = color_of(state(column, y));
            if color != NO_MAP_COLOR {
                break;
            }
            y -= 1;
        }
        let mut depth = 0u8;
        if color == water {
            let mut below = y - 1;
            while below >= MIN_Y && color_of(state(column, below)) == water && depth < u8::MAX {
                depth += 1;
                below -= 1;
            }
        }
        found.push(Column { color, height: y as i16, depth });
    }
    Some((x, z, found))
}

fn fly(address: SocketAddr, flight: &Flight, out: &mut impl Write) -> Result<(), String> {
    let mut session = Session::login(address, "Flyer", VIEW_DISTANCE, CHUNKS_PER_TICK)?;
    let bad = |what: &str| format!("bad {what} packet");
    let mut start: Option<(f64, f64)> = None;
    let mut height = 0.0;
    let mut takeoff: Option<Instant> = None;
    let mut next_tick = Instant::now() + TICK;
    let since = |takeoff: Option<Instant>| -> i64 {
        takeoff.map_or(i64::MIN, |at| match Instant::now().checked_duration_since(at) {
            Some(after) => after.as_millis() as i64,
            None => -(at.duration_since(Instant::now()).as_millis() as i64),
        })
    };
    loop {
        if let (Some(at), Some(_)) = (takeoff, start) {
            if Instant::now() >= at + flight.length {
                return Ok(());
            }
        }
        let packet = session.poll(next_tick.saturating_duration_since(Instant::now()))?;
        if Instant::now() >= next_tick {
            next_tick += TICK;
            if let (Some(origin), Some(at)) = (start, takeoff) {
                let flown = Instant::now().saturating_duration_since(at).as_secs_f64() * flight.speed;
                let (x, z) = (origin.0 + flown, origin.1);
                height = flight.altitude.min(height + CLIMB_PER_TICK);
                writeln!(out, "p {} {x:.2} {z:.2}", since(takeoff)).map_err(|error| error.to_string())?;
                let movement = play::move_player(&MovePlayer { position: Some([x, height, z]), rotation: Some([-90.0, 0.0]), on_ground: false, horizontal_collision: false });
                session.client.send_together(&[movement, play::client_tick_end()]).map_err(|error| error.to_string())?;
            }
        }
        let Some(packet) = packet else { continue };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().map_err(|_| bad("unnumbered"))?;
        match id {
            play_out::SET_TIME => {
                let time = reader.i64().map_err(|_| bad("time"))?;
                writeln!(out, "g {} {time}", since(takeoff)).map_err(|error| error.to_string())?;
            }
            play_out::PLAYER_POSITION => {
                let (teleport_id, position) = teleport(&mut reader).ok_or_else(|| bad("teleport"))?;
                session.send(&play::accept_teleportation(teleport_id, &position))?;
                if start.is_none() {
                    session.send(&play::player_loaded())?;
                    start = Some((position.x, position.z));
                    height = position.y;
                    takeoff = Some(Instant::now() + flight.settle);
                } else {
                    if position.relatives != 0 {
                        return Err(format!("relative teleport {}", position.relatives));
                    }
                    let flown = takeoff.map_or(0.0, |at| Instant::now().saturating_duration_since(at).as_secs_f64() * flight.speed);
                    start = Some((position.x - flown, position.z));
                    height = position.y;
                    writeln!(out, "t {} {:.2} {:.2}", since(takeoff), position.x, position.z).map_err(|error| error.to_string())?;
                }
            }
            play_out::LEVEL_CHUNK_WITH_LIGHT => {
                let (x, z, found) = columns(&mut reader).ok_or_else(|| bad("chunk"))?;
                let mut line = format!("c {} {x} {z} ", since(takeoff));
                for column in found {
                    let height = column.height.to_be_bytes();
                    write!(line, "{:02x}{:02x}{:02x}{:02x}", column.color, height[0], height[1], column.depth).map_err(|error| error.to_string())?;
                }
                writeln!(out, "{line}").map_err(|error| error.to_string())?;
            }
            _ => {}
        }
    }
}

fn main() {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [address, speed, altitude, settle, seconds, output] = &arguments[..] else {
        eprintln!("usage: flyover <address> <blocks per second> <altitude> <settle seconds> <flight seconds> <output file>");
        exit(2);
    };
    let number = |text: &str, what: &str| -> f64 {
        text.parse().unwrap_or_else(|_| {
            eprintln!("{what} must be a number: {text}");
            exit(2);
        })
    };
    let address: SocketAddr = address.parse().unwrap_or_else(|_| {
        eprintln!("address must look like 127.0.0.1:25565: {address}");
        exit(2);
    });
    let flight = Flight {
        speed: number(speed, "speed"),
        altitude: number(altitude, "altitude"),
        settle: Duration::from_secs_f64(number(settle, "settle")),
        length: Duration::from_secs_f64(number(seconds, "seconds")),
    };
    let file = File::create(output).unwrap_or_else(|error| {
        eprintln!("can't write {output}: {error}");
        exit(1);
    });
    let mut out = BufWriter::new(file);
    if let Err(reason) = fly(address, &flight, &mut out) {
        eprintln!("flyer lost: {reason}");
        exit(1);
    }
    out.flush().unwrap_or_else(|error| {
        eprintln!("can't write {output}: {error}");
        exit(1);
    });
}
