mod config;
mod discover;
mod features;
mod filter;
mod format;
mod metadata;
mod loot_tags;
mod registry_load;
mod registry_tags;
mod reload;
mod resources;
mod selection;
mod startup;
mod tags;
mod world_registries;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use calcite_data::PackFile;
use calcite_nbt::Tag;

use super::text::Text;
use crate::world::validation::DirectoryValidator;

pub use config::PACKS;
pub use features::{Features, hash_set_order};
pub use resources::Resources;
pub use selection::Packs;
pub use reload::{LoadedResources, load_startup_resources};
pub use startup::{LOAD_FAILED, StartupPacks, failure_with, load_startup_registries, select_startup_packs};
pub use tags::{build_tags, load_tags, tags_dir};

const NAME_AND_SOURCE: &str = "pack.nameAndSource";
const SQUARE_BRACKETS: &str = "chat.square_brackets";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackSource {
    BuiltIn,
    Feature,
    World,
}

impl PackSource {
    fn decoration(self) -> &'static str {
        match self {
            PackSource::BuiltIn => "pack.source.builtin",
            PackSource::Feature => "pack.source.feature",
            PackSource::World => "pack.source.world",
        }
    }

    pub fn adds_automatically(self) -> bool {
        self != PackSource::Feature
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Bottom,
}

impl Position {
    pub fn insert(self, selected: &mut Vec<String>, id: String) {
        match self {
            Position::Top => selected.push(id),
            Position::Bottom => selected.insert(0, id),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Contents {
    BuiltIn(&'static [PackFile]),
    Folder { root: PathBuf, overlays: Vec<String> },
    Zip { file: PathBuf, prefix: String, overlays: Vec<String> },
}

#[derive(Debug, Clone)]
pub struct Pack {
    pub id: String,
    title: Tag,
    description: Tag,
    pub source: PackSource,
    pub compatible: bool,
    pub features: Features,
    pub position: Position,
    pub contents: Contents,
}

impl Pack {
    pub fn listed(&self) -> String {
        if self.compatible {
            return self.id.clone();
        }
        format!("{} (incompatible)", self.id)
    }

    pub fn chat_link(&self, enabled: bool) -> Tag {
        let decorated = Text::translatable(
            NAME_AND_SOURCE,
            vec![
                Tag::String(self.id.clone()),
                Text::translatable(self.source.decoration(), Vec::new()).into_tag(),
            ],
        )
        .color("gray")
        .into_tag();
        let hover = Text::empty()
            .append(self.title.clone())
            .append(Tag::String("\n".to_owned()))
            .append(self.description.clone())
            .into_tag();
        Text::translatable(SQUARE_BRACKETS, vec![decorated])
            .color(if enabled { "green" } else { "red" })
            .insertion(&escape_if_required(&self.id))
            .hover_text(hover)
            .into_tag()
    }
}

pub fn escape_if_required(text: &str) -> String {
    let unquoted = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'));
    if unquoted {
        return text.to_owned();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        if c == '\\' || c == '"' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

pub struct PackRepository {
    folder: PathBuf,
    validator: DirectoryValidator,
    available: BTreeMap<String, Pack>,
    plugin_packs: Vec<calcite_plugins::DataPack>,
    selected: Vec<String>,
}

impl PackRepository {
    pub fn new(world_dir: &Path, validator: DirectoryValidator) -> PackRepository {
        PackRepository {
            folder: world_dir.join(&PACKS.folder),
            validator,
            available: BTreeMap::new(),
            plugin_packs: Vec::new(),
            selected: Vec::new(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn reload(&mut self) {
        let current = std::mem::take(&mut self.selected);
        self.available = discover::discover(&self.folder, &self.validator, &self.plugin_packs);
        self.set_selected(&current);
    }

    pub fn set_selected(&mut self, ids: &[String]) {
        self.selected = ids.iter().filter(|id| self.available.contains_key(*id)).cloned().collect();
    }

    pub fn available(&self) -> impl Iterator<Item = &Pack> {
        self.available.values()
    }

    pub fn available_ids(&self) -> impl Iterator<Item = &str> {
        self.available.keys().map(String::as_str)
    }

    pub fn pack(&self, id: &str) -> Option<&Pack> {
        self.available.get(id)
    }

    pub fn selected_ids(&self) -> &[String] {
        &self.selected
    }

    pub fn selected(&self) -> Vec<&Pack> {
        self.selected.iter().filter_map(|id| self.available.get(id)).collect()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|known| known == id)
    }

    pub fn requested_features(&self) -> Features {
        self.selected().iter().fold(Features::default(), |features, pack| features.join(pack.features))
    }

    pub fn disabled_ids(&self) -> Vec<String> {
        self.available.keys().filter(|id| !self.is_selected(id)).cloned().collect()
    }
}
