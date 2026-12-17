use std::fs;
use std::path::Path;

use jiff::fmt::strtime;
use calcite_java::uuid::{uuid_from_string, uuid_to_string};
use calcite_world::SavedPlayer;

use crate::log;
use crate::messages::Profile;

const PLAYER_FOLDER: &str = "players/data";
const BACKUP_DATE: &str = "%Y-%m-%d_%H-%M-%S";

pub(super) fn player_directory(world:&Path)->std::path::PathBuf{
    world.join(PLAYER_FOLDER)
}

pub fn create_player_folder(world: &Path) {
    let _ = fs::create_dir_all(player_directory(world));
}

pub(super) fn player_path(world: &Path, id: u128) -> std::path::PathBuf {
    player_directory(world).join(format!("{}.dat", uuid_to_string(id)))
}

pub(super) fn saved_players(world: &Path) -> Vec<u128> {
    let Ok(dir) = fs::read_dir(player_directory(world)) else { return Vec::new() };
    dir.filter_map(|entry| {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let id = uuid_from_string(name.to_str()?.strip_suffix(".dat")?)?;
        entry.file_type().ok()?.is_file().then_some(id)
    }).collect()
}

pub fn load_player(world: &Path, profile: &Profile) -> Option<SavedPlayer> {
    let folder = player_directory(world);
    let current = read(&player_path(world, profile.id), &profile.name);
    if current.is_some() { return current; }
    let uuid = uuid_to_string(profile.id);
    back_up(&folder, &uuid, &profile.name);
    read(&folder.join(format!("{uuid}.dat_old")), &profile.name)
}

fn read(path: &Path, name: &str) -> Option<SavedPlayer> {
    match SavedPlayer::load(path) {
        Ok(saved) => saved,
        Err(_) => {
            log::warn(&format!("Failed to load player data for {name}"));
            None
        }
    }
}

fn back_up(folder: &Path, uuid: &str, name: &str) {
    let real = folder.join(format!("{uuid}.dat"));
    if !real.is_file() {
        return;
    }
    let stamp = strtime::format(BACKUP_DATE, &calcite_java::time_zone::now()).expect("the backup date pattern is valid");
    if let Err(error) = fs::copy(&real, folder.join(format!("{uuid}_corrupted_{stamp}.dat"))) {
        log::warn(&format!("Failed to copy the player.dat file for {name}\n{error}"));
    }
}
