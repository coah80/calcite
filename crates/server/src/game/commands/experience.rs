use calcite_nbt::Tag;

use super::super::play::PlayListener;
use super::super::sounds::{LEVEL_UP, LEVEL_UP_PITCH};
use super::super::text::Text;
use super::super::{Game, Listener};
use super::arguments::{entity, integer};
use super::message::{CommandError, failure};
use super::{Ctx, Executor};
use crate::messages::ConnectionId;

const TARGET: &str = "target";
const AMOUNT: &str = "amount";

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("experience add target amount", add_points),
    ("experience add target amount points", add_points),
    ("experience add target amount levels", add_levels),
    ("experience set target amount", set_points),
    ("experience set target amount points", set_points),
    ("experience set target amount levels", set_levels),
    ("experience query target points", query_points),
    ("experience query target levels", query_levels),
];

#[derive(Clone, Copy)]
enum Kind {
    Points,
    Levels,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Points => "points",
            Kind::Levels => "levels",
        }
    }
}

fn add_points(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    add(game, context, Kind::Points)
}

fn add_levels(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    add(game, context, Kind::Levels)
}

fn set_points(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set(game, context, Kind::Points)
}

fn set_levels(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set(game, context, Kind::Levels)
}

fn query_points(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    query(game, context, Kind::Points)
}

fn query_levels(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    query(game, context, Kind::Levels)
}

fn no_players() -> CommandError {
    failure("argument.entity.notfound.player", Vec::new())
}

fn with_player<T>(game: &mut Game, id: ConnectionId, change: impl FnOnce(&mut PlayListener) -> T) -> Option<T> {
    match &mut game.peers.get_mut(&id)?.listener {
        Listener::Play(player) => Some(change(player)),
        _ => None,
    }
}

fn add(game: &mut Game, context: &Ctx, kind: Kind) -> Result<i32, CommandError> {
    let amount = integer(context, AMOUNT);
    let targets = game.get_players(entity(context, TARGET), &context.source)?;
    for &target in &targets {
        let amount = if matches!(kind, Kind::Points) { game.experience_event(target, amount) } else { amount };
        let given = with_player(game, target, |player| {
            let level_up = match kind {
                Kind::Points => player.give_experience_points(amount),
                Kind::Levels => player.give_experience_levels(amount),
            };
            (level_up, player.level_index(), player.position())
        });
        game.level_event(target);
        if let Some((Some(volume), level, position)) = given {
            game.play_sound(level, &LEVEL_UP, position, volume, LEVEL_UP_PITCH);
        }
    }
    Ok(report(game, context, "add", kind, amount, &targets))
}

fn set(game: &mut Game, context: &Ctx, kind: Kind) -> Result<i32, CommandError> {
    let amount = integer(context, AMOUNT);
    let targets = game.get_players(entity(context, TARGET), &context.source)?;
    let mut changed = Vec::new();
    for target in targets {
        let done = with_player(game, target, |player| match kind {
            Kind::Points => player.set_experience_points(amount),
            Kind::Levels => {
                player.set_experience_levels(amount);
                true
            }
        });
        if done == Some(true) {
        game.level_event(target);
            changed.push(target);
        }
    }
    if changed.is_empty() {
        return Err(failure("commands.experience.set.points.invalid", Vec::new()));
    }
    Ok(report(game, context, "set", kind, amount, &changed))
}

fn report(game: &Game, context: &Ctx, action: &str, kind: Kind, amount: i32, players: &[ConnectionId]) -> i32 {
    let message = |form: &str, subject: Tag| {
        let key = format!("commands.experience.{action}.{}.success.{form}", kind.name());
        Text::translatable(&key, vec![Tag::Int(amount), subject]).into_tag()
    };
    game.send_tracked(
        &context.source,
        players,
        |name| message("single", name),
        |count| message("multiple", Tag::Int(count)),
    )
}

fn query(game: &mut Game, context: &Ctx, kind: Kind) -> Result<i32, CommandError> {
    let targets = game.find_players(entity(context, TARGET), &context.source)?;
    let [target] = targets[..] else {
        return Err(no_players());
    };
    let player = game.player(target).ok_or_else(no_players)?;
    let result = match kind {
        Kind::Points => player.experience_points(),
        Kind::Levels => player.experience_level(),
    };
    let arguments = vec![player.display_name(&game.scoreboard), Tag::Int(result)];
    let key = format!("commands.experience.query.{}", kind.name());
    game.send_success(&context.source, || Text::translatable(&key, arguments).into_tag(), false);
    Ok(result)
}
