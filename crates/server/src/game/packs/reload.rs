use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use calcite_advancements::{build, install_advancements};
use calcite_data::{TagSet, install_recipes, install_tags, restore_tags, tags};
use calcite_loot::install_loot;
use calcite_recipes::finalize;
use calcite_protocol::play;

use super::super::functions::{FunctionLibrary, FunctionLoad, WORKER_THREAD};
use super::super::commands::{self, CommandSource, Source};
use super::super::{Game, Listener, send};
use super::registry_load::{RegistryErrors, load_reloadable};
use super::registry_tags::load_registry_tags;
use super::{Pack, Packs, Resources};
use calcite_registries::LoadedRegistry;
use crate::log;

const SERVER_THREAD: &str = "Server thread";
use crate::log::MAIN_THREAD;
const RELOAD_FAILED: &str = "Failed to execute reload";
const COMPLETION_EXCEPTION: &str = "java.util.concurrent.CompletionException";

fn install_tree(advancements: Vec<(String, calcite_advancements::Decoded)>) {
    let built = build(advancements);
    if !built.orphans.is_empty() {
        log::error_from(WORKER_THREAD, &format!("Couldn't load advancements: [{}]", built.orphans.join(", ")));
    }
    log::info_from(WORKER_THREAD, &format!("Loaded {} advancements", built.tree_size()));
    install_advancements(built.set);
}

const STRUCTURE_FOLDER: &str = "structure";
const STRUCTURE_SUFFIX: &str = ".nbt";

fn structure_files(resources: &Resources) -> HashMap<String, Vec<u8>> {
    resources
        .list(STRUCTURE_FOLDER, STRUCTURE_SUFFIX, WORKER_THREAD)
        .into_iter()
        .filter_map(|(id, resource)| Some((id.strip(STRUCTURE_FOLDER, STRUCTURE_SUFFIX)?, resource.bytes().ok()?)))
        .collect()
}

pub struct LoadedResources {
    pub library: FunctionLibrary,
    pub structures: HashMap<String, Vec<u8>>,
}

pub fn load_startup_resources(packs: &Packs, world: &[LoadedRegistry], function_permission_level: u8) -> Result<LoadedResources, RegistryErrors> {
    let selected = packs.repository.selected();
    let resources = Resources::open(&selected, None);
    let previous = tags();
    install_tags(load_registry_tags(&resources, None, WORKER_THREAD));
    calcite_worldgen::tables::install(world);
    commands::set_features(packs.features.names());
    LazyLock::force(&commands::COMMANDS);
    let compilation: Source = Rc::new(CommandSource::compilation(function_permission_level, !packs.repository.plugin_packs.is_empty()));
    let (loaded, recipe_warnings) = load_reloadable_resources(&resources, previous, &compilation, (true, MAIN_THREAD))?;
    Game::log_recipe_warnings(&recipe_warnings, false);
    crate::game::enchanted_conditions::decode_enchantment_conditions();
    Ok(loaded)
}

fn load_reloadable_resources(
    resources: &Resources,
    previous: Arc<TagSet>,
    compilation: &Source,
    (startup, thread): (bool, &str),
) -> Result<(LoadedResources, Vec<String>), RegistryErrors> {
    let recipes = match load_reloadable(resources, WORKER_THREAD) {
        Ok(loaded) => {
            install_loot(loaded.loot);
            crate::game::entities::mob::trading::install_catalog(loaded.trades);
            install_tree(loaded.advancements);
            loaded.recipes
        }
        Err(mut errors) => {
            restore_tags(previous);
            errors.log(WORKER_THREAD);
            return Err(errors);
        }
    };
    if startup {
        super::super::gametest::load_test_environments();
        super::super::gametest::load_test_instances();
    }
    let recipes = finalize(recipes);
    install_recipes(recipes.data);
    let library = FunctionLibrary::load(&FunctionLoad { resources, compilation, thread });
    Ok((LoadedResources { library, structures: structure_files(resources) }, recipes.warnings))
}

impl Game {
    fn reload_packs(&self, ids: &[String]) -> Result<(LoadedResources, Vec<String>), RegistryErrors> {
        let packs: Vec<Pack> = ids.iter().filter_map(|id| self.packs.repository.pack(id).cloned()).collect();
        let selected: Vec<&Pack> = packs.iter().collect();
        let resources = Resources::open(&selected, Some(SERVER_THREAD));
        let previous = tags();
        install_tags(load_registry_tags(&resources, Some(&previous), SERVER_THREAD));
        load_reloadable_resources(&resources, previous, &self.compilation_source(), (false, SERVER_THREAD))
    }

    pub(in crate::game) fn send_reloaded_recipes(&self) {
        for (id, player) in self.in_game() {
            for packet in player.reloaded_recipes() {
                send(&self.peers[&id].commands, packet);
            }
        }
    }

    pub(in crate::game) fn install_resources(&mut self, loaded: LoadedResources) {
        self.shared.world.templates.lock().set_pack_files(loaded.structures);
        self.functions.replace_library(loaded.library);
    }

    fn log_recipe_warnings(warnings: &[String], reloading: bool) {
        let thread = if reloading { SERVER_THREAD } else { MAIN_THREAD };
        for warning in warnings {
            log::warn_from(thread, warning);
        }
    }

    pub(in crate::game) fn reload_resources(&mut self, ids: Vec<String>) -> bool {
        let (loaded, recipe_warnings) = match self.reload_packs(&ids) {
            Ok(loaded) => loaded,
            Err(errors) => {
                let mut lines = vec![format!("{COMPLETION_EXCEPTION}: {}", errors.exception()[0])];
                lines.extend(errors.exception().into_iter().map(|line| format!("Caused by: {line}")));
                log::warn_from(SERVER_THREAD, &format!("{RELOAD_FAILED}\n{}", lines.join("\n")));
                return false;
            }
        };
        crate::crafting::clear_recipe_cache();
        self.packs.select(&ids);
        Game::log_recipe_warnings(&recipe_warnings, true);
        for (_, player) in self.in_game() {
            self.save_player(player);
        }
        let joined = self.joined.clone();
        for id in &joined {
            if let Some(peer) = self.peers.get_mut(id)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.reload_advancements(&self.shared);
            }
        }
        match play::update_tags(&tags()) {
            Ok(packet) => {
                for (id, _) in self.in_game() {
                    send(&self.peers[&id].commands, packet.clone());
                }
            }
            Err(error) => log::error(&format!("Failed to encode the tags: {error:?}")),
        }
        self.send_reloaded_recipes();
        self.install_resources(loaded);
        self.with_plugins(|plugins, game| plugins.server_load(game, true));
        true
    }
}
