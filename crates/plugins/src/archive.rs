use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use calcite_archive::{Jar, Stored, zip::ZipArchive};

const MAX_ARCHIVE: usize = 256 << 20;
pub(crate) const MAX_ENTRY: usize = 16 << 20;

pub(crate) struct Archive {
    pub path: PathBuf,
    file: Jar,
    pub attributes: HashMap<String,String>,
    entries: HashMap<Box<str>, Stored>,
}

pub(crate) fn attributes(bytes:&[u8])->HashMap<String,String>{
    let text=String::from_utf8_lossy(bytes).replace("\r\n","\n").replace("\n ","");
    text.lines().take_while(|s|!s.is_empty()).filter_map(|line|line.split_once(": "))
        .map(|(key,value)|(key.to_ascii_lowercase(),value.to_owned())).collect()
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_ARCHIVE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > MAX_ARCHIVE {
            return Err("plugin archive exceeds 256 MiB".into());
        }
        let jar = ZipArchive::from_bytes(bytes)?;
        let mut entries = HashMap::new();
        for entry in jar.entries() {
            let stored = jar.stored(entry)?;
            if entries.insert(entry.name.as_str().into(), stored).is_some()
                && matches!(entry.name.as_str(), "plugin.yml" | "paper-plugin.yml" | "bungee.yml" | "velocity-plugin.json")
            {
                return Err(format!("duplicate descriptor {}", entry.name));
            }
        }
        let mut archive = Self {
            path: path.to_owned(),
            file: Jar::new(file),
            attributes: HashMap::new(),
            entries,
        };
        if let Some(bytes) = archive.read("META-INF/MANIFEST.MF")? {
            archive.attributes=attributes(&bytes);
            if archive.attributes.get("multi-release").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
                archive.select_versions();
            }
        }
        Ok(archive)
    }

    fn select_versions(&mut self) {
        let mut versions = Vec::new();
        for (entry, stored) in &self.entries {
            if let Some((version, name)) = entry.strip_prefix("META-INF/versions/").and_then(|s| s.split_once('/'))
                && let Ok(number @ 9..=25) = version.parse::<u8>()
                && !name.starts_with("META-INF/")
            {
                versions.push((number, Box::<str>::from(name), *stored));
            }
        }
        versions.sort_unstable_by_key(|v| v.0);
        for (_, name, stored) in versions {
            self.entries.insert(name, stored);
        }
    }

    pub fn contains_resource(&self, path: &str) -> bool {
        self.has(path) || {
            let prefix = format!("{}/", path.trim_end_matches('/'));
            self.entries.keys().any(|entry| entry.starts_with(&prefix))
        }
    }

    pub fn paths(&self)->impl Iterator<Item=&str>{
        self.entries.keys().map(AsRef::as_ref)
    }

    pub fn names(&self) -> Vec<&str> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_unstable_by_key(|(_, entry)| entry.offset);
        entries.into_iter().map(|(name,_)| name.as_ref()).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.entries.get(name)
            .map(|stored| self.file.read_limited(*stored, MAX_ENTRY).map_err(|e| format!("{name}: {e}")))
            .transpose()
    }
}
