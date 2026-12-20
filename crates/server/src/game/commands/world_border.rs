use calcite_java::format_fixed;
use calcite_nbt::Tag;
use calcite_protocol::play;
use calcite_world::{ABSOLUTE_MAX_SIZE, WorldBorder};

use super::super::Game;
use super::super::text::Text;
use super::arguments::{double, float, integer, position};
use super::message::{CommandError, failure};
use super::{Ctx, Executor};

const DISTANCE: &str = "distance";
const TIME: &str = "time";
const POS: &str = "pos";
const DAMAGE_PER_BLOCK: &str = "damagePerBlock";
const MIN_SIZE: f64 = 1.0;
const MAX_SIZE: f32 = 59_999_968.0;
const TICKS_PER_SECOND: f64 = 20.0;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("worldborder add distance", add),
    ("worldborder add distance time", add),
    ("worldborder set distance", set),
    ("worldborder set distance time", set),
    ("worldborder center pos", center),
    ("worldborder damage amount damagePerBlock", damage_amount),
    ("worldborder damage buffer distance", damage_buffer),
    ("worldborder get", get),
    ("worldborder warning distance distance", warning_distance),
    ("worldborder warning time time", warning_time),
];

fn border<'a>(game: &'a mut Game, context: &Ctx) -> &'a mut WorldBorder {
    &mut game.shared.world.levels[context.source.level].border
}

fn add(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let border = border(game, context);
    let size = border.size() + double(context, DISTANCE);
    let ticks = match context.argument(TIME) {
        Some(_) => border.lerp_time() + i64::from(integer(context, TIME)),
        None => 0,
    };
    set_size(game, context, size, ticks)
}

fn set(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let ticks = context.argument(TIME).map_or(0, |_| i64::from(integer(context, TIME)));
    set_size(game, context, double(context, DISTANCE), ticks)
}

fn set_size(game: &mut Game, context: &Ctx, distance: f64, ticks: i64) -> Result<i32, CommandError> {
    let level = context.source.level;
    let border = border(game, context);
    let current = border.size();
    if current == distance {
        return Err(failure("commands.worldborder.set.failed.nochange", Vec::new()));
    }
    if distance < MIN_SIZE {
        return Err(failure("commands.worldborder.set.failed.small", Vec::new()));
    }
    if distance > f64::from(MAX_SIZE) {
        return Err(failure("commands.worldborder.set.failed.big", vec![Tag::Double(f64::from(MAX_SIZE))]));
    }
    let formatted = Tag::String(format_fixed(distance, 1));
    let (packet, message) = if ticks > 0 {
        border.lerp_size_between(current, distance, ticks);
        let key = if distance > current { "commands.worldborder.set.grow" } else { "commands.worldborder.set.shrink" };
        let packet = play::set_border_lerp_size(border.size(), border.lerp_target(), border.lerp_time());
        (packet, Text::translatable(key, vec![formatted, seconds(ticks)]))
    } else {
        border.set_size(distance);
        let packet = play::set_border_size(border.lerp_target());
        (packet, Text::translatable("commands.worldborder.set.immediate", vec![formatted]))
    };
    game.broadcast_border(level, &packet);
    game.send_success(&context.source, || message.into_tag(), true);
    Ok((distance - current) as i32)
}

fn center(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let [x, _, z] = position(context, POS).position(&context.source);
    let (x, z) = (f64::from(x as f32), f64::from(z as f32));
    let level = context.source.level;
    let border = border(game, context);
    if border.center() == (x, z) {
        return Err(failure("commands.worldborder.center.failed", Vec::new()));
    }
    if x.abs() > ABSOLUTE_MAX_SIZE || z.abs() > ABSOLUTE_MAX_SIZE {
        return Err(failure("commands.worldborder.set.failed.far", vec![Tag::Double(ABSOLUTE_MAX_SIZE)]));
    }
    border.set_center(x, z);
    game.broadcast_border(level, &play::set_border_center(x, z));
    let arguments = vec![Tag::String(format_fixed(x, 2)), Tag::String(format_fixed(z, 2))];
    game.send_success(
        &context.source,
        || Text::translatable("commands.worldborder.center.success", arguments).into_tag(),
        true,
    );
    Ok(0)
}

fn damage_amount(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let amount = float(context, DAMAGE_PER_BLOCK);
    let border = border(game, context);
    if border.damage_per_block() == f64::from(amount) {
        return Err(failure("commands.worldborder.damage.amount.failed", Vec::new()));
    }
    border.set_damage_per_block(f64::from(amount));
    let argument = Tag::String(format_fixed(f64::from(amount), 2));
    game.send_success(
        &context.source,
        || Text::translatable("commands.worldborder.damage.amount.success", vec![argument]).into_tag(),
        true,
    );
    Ok(amount as i32)
}

fn damage_buffer(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let distance = float(context, DISTANCE);
    let border = border(game, context);
    if border.safe_zone() == f64::from(distance) {
        return Err(failure("commands.worldborder.damage.buffer.failed", Vec::new()));
    }
    border.set_safe_zone(f64::from(distance));
    let argument = Tag::String(format_fixed(f64::from(distance), 2));
    game.send_success(
        &context.source,
        || Text::translatable("commands.worldborder.damage.buffer.success", vec![argument]).into_tag(),
        true,
    );
    Ok(distance as i32)
}

fn get(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let size = border(game, context).size();
    game.send_success(
        &context.source,
        || Text::translatable("commands.worldborder.get", vec![Tag::String(format_fixed(size, 0))]).into_tag(),
        false,
    );
    Ok((size + 0.5).floor() as i32)
}

fn warning_distance(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let distance = integer(context, DISTANCE);
    let level = context.source.level;
    let border = border(game, context);
    if border.warning_blocks() == distance {
        return Err(failure("commands.worldborder.warning.distance.failed", Vec::new()));
    }
    border.set_warning_blocks(distance);
    game.broadcast_border(level, &play::set_border_warning_distance(distance));
    game.send_success(
        &context.source,
        || Text::translatable("commands.worldborder.warning.distance.success", vec![Tag::Int(distance)]).into_tag(),
        true,
    );
    Ok(distance)
}

fn warning_time(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let ticks = integer(context, TIME);
    let level = context.source.level;
    let border = border(game, context);
    if border.warning_time() == ticks {
        return Err(failure("commands.worldborder.warning.time.failed", Vec::new()));
    }
    border.set_warning_time(ticks);
    game.broadcast_border(level, &play::set_border_warning_delay(ticks));
    game.send_success(
        &context.source,
        || Text::translatable("commands.worldborder.warning.time.success", vec![seconds(i64::from(ticks))]).into_tag(),
        true,
    );
    Ok(ticks)
}

fn seconds(ticks: i64) -> Tag {
    Tag::String(format_fixed(ticks as f64 / TICKS_PER_SECOND, 2))
}
