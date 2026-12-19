mod flat_settings;
mod presets;
mod seed;

pub use presets::{baked, preset_dimension};

use std::path::Path;

use calcite_world::{DataPackLists, LevelData, SavedDataError, WorldGenSettings};

use super::generation::lacks_flat_biome;
use crate::game::WORKER_THREAD;
use crate::log;
use crate::properties::ServerProperties;

const DEMO_PRESET: &str = "minecraft:normal";
const DEMO_GENERATOR_SETTINGS: &str = "{}";
const DEMO_SEED: &str = "North Carolina";
const DEMO_LEVEL_NAME: &str = "Demo World";
const DEMO_PACK: &str = "vanilla";
const PACK_SEPARATOR: char = ',';
const DATA_FOLDER: &str = "data";
const SETTINGS_FILE: &str = "data/minecraft/world_gen_settings.dat";
const DEMO_PLAY: (u8, u8) = (0, 2);
const GAME_TEST_PRESET: &str = "minecraft:flat_all_dimensions";
const GAME_TEST_LEVEL_NAME: &str = "Test Level";
const GAME_TEST_SEED: i64 = 0;
pub const GAME_TEST_PLAY: (u8, u8) = (1, 2);
const NO_OVERWORLD: &str = "java.lang.IllegalStateException: Overworld settings missing";

pub struct Created {
    pub data: LevelData,
    pub settings: WorldGenSettings,
}

pub enum Start {
    Created(Created),
    Saved,
    Recovered(WorldGenSettings),
}

impl Start {
    pub fn settings(&self) -> Option<&WorldGenSettings> {
        match self {
            Start::Created(created) => Some(&created.settings),
            Start::Saved => None,
            Start::Recovered(settings) => Some(settings),
        }
    }
}

pub fn has_world_data(dir: &Path) -> bool {
    dir.join("level.dat").exists() || dir.join("level.dat_old").exists()
}

pub fn create(properties: &ServerProperties, (bonus_chest, demo): (bool, bool)) -> Result<Created, String> {
    log::info_from(WORKER_THREAD, "No existing world data, creating new world");
    if demo {
        return create_demo();
    }
    let dimensions = presets::dimensions(&properties.level_type, &properties.generator_settings, WORKER_THREAD)?;
    let settings = WorldGenSettings {
        seed: seed::world_seed(&properties.level_seed),
        generate_structures: properties.generate_structures,
        bonus_chest,
        legacy_custom_options: None,
        dimensions,
    };
    let played = (properties.game_mode, properties.difficulty);
    Ok(Created { data: LevelData::created(&properties.level_name, properties.hardcore, initial_packs(properties, false), played), settings })
}

pub fn create_game_test(data_packs: DataPackLists) -> Result<Created, String> {
    let dimensions = presets::dimensions(GAME_TEST_PRESET, "", WORKER_THREAD)?;
    let settings = WorldGenSettings { seed: GAME_TEST_SEED, generate_structures: false, bonus_chest: false, legacy_custom_options: None, dimensions };
    let mut data = LevelData::created(GAME_TEST_LEVEL_NAME, false, data_packs, GAME_TEST_PLAY);
    data.allow_commands = true;
    Ok(Created { data, settings })
}

fn initial_packs_demo() -> DataPackLists {
    DataPackLists { enabled: vec![DEMO_PACK.to_owned()], disabled: Vec::new() }
}

pub fn initial_packs(properties: &ServerProperties, demo: bool) -> DataPackLists {
    if demo {
        return initial_packs_demo();
    }
    DataPackLists {
        enabled: pack_list(&properties.initial_enabled_packs),
        disabled: pack_list(&properties.initial_disabled_packs),
    }
}

fn create_demo() -> Result<Created, String> {
    let dimensions = presets::dimensions(DEMO_PRESET, DEMO_GENERATOR_SETTINGS, WORKER_THREAD)?;
    let settings = WorldGenSettings {
        seed: i64::from(calcite_java::string_hash(DEMO_SEED)),
        generate_structures: true,
        bonus_chest: true,
        legacy_custom_options: None,
        dimensions,
    };
    Ok(Created { data: LevelData::created(DEMO_LEVEL_NAME, false, initial_packs_demo(), DEMO_PLAY), settings })
}

pub fn saved_start(dir: &Path) -> Result<Start, String> {
    let reason = match WorldGenSettings::load(&dir.join(DATA_FOLDER)) {
        Ok(settings) => {
            for _ in settings.dimensions.iter().filter(|dimension| lacks_flat_biome(dimension)) {
                log::error_from(WORKER_THREAD, "Unknown biome, defaulting to plains");
            }
            return Ok(Start::Saved);
        }
        Err(SavedDataError::Missing(_)) => dir.join(SETTINGS_FILE).display().to_string(),
        Err(SavedDataError::Unreadable(_, error)) => error.to_string(),
    };
    log::error_from(
        WORKER_THREAD,
        &format!("Unable to read or access the world gen settings file! Falling back to the default settings with a random world seed. {reason}"),
    );
    let dimensions = presets::pack_dimensions()?;
    if dimensions.iter().any(|dimension| dimension.name == super::OVERWORLD) {
        return Ok(Start::Recovered(WorldGenSettings { seed: seed::random_seed(), generate_structures: true, bonus_chest: false, legacy_custom_options: None, dimensions }));
    }
    Err(format!("java.util.concurrent.ExecutionException: {NO_OVERWORLD}\nCaused by: {NO_OVERWORLD}"))
}

fn pack_list(text: &str) -> Vec<String> {
    text.split(PACK_SEPARATOR).map(|id| id.trim().to_owned()).collect()
}
