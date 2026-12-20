use super::{LevelParts, World, creation, open_level};

pub struct RuntimeLevel {
    pub name: String,
    pub hardcore: bool,
}

pub struct LevelRequest<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub dimension: &'a str,
    pub preset: &'a str,
    pub generator_settings:&'a str,
    pub seed: i64,
    pub generate_structures: bool,
    pub hardcore: bool,
}

fn folder_safe(key: &str) -> bool {
    let Some((namespace, path)) = key.split_once(':') else {
        return false;
    };
    [namespace].into_iter().chain(path.split('/')).all(|part| !part.is_empty() && part.bytes().any(|byte| byte != b'.'))
}

impl World {
    pub fn skip_chunk_saves(&mut self, index: usize, skip: &[(i32, i32)]) {
        for pos in skip {
            if let Some(super::Slot::Loaded { unsaved, .. }) = self.levels[index].chunks.get_mut(pos) { *unsaved = false; }
        }
    }

    pub fn detach_level(&mut self, index: usize) {
        let positions = self.levels[index].chunks.keys().copied().collect::<Vec<_>>();
        for pos in positions { self.process_unload(index, pos, false); }
        self.io.close_level(index);
        self.loaded_entities.retain(|entry| entry.level != index);
        let level = &mut self.levels[index];
        let distances = level.chunk_map.distances();
        level.link = None;
        level.chunk_map = super::ChunkMap::new(distances.view, distances.simulation, false);
        level.protos.clear();
        level.drafts.clear();
        level.plugin_events = Default::default();
        level.plugin_events.unloaded = true;
    }

    pub fn create_level(&mut self, request: &LevelRequest<'_>) -> Result<usize, String> {
        let name = request.name.trim();
        if name.is_empty() {
            return Err("a world needs a name".to_owned());
        }
        let key = calcite_data::identifier::read(request.key)?;
        if !folder_safe(&key) {
            return Err(format!("{key} is not a usable world folder"));
        }
        if let Some(index) = self.level_index(&key) {
            return Ok(index);
        }
        if let Some(index) = self.levels.iter().position(|level| !level.plugin_events.unloaded && level.runtime.as_ref().is_some_and(|runtime| runtime.name == name)) {
            return Ok(index);
        }
        let mut dimension = creation::preset_dimension(request.preset, request.dimension, request.generator_settings)?;
        dimension.name.clone_from(&key);
        let distances = self.levels.first().map(|level| level.chunk_map.distances()).ok_or("the world has no levels")?;
        let parts = LevelParts {
            dir: &self.dir,
            weather: &self.weather,
            sequences: &self.random_sequences,
            loot: &self.loot,
            follow_ups: &self.follow_ups,
            maps: &self.maps,
            templates: &self.templates,
            reporter: &self.reporter,
            hooks: &self.hooks,
            distances,
        };
        let opened = open_level(&parts, &dimension, request.seed, request.generate_structures)?;
        let index = self.levels.len();
        self.workers.add_dimension(opened.source);
        self.io.add_level(opened.files);
        let mut level = opened.level;
        level.chunk_map.restore_tickets(opened.tickets);
        level.runtime = Some(RuntimeLevel { name: name.to_owned(), hardcore: request.hardcore });
        level.invalidate_attributes(&self.clocks);
        level.note_hazard(self.difficulty, &self.clocks);
        level.update_sky_brightness();
        self.levels.push(level);
        self.sync_game_time();
        self.attach_link(index);
        Ok(index)
    }
}
