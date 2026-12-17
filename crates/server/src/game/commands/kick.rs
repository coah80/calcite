use calcite_protocol::Component;

use super::super::Game;
use super::super::text::Text;
use super::arguments::{entity, message};
use super::message::{CommandError, failure};
use super::{Ctx, Executor};
use crate::messages::ConnectionId;

pub const EXECUTORS: &[(&str, Executor)] = &[("kick targets", kick_default), ("kick targets reason", kick_with_reason)];

fn kick_default(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_players(entity(context, "targets"), &context.source)?;
    let reason = Text::translatable("multiplayer.disconnect.kicked", Vec::new()).into_tag();
    kick(game, context, targets, reason)
}

fn kick_with_reason(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_players(entity(context, "targets"), &context.source)?;
    let reason = game.resolve_message(message(context, "reason"), &context.source)?;
    kick(game, context, targets, reason)
}

fn kick(game: &mut Game, context: &Ctx, targets: Vec<ConnectionId>, reason: calcite_nbt::Tag) -> Result<i32, CommandError> {
    let mut count = 0;
    let mut cancelled=false;
    for target in targets {
        let Some(name) = game.player(target).map(|player| player.display_name(&game.scoreboard)) else {
            continue;
        };
        if !game.disconnect_for(target,Component::Tag(reason.clone()),"KICK_COMMAND"){cancelled=true;continue;}
        game.send_success(
            &context.source,
            || Text::translatable("commands.kick.success", vec![name, reason.clone()]).into_tag(),
            true,
        );
        count += 1;
    }
    if count == 0 && !cancelled {
        return Err(failure("commands.kick.owner.failed", Vec::new()));
    }
    Ok(count)
}
