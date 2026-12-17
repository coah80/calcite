use std::fs;
use std::io;

use calcite_brigadier::Suggestions;
use calcite_java::gson::{self, Json, Style};
use calcite_nbt::{Tag,text::component_json};

use super::super::Game;
use super::super::component::encode;
use super::super::packs::{Features, PACKS, Pack, PackSource, escape_if_required};
use super::super::text::Text;
use super::arguments::{component, string};
use super::list::format_list;
use super::message::{CommandError, Message, failure};
use super::suggestions::{Builder, Suggester, suggest_matching};
use super::{Ctx, Executor};
use crate::log;

const NAME: &str = "name";
const EXISTING: &str = "existing";
const ID: &str = "id";
const DESCRIPTION: &str = "description";
const JSON_STYLE: Style = Style {
    pretty: true,
    html_safe: false,
};

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("datapack enable name", enable_default),
    ("datapack enable name after existing", enable_after),
    ("datapack enable name before existing", enable_before),
    ("datapack enable name last", enable_last),
    ("datapack enable name first", enable_first),
    ("datapack disable name", disable),
    ("datapack list", list),
    ("datapack list available", list_available),
    ("datapack list enabled", list_enabled),
    ("datapack create id description", create),
];

pub const SUGGESTERS: &[(&str, Suggester)] = &[
    ("datapack enable name", suggest_unselected),
    ("datapack enable name after existing", suggest_selected),
    ("datapack enable name before existing", suggest_selected),
    ("datapack disable name", suggest_selected),
];

fn suggest_selected(game: &Game, _: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    let ids: Vec<String> = game.packs.repository.selected_ids().iter().map(|id| escape_if_required(id)).collect();
    suggest_matching(ids.iter().map(String::as_str), &mut builder);
    builder.build()
}

fn suggest_unselected(game: &Game, _: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    let repository = &game.packs.repository;
    let ids: Vec<String> = repository
        .available()
        .filter(|pack| pack.features.is_subset_of(game.packs.features) && !repository.is_selected(&pack.id))
        .map(|pack| escape_if_required(&pack.id))
        .collect();
    suggest_matching(ids.iter().map(String::as_str), &mut builder);
    builder.build()
}

fn pack(game: &Game, context: &Ctx, name: &str, enabling: bool) -> Result<Pack, CommandError> {
    let id = string(context, name);
    let repository = &game.packs.repository;
    let Some(pack) = repository.pack(id) else {
        return Err(failure("commands.datapack.unknown", vec![Tag::String(id.to_owned())]));
    };
    let enabled = repository.is_selected(id);
    if enabling && enabled {
        return Err(failure("commands.datapack.enable.failed", vec![Tag::String(id.to_owned())]));
    }
    if !enabling && !enabled {
        return Err(failure("commands.datapack.disable.failed", vec![Tag::String(id.to_owned())]));
    }
    let available = game.packs.features;
    if !enabling && !pack.features.is_empty() && pack.source == PackSource::Feature {
        return Err(failure("commands.datapack.disable.failed.feature", vec![Tag::String(id.to_owned())]));
    }
    if !pack.features.is_subset_of(available) {
        let missing = Features::missing(available, pack.features);
        return Err(failure(
            "commands.datapack.enable.failed.no_flags",
            vec![Tag::String(id.to_owned()), Tag::String(missing)],
        ));
    }
    Ok(pack.clone())
}

fn enable(
    game: &mut Game,
    context: &Ctx,
    insert: impl FnOnce(&Game, &mut Vec<String>, String) -> Result<(), CommandError>,
) -> Result<i32, CommandError> {
    let pack = pack(game, context, NAME, true)?;
    let mut selected = game.packs.repository.selected_ids().to_vec();
    insert(game, &mut selected, pack.id.clone())?;
    game.send_success(
        &context.source,
        || Text::translatable("commands.datapack.modify.enable", vec![pack.chat_link(true)]).into_tag(),
        true,
    );
    let count = selected.len() as i32;
    if !game.reload_resources(selected) {
        game.send_failure(&context.source, Text::translatable(super::reload::RELOAD_FAILURE, Vec::new()).into_tag());
    }
    Ok(count)
}

fn enable_default(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let position = pack(game, context, NAME, true)?.position;
    enable(game, context, |_, selected, id| {
        position.insert(selected, id);
        Ok(())
    })
}

fn enable_after(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    enable(game, context, |game, selected, id| {
        let existing = pack(game, context, EXISTING, false)?;
        let index = selected.iter().position(|known| *known == existing.id).map_or(0, |index| index + 1);
        selected.insert(index, id);
        Ok(())
    })
}

fn enable_before(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    enable(game, context, |game, selected, id| {
        let existing = pack(game, context, EXISTING, false)?;
        let index = selected.iter().position(|known| *known == existing.id).unwrap_or(0);
        selected.insert(index, id);
        Ok(())
    })
}

fn enable_last(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    enable(game, context, |_, selected, id| {
        selected.push(id);
        Ok(())
    })
}

