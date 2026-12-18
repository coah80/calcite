use std::array;
use std::iter;

use calcite_brigadier::{StringReader, Suggestions};
use calcite_java::mth;

use super::message::{CommandError, Message, failure_at};
use super::source::CommandSource;
use super::suggestions::{Builder, suggest_matching};

const RELATIVE: char = '~';
const LOCAL: char = '^';
const SEPARATOR: char = ' ';
const DECIMAL_POINT: char = '.';
const CENTER: f64 = 0.5;
const RIGHT_ANGLE: f32 = 90.0;
const POS3D_INCOMPLETE: &str = "argument.pos3d.incomplete";
const POS2D_INCOMPLETE: &str = "argument.pos2d.incomplete";
const ROTATION_INCOMPLETE: &str = "argument.rotation.incomplete";
const MIXED: &str = "argument.pos.mixed";
const MISSING_DOUBLE: &str = "argument.pos.missing.double";
const MISSING_INT: &str = "argument.pos.missing.int";
const HORIZONTAL_LIMIT: i32 = 30_000_000;
const VERTICAL_LIMIT: i32 = 20_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateType {
    Vec3,
    Offset,
    BlockPos,
    ColumnPos,
    Vec2(bool),
    Rotation,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldCoordinate {
    relative: bool,
    value: f64,
}

const UNUSED: WorldCoordinate = WorldCoordinate {
    relative: false,
    value: 0.0,
};

impl WorldCoordinate {
    fn get(self, original: f64) -> f64 {
        if self.relative { self.value + original } else { self.value }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Coordinates {
    World([WorldCoordinate; 3]),
    Local([f64; 3]),
    LocalFlat([f64; 2]),
}

#[derive(Clone, Copy)]
enum Number {
    Int,
    Double { center: bool },
}

impl Coordinates {
    pub fn position(&self, source: &CommandSource) -> [f64; 3] {
        match self {
            Coordinates::World(axes) => array::from_fn(|axis| axes[axis].get(source.position[axis])),
            Coordinates::Local(offsets) => local_position(source.anchored_position(), source.rotation, *offsets),
            Coordinates::LocalFlat(offsets) => local_flat_position(source.anchored_position(), source.rotation, *offsets),
        }
    }

    pub fn relative_axes(&self) -> [bool; 3] {
        match self {
            Coordinates::World(axes) => axes.map(|axis| axis.relative),
            Coordinates::Local(_) | Coordinates::LocalFlat(_) => [true; 3],
        }
    }

    pub fn block_pos(&self, source: &CommandSource) -> [i32; 3] {
        block_containing(self.position(source))
    }

    pub fn rotation(&self, source: &CommandSource) -> [f32; 2] {
        let [y_rot, x_rot] = source.rotation;
        match self {
            Coordinates::World([x, y, _]) => [y.get(f64::from(y_rot)) as f32, x.get(f64::from(x_rot)) as f32],
            Coordinates::Local(_) | Coordinates::LocalFlat(_) => [0.0, 0.0],
        }
    }
}

pub fn in_spawnable_bounds([x, y, z]: [i32; 3]) -> bool {
    let horizontal = |value: i32| (-HORIZONTAL_LIMIT..HORIZONTAL_LIMIT).contains(&value);
    (-VERTICAL_LIMIT..VERTICAL_LIMIT).contains(&y) && horizontal(x) && horizontal(z)
}

pub fn block_containing(position: [f64; 3]) -> [i32; 3] {
    position.map(|value| value.floor() as i32)
}

fn local_position(origin: [f64; 3], [y_rot, x_rot]: [f32; 2], [left, up, forwards]: [f64; 3]) -> [f64; 3] {
    let turn = |degrees: f32| f64::from(degrees * mth::DEG_TO_RAD);
    let y_cos = mth::cos(turn(y_rot + RIGHT_ANGLE));
    let y_sin = mth::sin(turn(y_rot + RIGHT_ANGLE));
    let x_cos = mth::cos(turn(-x_rot));
    let x_sin = mth::sin(turn(-x_rot));
    let x_cos_up = mth::cos(turn(-x_rot + RIGHT_ANGLE));
    let x_sin_up = mth::sin(turn(-x_rot + RIGHT_ANGLE));
    let ahead = [y_cos * x_cos, x_sin, y_sin * x_cos].map(f64::from);
    let above = [y_cos * x_cos_up, x_sin_up, y_sin * x_cos_up].map(f64::from);
    let side = cross(ahead, above).map(|value| -value);
    array::from_fn(|axis| origin[axis] + (ahead[axis] * forwards + above[axis] * up + side[axis] * left))
}

fn local_flat_position(origin: [f64; 3], [y_rot, _]: [f32; 2], [left, forwards]: [f64; 2]) -> [f64; 3] {
    let turn = |degrees: f32| f64::from(degrees * mth::DEG_TO_RAD);
    let ahead = [mth::cos(turn(y_rot + RIGHT_ANGLE)), 0.0, mth::sin(turn(y_rot + RIGHT_ANGLE))].map(f64::from);
    let side = cross(ahead, [0.0, 1.0, 0.0]).map(|value| -value);
    [
        origin[0] + (ahead[0] * forwards + side[0] * left),
        origin[1] + 0.0,
        origin[2] + (ahead[2] * forwards + side[2] * left),
    ]
}

fn cross([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> [f64; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

pub fn parse(reader: &mut StringReader, kind: CoordinateType) -> Result<Coordinates, CommandError> {
    let local = reader.peek() == Some(LOCAL);
    match kind {
        CoordinateType::Vec3 | CoordinateType::Offset | CoordinateType::BlockPos if local => parse_local(reader),
        CoordinateType::ColumnPos | CoordinateType::Vec2(_) if local => parse_local_flat(reader),
        CoordinateType::Vec3 => parse_world(reader, Number::Double { center: true }, Number::Double { center: false }),
        CoordinateType::Offset => parse_world(reader, Number::Double { center: false }, Number::Double { center: false }),
        CoordinateType::BlockPos => parse_world(reader, Number::Int, Number::Int),
        CoordinateType::ColumnPos => {
            let [x, z] = parse_pair(reader, Number::Int, POS2D_INCOMPLETE)?;
            Ok(Coordinates::World([x, UNUSED, z]))
        }
        CoordinateType::Vec2(center) => {
            let [x, z] = parse_pair(reader, Number::Double { center }, POS2D_INCOMPLETE)?;
            Ok(Coordinates::World([x, UNUSED, z]))
        }
        CoordinateType::Rotation => {
            let [y, x] = parse_pair(reader, Number::Double { center: false }, ROTATION_INCOMPLETE)?;
            Ok(Coordinates::World([x, y, UNUSED]))
        }
    }
}

fn parse_world(reader: &mut StringReader, horizontal: Number, vertical: Number) -> Result<Coordinates, CommandError> {
    let start = reader.cursor();
    let x = parse_coordinate(reader, horizontal)?;
    let y = then(reader, start, POS3D_INCOMPLETE, |reader| parse_coordinate(reader, vertical))?;
    let z = then(reader, start, POS3D_INCOMPLETE, |reader| parse_coordinate(reader, horizontal))?;
    Ok(Coordinates::World([x, y, z]))
}

fn parse_pair(reader: &mut StringReader, number: Number, incomplete: &str) -> Result<[WorldCoordinate; 2], CommandError> {
    if !reader.can_read() {
        return Err(failure_at(incomplete, Vec::new(), reader));
    }
    let start = reader.cursor();
    let first = parse_coordinate(reader, number)?;
    let second = then(reader, start, incomplete, |reader| parse_coordinate(reader, number))?;
    Ok([first, second])
}

fn then<'a, T>(
    reader: &mut StringReader<'a>,
    start: usize,
    incomplete: &str,
    parse: impl FnOnce(&mut StringReader<'a>) -> Result<T, CommandError>,
) -> Result<T, CommandError> {
    if reader.peek() != Some(SEPARATOR) {
        reader.set_cursor(start);
        return Err(failure_at(incomplete, Vec::new(), reader));
    }
    reader.skip();
    parse(reader)
}

fn parse_coordinate(reader: &mut StringReader, number: Number) -> Result<WorldCoordinate, CommandError> {
    match reader.peek() {
        Some(LOCAL) => return Err(failure_at(MIXED, Vec::new(), reader)),
        None => {
            let key = match number {
                Number::Int => MISSING_INT,
                Number::Double { .. } => MISSING_DOUBLE,
            };
            return Err(failure_at(key, Vec::new(), reader));
        }
        Some(_) => {}
    }
    let relative = reader.peek() == Some(RELATIVE);
    if relative {
        reader.skip();
    }
    let start = reader.cursor();
    let value = match number {
        _ if !reader.peek().is_some_and(|c| c != SEPARATOR) => 0.0,
        Number::Int if !relative => f64::from(reader.read_int::<Message>()?),
        _ => reader.read_double::<Message>()?,
    };
    let centered = matches!(number, Number::Double { center: true })
        && !relative
        && !reader.string()[start..reader.cursor()].contains(DECIMAL_POINT);
    Ok(WorldCoordinate {
        relative,
        value: if centered { value + CENTER } else { value },
    })
}

fn parse_local(reader: &mut StringReader) -> Result<Coordinates, CommandError> {
    let start = reader.cursor();
    let left = read_local(reader, start)?;
    let up = then(reader, start, POS3D_INCOMPLETE, |reader| read_local(reader, start))?;
    let forwards = then(reader, start, POS3D_INCOMPLETE, |reader| read_local(reader, start))?;
    Ok(Coordinates::Local([left, up, forwards]))
}

fn parse_local_flat(reader: &mut StringReader) -> Result<Coordinates, CommandError> {
    let start = reader.cursor();
    let left = read_local(reader, start)?;
    let forwards = then(reader, start, POS2D_INCOMPLETE, |reader| read_local(reader, start))?;
    Ok(Coordinates::LocalFlat([left, forwards]))
}

fn read_local(reader: &mut StringReader, start: usize) -> Result<f64, CommandError> {
    match reader.peek() {
        None => Err(failure_at(MISSING_DOUBLE, Vec::new(), reader)),
        Some(LOCAL) => {
            reader.skip();
            if reader.peek().is_some_and(|c| c != SEPARATOR) {
                reader.read_double::<Message>()
            } else {
                Ok(0.0)
            }
        }
        Some(_) => {
            reader.set_cursor(start);
            Err(failure_at(MIXED, Vec::new(), reader))
        }
    }
}

pub fn suggest(kind: CoordinateType, mut builder: Builder) -> Suggestions<Message> {
    let axes = match kind {
        CoordinateType::Vec3 | CoordinateType::Offset | CoordinateType::BlockPos => 3,
        CoordinateType::ColumnPos | CoordinateType::Vec2(_) => 2,
        CoordinateType::Rotation => return Suggestions::empty(),
    };
    let candidates = candidates(builder.remaining(), kind, axes);
    suggest_matching(candidates.iter().map(String::as_str), &mut builder);
    builder.build()
}

fn candidates(remaining: &str, kind: CoordinateType, axes: usize) -> Vec<String> {
    let default = if remaining.starts_with(LOCAL) { LOCAL } else { RELATIVE }.to_string();
    let mut given: Vec<&str> = if remaining.is_empty() { Vec::new() } else { remaining.split(SEPARATOR).collect() };
    while given.last() == Some(&"") {
        given.pop();
    }
    if (!remaining.is_empty() && given.is_empty()) || given.len() >= axes {
        return Vec::new();
    }
    let filled = |count: usize| -> String {
        let fields: Vec<&str> = given.iter().copied().chain(iter::repeat(default.as_str())).take(count).collect();
        fields.join(" ")
    };
    if parse(&mut StringReader::new(&filled(axes)), kind).is_err() {
        return Vec::new();
    }
    (given.len() + 1..=axes).map(filled).collect()
}
