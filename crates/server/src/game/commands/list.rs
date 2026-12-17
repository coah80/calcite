use calcite_java::uuid::uuid_to_string;
use calcite_nbt::Tag;

use super::super::Game;
use super::super::play::PlayListener;
use super::super::text::Text;
use super::message::CommandError;
use super::{Ctx, Executor};

pub const EXECUTORS: &[(&str, Executor)] = &[("list", list), ("list uuids", list_uuids)];

fn list(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    Ok(format(game, context, |player| player.display_name(&game.scoreboard)))
}

fn list_uuids(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    Ok(format(game, context, |player| {
        Text::translatable(
            "commands.list.nameAndId",
            vec![
                Tag::String(player.profile.name.clone()),
                Tag::String(uuid_to_string(player.profile.id)),
            ],
        )
        .into_tag()
    }))
}

fn format(game: &Game, context: &Ctx, formatter: impl Fn(&PlayListener) -> Tag) -> i32 {
    let names: Vec<Tag> = game.visible_players(&context.source).map(formatter).collect();
    let count = names.len() as i32;
    let max_players = game.shared.properties.max_players;
    game.send_success(
        &context.source,
        || {
            Text::translatable(
                "commands.list.players",
                vec![Tag::Int(count), Tag::Int(max_players), format_list(names)],
            )
            .into_tag()
        },
        false,
    );
    count
}

pub fn format_sorted_names(mut names: Vec<&str>) -> Tag {
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    format_list(names.into_iter().map(|name| Text::literal(name).color("green").into_tag()).collect())
}

pub fn format_list(values: Vec<Tag>) -> Tag {
    if values.len() == 1 {
        return values.into_iter().next().expect("one value");
    }
    let separator = Text::literal(", ").color("gray").into_tag();
    let mut result = Text::empty();
    for (index, value) in values.into_iter().enumerate() {
        if index > 0 {
            result = result.append(separator.clone());
        }
        result = result.append(value);
    }
    result.into_tag()
}
