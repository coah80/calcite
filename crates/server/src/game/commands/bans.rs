use crate::players::{ip_key,normalized_ip};

use calcite_brigadier::Suggestions;
use calcite_java::is_inet_address;
use calcite_nbt::Tag;
use calcite_protocol::plain_text;

use super::super::text::Text;
use super::super::{Game, translatable};
use super::arguments::{message, profiles, string};
use super::list::format_list;
use super::message::{CommandError, Message, failure};
use super::source::CommandSource;
use super::suggestions::{Builder, Suggester, matching};
use super::{Ctx, Executor};
use crate::messages::{ConnectionId, Profile};
use crate::players::BanDetails;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("ban targets", ban_default),
    ("ban targets reason", ban_with_reason),
    ("ban-ip target", ban_ip_default),
    ("ban-ip target reason", ban_ip_with_reason),
    ("banlist", list_all),
    ("banlist ips", list_ips),
    ("banlist players", list_players),
    ("pardon targets", pardon),
    ("pardon-ip target", pardon_ip),
];
pub const SUGGESTERS: &[(&str, Suggester)] = &[("pardon targets", suggest_banned), ("pardon-ip target", suggest_banned_ips)];

fn suggest_banned(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    let names = game.shared.players.user_bans().into_iter().map(|(name, _)| name);
    matching(names, builder)
}

fn suggest_banned_ips(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    let ips = game.shared.players.ip_bans().into_iter().map(|(ip, _)| ip);
    matching(ips, builder)
}

fn ban_default(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    ban_players(game, &context.source, targets, None)
}

fn ban_with_reason(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    let reason = game.resolve_message(message(context, "reason"), &context.source)?;
    ban_players(game, &context.source, targets, Some(plain_text(&reason)))
}

fn ban_ip_default(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    ban_ip_or_name(game, &context.source, string(context, "target"), None)
}

fn ban_ip_with_reason(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let reason = game.resolve_message(message(context, "reason"), &context.source)?;
    ban_ip_or_name(game, &context.source, string(context, "target"), Some(plain_text(&reason)))
}

fn list_all(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let players = &game.shared.players;
    let mut entries = players.user_bans();
    entries.extend(players.ip_bans());
    Ok(show_list(game, &context.source, &entries))
}

fn list_ips(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    Ok(show_list(game, &context.source, &game.shared.players.ip_bans()))
}

fn list_players(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    Ok(show_list(game, &context.source, &game.shared.players.user_bans()))
}

fn pardon(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    let mut count = 0;
    for target in targets {
        if !game.shared.players.is_banned(target.id) {
            continue;
        }
        game.shared.players.pardon(&target);
        count += 1;
        game.send_success(
            &context.source,
            || Text::translatable("commands.pardon.success", vec![Tag::String(target.name.clone())]).into_tag(),
            true,
        );
    }
    if count == 0 {
        return Err(failure("commands.pardon.failed", Vec::new()));
    }
    Ok(count)
}

fn pardon_ip(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let ip = string(context, "target");
    if !is_inet_address(ip) {
        return Err(failure("commands.pardonip.invalid", Vec::new()));
    }
    let normalized=normalized_ip(ip);
    let ip=normalized.as_deref().unwrap_or(ip);
    if !game.shared.players.is_ip_banned(ip) {
        return Err(failure("commands.pardonip.failed", Vec::new()));
    }
    game.shared.players.pardon_ip(ip);
    game.send_success(
        &context.source,
        || Text::translatable("commands.pardonip.success", vec![Tag::String(ip.to_owned())]).into_tag(),
        true,
    );
    Ok(1)
}

fn ban_players(
    game: &mut Game,
    source: &CommandSource,
    targets: Vec<Profile>,
    reason: Option<String>,
) -> Result<i32, CommandError> {
    let mut count = 0;
    for target in targets {
        if game.shared.players.is_banned(target.id) {
            continue;
        }
        let details = BanDetails::new(game.source_text_name(source), reason.clone());
        let reason_message = reason_message(&details);
        game.shared.players.ban(&target, details);
        count += 1;
        game.send_success(
            source,
            || {
                Text::translatable("commands.ban.success", vec![Tag::String(target.name.clone()), reason_message])
                    .into_tag()
            },
            true,
        );
        if let Some(id) = game.player_by_uuid(target.id) {
            game.disconnect(id, translatable("multiplayer.disconnect.banned"));
        }
    }
    if count == 0 {
        return Err(failure("commands.ban.failed", Vec::new()));
    }
    Ok(count)
}

fn ban_ip_or_name(
    game: &mut Game,
    source: &CommandSource,
    target: &str,
    reason: Option<String>,
) -> Result<i32, CommandError> {
    if is_inet_address(target) {
        let normalized=normalized_ip(target);
        return ban_ip(game, source, normalized.as_deref().unwrap_or(target), reason);
    }
    match game.player_by_name(target) {
        Some(id) => {
            let ip = ip_key(game.peers[&id].address);
            ban_ip(game, source, &ip, reason)
        }
        None => Err(failure("commands.banip.invalid", Vec::new())),
    }
}

fn ban_ip(game: &mut Game, source: &CommandSource, ip: &str, reason: Option<String>) -> Result<i32, CommandError> {
    if game.shared.players.is_ip_banned(ip) {
        return Err(failure("commands.banip.failed", Vec::new()));
    }
    let players: Vec<ConnectionId> = game
        .in_game()
        .map(|(id, _)| id)
        .filter(|id| ip_key(game.peers[id].address) == ip)
        .collect();
    let details = BanDetails::new(game.source_text_name(source), reason);
    let reason_message = reason_message(&details);
    game.shared.players.ban_ip(ip, details);
    game.send_success(
        source,
        || Text::translatable("commands.banip.success", vec![Tag::String(ip.to_owned()), reason_message]).into_tag(),
        true,
    );
    let count = i32::try_from(players.len()).unwrap_or(i32::MAX);
    if !players.is_empty() {
        let names = format_list(
            players
                .iter()
                .filter_map(|&id| game.player(id))
                .map(|player| player.display_name(&game.scoreboard))
                .collect(),
        );
        game.send_success(
            source,
            || Text::translatable("commands.banip.info", vec![Tag::Int(count), names]).into_tag(),
            true,
        );
    }
    for id in players {
        game.disconnect(id, translatable("multiplayer.disconnect.ip_banned"));
    }
    Ok(count)
}

fn show_list(game: &Game, source: &CommandSource, entries: &[(&str, &BanDetails)]) -> i32 {
    let count = i32::try_from(entries.len()).unwrap_or(i32::MAX);
    if entries.is_empty() {
        game.send_success(source, || Text::translatable("commands.banlist.none", Vec::new()).into_tag(), false);
        return count;
    }
    game.send_success(
        source,
        || Text::translatable("commands.banlist.list", vec![Tag::Int(count)]).into_tag(),
        false,
    );
    for &(name, details) in entries {
        game.send_success(
            source,
            || {
                let args = vec![
                    Tag::String(name.to_owned()),
                    Tag::String(details.source.clone()),
                    reason_message(details),
                ];
                Text::translatable("commands.banlist.entry", args).into_tag()
            },
            false,
        );
    }
    count
}

fn reason_message(details: &BanDetails) -> Tag {
    match &details.reason {
        Some(reason) => Tag::String(reason.clone()),
        None => Text::translatable("multiplayer.disconnect.banned.reason.default", Vec::new()).into_tag(),
    }
}
