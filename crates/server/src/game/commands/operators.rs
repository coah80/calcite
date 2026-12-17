use calcite_brigadier::Suggestions;
use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::Text;
use super::arguments::profiles;
use super::message::{CommandError, Message, failure};
use super::suggestions::{Builder, Suggester, matching};
use super::{Ctx, Executor};

pub const EXECUTORS: &[(&str, Executor)] = &[("op targets", op), ("deop targets", deop)];
pub const SUGGESTERS: &[(&str, Suggester)] = &[("op targets", suggest_non_operators), ("deop targets", suggest_operators)];

fn suggest_non_operators(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    let players = &game.shared.players;
    let names = game
        .in_game()
        .filter(|(_, player)| !players.is_op(player.profile.id))
        .map(|(_, player)| player.profile.name.as_str());
    matching(names, builder)
}

fn suggest_operators(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    matching(game.shared.players.op_names(), builder)
}

impl Game {
    pub(in crate::game) fn change_operator(&mut self, profile: &crate::messages::Profile, enabled: bool) -> bool {
        if self.shared.players.is_op(profile.id) == enabled {
            return false;
        }
        if enabled {
            self.shared.players.op(profile, self.shared.properties.op_permission_level);
        } else if !self.shared.players.deop(profile.id) {
            return false;
        }
        if let Some(id) = self.player_by_uuid(profile.id) {
            self.send_player_permission_level(id);
        }
        true
    }
}

fn op(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    let mut count = 0;
    for target in targets {
        if !game.change_operator(&target, true) {
            continue;
        }
        count += 1;
        game.send_success(
            &context.source,
            || Text::translatable("commands.op.success", vec![Tag::String(target.name.clone())]).into_tag(),
            true,
        );
    }
    if count == 0 {
        return Err(failure("commands.op.failed", Vec::new()));
    }
    Ok(count)
}

fn deop(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    let mut count = 0;
    for target in targets {
        if !game.change_operator(&target, false) {
            continue;
        }
        count += 1;
        game.send_success(
            &context.source,
            || Text::translatable("commands.deop.success", vec![Tag::String(target.name.clone())]).into_tag(),
            true,
        );
    }
    if count == 0 {
        return Err(failure("commands.deop.failed", Vec::new()));
    }
    game.kick_unlisted_players();
    Ok(count)
}