fn enable_first(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    enable(game, context, |_, selected, id| {
        selected.insert(0, id);
        Ok(())
    })
}

fn disable(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let pack = pack(game, context, NAME, false)?;
    let mut selected = game.packs.repository.selected_ids().to_vec();
    selected.retain(|id| *id != pack.id);
    game.send_success(
        &context.source,
        || Text::translatable("commands.datapack.modify.disable", vec![pack.chat_link(true)]).into_tag(),
        true,
    );
    let count = selected.len() as i32;
    if !game.reload_resources(selected) {
        game.send_failure(&context.source, Text::translatable(super::reload::RELOAD_FAILURE, Vec::new()).into_tag());
    }
    Ok(count)
}

fn list(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    Ok(list_enabled(game, context)? + list_available(game, context)?)
}

fn list_available(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    game.packs.repository.reload();
    let repository = &game.packs.repository;
    let features = game.packs.features;
    let unselected: Vec<Tag> = repository
        .available()
        .filter(|pack| !repository.is_selected(&pack.id) && pack.features.is_subset_of(features))
        .map(|pack| pack.chat_link(false))
        .collect();
    let count = unselected.len() as i32;
    let message = || {
        if unselected.is_empty() {
            Text::translatable("commands.datapack.list.available.none", Vec::new()).into_tag()
        } else {
            let arguments = vec![Tag::Int(count), format_list(unselected.clone())];
            Text::translatable("commands.datapack.list.available.success", arguments).into_tag()
        }
    };
    game.send_success(&context.source, message, false);
    Ok(count)
}

fn list_enabled(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    game.packs.repository.reload();
    let links: Vec<Tag> = game.packs.repository.selected().iter().map(|pack| pack.chat_link(true)).collect();
    let count = links.len() as i32;
    let message = || {
        if links.is_empty() {
            Text::translatable("commands.datapack.list.enabled.none", Vec::new()).into_tag()
        } else {
            let arguments = vec![Tag::Int(count), format_list(links.clone())];
            Text::translatable("commands.datapack.list.enabled.success", arguments).into_tag()
        }
    };
    game.send_success(&context.source, message, false);
    Ok(count)
}

fn create(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let id = string(context, ID).to_owned();
    let description = game.resolve_component(&context.source, component(context, DESCRIPTION))?;
    let id_tag = || vec![Tag::String(id.clone())];
    if id == "." || id == ".." || !id.chars().all(|c| matches!(c, '-' | '.' | '_' | 'a'..='z' | '0'..='9')) || id.is_empty() {
        return Err(failure("commands.datapack.create.invalid_name", id_tag()));
    }
    if !portable(&id) {
        return Err(failure("commands.datapack.create.invalid_full_name", id_tag()));
    }
    let folder = game.packs.repository.folder().to_path_buf();
    let dir = folder.join(&id);
    if dir.exists() {
        return Err(failure("commands.datapack.create.already_exists", id_tag()));
    }
    let metadata = Json::Object(vec![("pack".to_owned(), pack_section(&encode(&description)))]);
    let written = fs::create_dir(&dir)
        .and_then(|()| fs::create_dir(dir.join(&PACKS.data_folder)))
        .and_then(|()| fs::write(dir.join(&PACKS.metadata_file), gson::to_string(&metadata, JSON_STYLE)));
    if let Err(error) = written {
        log_io_failure(&folder, &error);
        return Err(failure("commands.datapack.create.io_failure", id_tag()));
    }
    game.send_success(
        &context.source,
        || Text::translatable("commands.datapack.create.success", id_tag()).into_tag(),
        true,
    );
    Ok(1)
}

fn log_io_failure(folder: &std::path::Path, error: &io::Error) {
    let shown = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    log::warn(&format!("Failed to create pack at {}\n{error}", shown.display()));
}

fn portable(name: &str) -> bool {
    if name.ends_with('.') {
        return false;
    }
    let upper = name.to_ascii_uppercase();
    let base = upper.split('.').next().unwrap_or_default();
    let reserved = ["CON", "PRN", "AUX", "NUL", "CLOCK$"];
    let numbered = (base.starts_with("COM") || base.starts_with("LPT"))
        && base.len() == 4
        && base.as_bytes()[3].is_ascii_digit()
        && base.as_bytes()[3] != b'0';
    let base_matches = reserved.contains(&base) || numbered || base == "COM";
    !(base_matches && (upper == base || upper.starts_with(&format!("{base}."))))
}

fn pack_section(description: &Tag) -> Json {
    let [major, minor] = calcite_data::DATA_PACK_FORMAT;
    let min = if minor == 0 {
        Json::Int(i64::from(major))
    } else {
        Json::Array(vec![Json::Int(i64::from(major)), Json::Int(i64::from(minor))])
    };
    Json::Object(vec![
        (DESCRIPTION.to_owned(), component_json(description)),
        ("min_format".to_owned(), min),
        ("max_format".to_owned(), Json::Int(i64::from(major))),
    ])
}

