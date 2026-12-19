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
        if let Some(index) = self.levels.iter().position(|level| level.runtime.as_ref().is_some_and(|runtime| runtime.name == name)) {
            return Ok(index);
        }
        let mut dimension = creation::preset_dimension(request.preset, request.dimension)?;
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
