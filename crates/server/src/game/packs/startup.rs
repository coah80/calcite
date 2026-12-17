use std::path::Path;

use calcite_registries::{KnownPack, LoadedRegistry};
use calcite_world::LevelData;

use super::Resources;
use super::registry_load::RegistryErrors;
use super::selection::Packs;
use super::world_registries::{KnownPackNames, known_pack, load_world_registries};
use crate::config::Configuration;
use crate::game::WORKER_THREAD;
use crate::log;
use crate::options::Options;
use crate::properties::ServerProperties;
use crate::world::creation;
use crate::world::validation::DirectoryValidator;

use crate::log::MAIN_THREAD;
const EXECUTION_EXCEPTION: &str = "java.util.concurrent.ExecutionException";
pub const LOAD_FAILED: &str = "Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with --safeMode";

pub struct StartupPacks {
    pub packs: Packs,
    pub world: Vec<LoadedRegistry>,
    pub offered: Vec<KnownPack>,
}

pub fn load_failure(errors: &RegistryErrors) -> String {
    failure_with(LOAD_FAILED, errors)
}

pub fn failure_with(headline: &str, errors: &RegistryErrors) -> String {
    let exception = errors.exception();
    let mut lines = vec![headline.to_owned(), format!("{EXECUTION_EXCEPTION}: {}", exception[0])];
    lines.extend(exception.into_iter().map(|line| format!("Caused by: {line}")));
    lines.join("\n")
}

pub fn select_startup_packs((world_dir, validator): (&Path, DirectoryValidator), has_world_data: bool, properties: &ServerProperties, (options, configuration): (&Options, &Configuration), plugin_packs: Vec<calcite_plugins::DataPack>) -> Option<StartupPacks> {
    let stored = if has_world_data { LevelData::load(world_dir).ok() } else { None };
    let lists = match &stored {
        Some(data) => data.data_packs.clone(),
        None => Some(creation::initial_packs(properties, options.has("demo"))),
    };
    let features = stored.as_ref().and_then(|data| data.enabled_features.clone());
    let packs = Packs::configure((world_dir, validator), lists.as_ref(), features.as_deref(), (!has_world_data, options.has("safeMode")), plugin_packs);
    match load_startup_registries(packs, configuration) {
        Ok(startup_packs) => Some(startup_packs),
        Err(errors) => {
            log::warn_from(MAIN_THREAD, &load_failure(&errors));
            None
        }
    }
}

pub fn load_startup_registries(packs: Packs, configuration: &Configuration) -> Result<StartupPacks, RegistryErrors> {
    let names = KnownPackNames { namespace: configuration.known_pack_namespace.clone(), core: configuration.known_pack_id.clone() };
    let selected = packs.repository.selected();
    let resources = Resources::open(&selected, Some(MAIN_THREAD));
    let world = match load_world_registries(&resources, &selected, &names, WORKER_THREAD) {
        Ok(world) => world,
        Err(mut errors) => {
            errors.log(WORKER_THREAD);
            return Err(errors);
        }
    };
    calcite_registries::install(&world);
    let offered = selected.iter().filter_map(|pack| known_pack(pack, &names)).collect();
    Ok(StartupPacks { packs, world, offered })
}
