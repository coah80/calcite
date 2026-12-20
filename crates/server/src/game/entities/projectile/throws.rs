use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;
use calcite_data::{entity_type_id, registry};

use super::Throwable;
use crate::game::sounds::SOUND_EVENTS;

const BUILT_IN: &str = include_str!("../../../../data/projectiles.toml");
const ITEMS: &str = "minecraft:item";
const SOUND_SOURCES: [&str; 11] = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct File {
    bursts: BTreeMap<String, BurstEntry>,
    rocket: Rocket,
    throws: BTreeMap<String, Entry>,
    dispensed: BTreeMap<String, DispensedEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct DispensedEntry {
    entity: String,
    dispense_spread: f64,
}

pub struct Dispensed {
    pub item: u32,
    pub entity: usize,
    pub spread: f64,
}

struct Tables {
    bursts: Vec<Burst>,
    rocket: Rocket,
    throws: Vec<Throw>,
    dispensed: Vec<Dispensed>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Rocket {
    pub flight_ticks: i32,
    pub lifetime_rolls: [i32; 2],
    pub launch_volume: f32,
    pub blast_radius: f64,
    pub base_damage: f32,
    pub damage_per_star: f32,
    pub placement_offset: f64,
    pub boost_speed: f64,
    pub boost_push: f64,
    pub boost_blend: f64,
    pub hand_reach: f64,
    pub hand_yaw: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct BurstEntry {
    radius: f32,
    knockback: f32,
    sound: String,
}

pub struct Burst {
    pub entity: usize,
    pub radius: f32,
    pub knockback: f32,
    pub sound: &'static str,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Entry {
    entity: String,
    sound: String,
    source: String,
    volume: f32,
    pitch_offset: f32,
    power: f32,
    uncertainty: f32,
    #[serde(default)]
    dispense_spread: Option<f64>,
}

pub struct Throw {
    pub item: u32,
    pub entity: usize,
    pub sound: &'static str,
    pub source: i32,
    pub volume: f32,
    pub pitch_offset: f32,
    pub power: f32,
    pub uncertainty: f32,
    pub dispense_spread: Option<f64>,
}

fn item_id(name: &str) -> Result<u32, String> {
    registry(ITEMS).and_then(|items| items.id_of(name)).map(|id| id as u32).ok_or(format!("{name} is not an item"))
}

fn projectile_id(name: &str) -> Result<usize, String> {
    let entity = entity_type_id(name).ok_or(format!("{name} is not an entity type"))?;
    if Throwable::of(name).is_none() {
        return Err(format!("{name} is not a ported projectile"));
    }
    Ok(entity)
}

fn parse(text: &'static str) -> Result<Tables, String> {
    let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut throws = Vec::new();
    for (item_name, entry) in file.throws {
        let item = item_id(&item_name)?;
        let entity = projectile_id(&entry.entity)?;
        if registry(SOUND_EVENTS).and_then(|sounds| sounds.id_of(&entry.sound)).is_none() {
            return Err(format!("{} is not a sound event", entry.sound));
        }
        let source = SOUND_SOURCES.iter().position(|name| *name == entry.source).ok_or(format!("{} is not a sound source", entry.source))? as i32;
        throws.push(Throw {
            item,
            entity,
            sound: Box::leak(entry.sound.into_boxed_str()),
            source,
            volume: entry.volume,
            pitch_offset: entry.pitch_offset,
            power: entry.power,
            uncertainty: entry.uncertainty,
            dispense_spread: entry.dispense_spread,
        });
    }
    let mut dispensed = Vec::new();
    for (item_name, entry) in file.dispensed {
        dispensed.push(Dispensed {
            item: item_id(&item_name)?,
            entity: projectile_id(&entry.entity)?,
            spread: entry.dispense_spread,
        });
    }
    let bursts = parse_bursts(file.bursts)?;
    Ok(Tables { bursts, rocket: file.rocket, throws, dispensed })
}

fn parse_bursts(entries: BTreeMap<String, BurstEntry>) -> Result<Vec<Burst>, String> {
    let mut bursts = Vec::new();
    for (name, entry) in entries {
        let entity = projectile_id(&name)?;
        if !Throwable::of(&name).is_some_and(Throwable::wind_charge) {
            return Err(format!("{name} does not burst"));
        }
        if registry(SOUND_EVENTS).and_then(|sounds| sounds.id_of(&entry.sound)).is_none() {
            return Err(format!("{} is not a sound event", entry.sound));
        }
        bursts.push(Burst { entity, radius: entry.radius, knockback: entry.knockback, sound: Box::leak(entry.sound.into_boxed_str()) });
    }
    let missing = super::THROWABLES.iter().filter(|(throwable, _)| throwable.wind_charge()).find(|(_, name)| bursts.iter().all(|burst| entity_type_id(name) != Some(burst.entity)));
    match missing {
        Some((_, name)) => Err(format!("{name} has no burst")),
        None => Ok(bursts),
    }
}

static THROWS: LazyLock<Tables> = LazyLock::new(|| parse(BUILT_IN).expect("the built-in throws are checked at startup"));

pub fn check() -> Result<(), String> {
    parse(BUILT_IN).map(|_| ()).map_err(|error| format!("data/projectiles.toml: {error}"))
}

pub fn throw_for_entity(entity: usize) -> Option<&'static Throw> {
    THROWS.throws.iter().find(|throw| throw.entity == entity)
}

pub fn throw_of(item: u32) -> Option<&'static Throw> {
    THROWS.throws.iter().find(|throw| throw.item == item)
}

pub fn dispensed_of(item: u32) -> Option<&'static Dispensed> {
    THROWS.dispensed.iter().find(|dispensed| dispensed.item == item)
}

pub fn burst(entity: usize) -> &'static Burst {
    THROWS.bursts.iter().find(|burst| burst.entity == entity).expect("every wind charge has a burst, checked at startup")
}

pub fn rocket() -> &'static Rocket {
    &THROWS.rocket
}
