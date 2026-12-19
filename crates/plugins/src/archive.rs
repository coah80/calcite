use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use calcite_archive::{Jar, Stored, zip::ZipArchive};

const MAX_ARCHIVE: usize = 256 << 20;
pub(crate) const MAX_ENTRY: usize = 32 << 20;

const MAX_DIRECTORY_ENTRIES: usize = 65_536;

enum Source {
    Jar(Jar),
    Directory,
}

pub(crate) struct Archive {
    pub path: PathBuf,
    source: Source,
    pub attributes: HashMap<String,String>,
    entries: HashMap<Box<str>, Stored>,
}

pub(crate) fn attributes(bytes:&[u8])->HashMap<String,String>{
    let text=String::from_utf8_lossy(bytes).replace("\r\n","\n").replace("\n ","");
    text.lines().take_while(|s|!s.is_empty()).filter_map(|line|line.split_once(": "))
        .map(|(key,value)|(key.to_ascii_lowercase(),value.to_owned())).collect()
}

fn walk(root: &Path, relative: &str, depth: usize, entries: &mut HashMap<Box<str>, Stored>) -> Result<(), String> {
    if depth > 32 {
        return Err("plugin class path directory is too deep".into());
    }
    let mut children = std::fs::read_dir(root.join(relative)).map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    children.sort_by_key(std::fs::DirEntry::file_name);
    for child in children {
        let Some(name) = child.file_name().to_str().map(str::to_owned) else { continue };
        let kind = child.file_type().map_err(|e| e.to_string())?;
        let name = if relative.is_empty() { name } else { format!("{relative}/{name}") };
        if kind.is_dir() {
            walk(root, &name, depth + 1, entries)?;
        } else if kind.is_file() {
            if entries.len() >= MAX_DIRECTORY_ENTRIES {
                return Err("plugin class path directory has too many files".into());
            }
            let length = child.metadata().map_err(|e| e.to_string())?.len().min(u64::from(u32::MAX)) as u32;
            entries.insert(name.into(), Stored { offset: entries.len() as u64, length, deflated: false });
        }
    }
    Ok(())
}

impl Archive {
    fn directory(path: &Path) -> Result<Self, String> {
        let mut entries = HashMap::new();
        walk(path, "", 0, &mut entries)?;
        let mut archive = Self { path: path.to_owned(), source: Source::Directory, attributes: HashMap::new(), entries };
        if let Some(bytes) = archive.read("META-INF/MANIFEST.MF")? {
            archive.attributes = attributes(&bytes);
        }
        Ok(archive)
    }

    pub fn is_directory(&self) -> bool {
        matches!(self.source, Source::Directory)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        if std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
            return Self::directory(path);
        }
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
            source: Source::Jar(Jar::new(file)),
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
        let Some(&stored) = self.entries.get(name) else { return Ok(None) };
        let bytes = match &self.source {
            Source::Jar(file) => file.read_limited(stored, MAX_ENTRY),
            Source::Directory => {
                let path = self.path.join(name);
                let mut file = File::open(&path).map_err(|e| format!("{name}: {e}"))?;
                let mut bytes = Vec::new();
                (&mut file).take(MAX_ENTRY as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
                if bytes.len() > MAX_ENTRY { return Err(format!("{name}: entry exceeds size limit")); }
                Ok(bytes)
            }
        };
        bytes.map(Some).map_err(|e| format!("{name}: {e}"))
    }
}
