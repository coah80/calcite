use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use calcite_codec::DataResult;
use calcite_nbt::{Compound, Tag};
use calcite_world::write_named_saved_data;

use super::data::MapData;
use crate::crafting::MapScales;
use super::save::{load_map, save_map};
use super::super::saved_reads::{MINECRAFT, read_saved, report_invalid};
use crate::log::{self, SERVER_THREAD};

const LAST_ID: &str = "maps/last_id";
const LAST_ID_KEY: &str = "map";
const NO_MAP_ID: i32 = -1;

struct Stored {
    map: Option<MapData>,
}

pub struct MapStore {
    folder: PathBuf,
    last_id: Option<i32>,
    last_id_dirty: bool,
    maps: HashMap<i32, Stored>,
}

#[derive(Clone)]
pub struct SharedMaps(Arc<Mutex<MapStore>>);

impl SharedMaps {
    pub fn new(store: MapStore) -> SharedMaps {
        SharedMaps(Arc::new(Mutex::new(store)))
    }

    pub fn lock(&self) -> MutexGuard<'_, MapStore> {
        self.0.lock().expect("no thread panics while it reads a map")
    }
}

impl MapScales for MapStore {
    fn map_scale(&mut self, id: i32) -> Option<i8> {
        self.get(id).map(|map| map.scale)
    }
}

fn map_name(id: i32) -> String {
    format!("maps/{id}")
}

fn read(folder: &Path, name: &str) -> Option<Compound> {
    read_saved(SERVER_THREAD, folder, MINECRAFT, name)
}

fn load(folder: &Path, name: &str) -> Option<MapData> {
    match load_map(&read(folder, name)?) {
        DataResult::Success(map) => Some(map),
        DataResult::Error(message, partial) => {
            report_invalid(SERVER_THREAD, MINECRAFT, name, &message.render());
            partial
        }
    }
}

fn write(folder: &Path, name: &str, data: Compound) {
    if let Err(error) = write_named_saved_data(folder, MINECRAFT, name, data) {
        log::error(&format!("Could not save data to {}.dat
{error}", name.rsplit('/').next().unwrap_or(name)));
    }
}

impl MapStore {
    pub fn new(folder: &Path) -> MapStore {
        MapStore { folder: folder.to_path_buf(), last_id: None, last_id_dirty: false, maps: HashMap::new() }
    }

    pub fn last_id(&mut self) -> i32 {
        match self.last_id {
            Some(last) => last,
            None => {
                let last = read(&self.folder, LAST_ID).and_then(|data| data.int(LAST_ID_KEY)).unwrap_or(NO_MAP_ID);
                self.last_id = Some(last);
                last
            }
        }
    }

    pub fn set_last_id(&mut self, id: i32) {
        if self.last_id() != id {
            self.last_id = Some(id);
            self.last_id_dirty = true;
        }
    }

    pub fn next_id(&mut self) -> i32 {
        let next = self.last_id().wrapping_add(1);
        self.set_last_id(next);
        next
    }

    pub fn get(&mut self, id: i32) -> Option<&mut MapData> {
        let folder = &self.folder;
        let stored = self.maps.entry(id).or_insert_with(|| Stored { map: load(folder, &map_name(id)) });
        stored.map.as_mut()
    }

    pub fn insert(&mut self, id: i32, mut map: MapData) {
        map.set_dirty();
        self.maps.insert(id, Stored { map: Some(map) });
    }

    pub fn create(&mut self, map: MapData) -> i32 {
        let id = self.next_id();
        self.insert(id, map);
        id
    }

    pub fn save_if_dirty(&mut self) {
        if std::mem::take(&mut self.last_id_dirty) {
            let mut data = Compound::new();
            let last = self.last_id.unwrap_or(NO_MAP_ID);
            if last != NO_MAP_ID {
                data.insert(LAST_ID_KEY.to_owned(), Tag::Int(last));
            }
            write(&self.folder, LAST_ID, data);
        }
        for (id, stored) in &mut self.maps {
            if let Some(map) = stored.map.as_mut().filter(|map| map.dirty) {
                map.dirty = false;
                write(&self.folder, &map_name(*id), save_map(map));
            }
        }
    }
}
