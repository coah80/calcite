use super::super::Game;
use super::super::text::Text;
use super::super::weather::{RAIN_DELAY, RAIN_DURATION, THUNDER_DURATION, sample};
use super::arguments::integer;
use super::message::CommandError;
use super::{Ctx, Executor};

const DURATION: &str = "duration";
const NO_DURATION: i32 = -1;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("weather clear", clear),
    ("weather clear duration", clear),
    ("weather rain", rain),
    ("weather rain duration", rain),
    ("weather thunder", thunder),
    ("weather thunder duration", thunder),
];

enum Kind {
    Clear,
    Rain,
    Thunder,
}

fn clear(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set(game, context, Kind::Clear)
}

fn rain(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set(game, context, Kind::Rain)
}

fn thunder(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set(game, context, Kind::Thunder)
}

fn set(game: &mut Game, context: &Ctx, kind: Kind) -> Result<i32, CommandError> {
    let given = context.argument(DURATION).map(|_| integer(context, DURATION));
    let (default, key) = match kind {
        Kind::Clear => (RAIN_DELAY, "commands.weather.set.clear"),
        Kind::Rain => (RAIN_DURATION, "commands.weather.set.rain"),
        Kind::Thunder => (THUNDER_DURATION, "commands.weather.set.thunder"),
    };
    let world = &mut game.shared.world;
    let duration = given.unwrap_or_else(|| sample(&mut world.levels[context.source.level].random, default));
    let next = match kind {
        Kind::Clear => calcite_plugins::Weather { clear_ticks: duration, ..Default::default() },
        Kind::Rain | Kind::Thunder => calcite_plugins::Weather { rain_ticks: duration, thunder_ticks: duration, raining: true, thundering: matches!(kind, Kind::Thunder), clear_ticks: 0 },
    };
    game.change_weather(context.source.level, "COMMAND", next);
    game.send_success(&context.source, || Text::translatable(key, Vec::new()).into_tag(), true);
    Ok(given.unwrap_or(NO_DURATION))
}
