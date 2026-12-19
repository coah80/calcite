use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::Value as Json;

use crate::archive::Archive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Bukkit,
    Paper,
    Waterfall,
    Velocity,
    Sponge,
}

impl Platform {
    pub(crate) fn proxy(self)->bool{matches!(self,Self::Velocity|Self::Waterfall)}

    pub(crate) fn key(self,name:&str)->String{
        let name=name.to_ascii_lowercase();
        match self{
            Self::Bukkit|Self::Paper=>name,
            Self::Waterfall=>format!("waterfall:{name}"),
            Self::Velocity=>format!("velocity:{name}"),
            Self::Sponge=>format!("sponge:{name}"),
        }
    }

    pub(crate) fn base(self) -> Option<&'static str> {
        match self {
            Self::Bukkit | Self::Paper => Some("org/bukkit/plugin/java/JavaPlugin"),
            Self::Waterfall => Some("net/md_5/bungee/api/plugin/Plugin"),
            Self::Velocity | Self::Sponge => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Dependency {
    pub name: String,
    pub required: bool,
    pub classpath: bool,
    pub order: Order,
}

#[derive(PartialEq, Debug)]
pub(crate) enum Order {
    Before,
    After,
    Omit,
}

#[derive(Debug)]
pub(crate) struct Manifest {
    pub name: String,
    pub version: String,
    pub main: String,
    pub platform: Platform,
    pub metadata: Json,
    pub dependencies: Vec<Dependency>,
    pub provides: Vec<String>,
}

pub(crate) fn text(value: &Json) -> Option<String> {
    match value {
        Json::String(s) => Some(s.clone()),
        Json::Number(_) | Json::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

pub(crate) fn strings(value: &Json) -> Vec<String> {
    match value {
        Json::Array(values) => values.iter().filter_map(text).collect(),
        _ => text(value).into_iter().collect(),
    }
}

impl Manifest {
    fn entry_platform(archive:&Archive,main:&str)->Result<Platform,String>{
        let mut name=main.to_owned();
        for _ in 0..32{
            if name==crate::api::PROXY_PLUGIN{return Ok(Platform::Waterfall);}
            if Platform::Bukkit.base()==Some(name.as_str()){break;}
            let Some(bytes)=archive.read(&format!("{name}.class"))?else{break;};
            if bytes.len()>8<<20{return Err("entry point exceeds class limit".into());}
            let class=crate::vm::Class::parse(0,0,&name,&bytes).map_err(|e|e.to_string())?;
            let Some(parent)=class.parent else{break;};
            name=parent;
        }
        Ok(Platform::Bukkit)
    }

    pub(crate) fn parse(archive: &Archive) -> Result<Self, String> {
        for (file, platform) in [
            ("paper-plugin.yml", Platform::Paper),
            ("plugin.yml", Platform::Bukkit),
            ("bungee.yml", Platform::Waterfall),
            ("velocity-plugin.json", Platform::Velocity),
        ] {
            let Some(bytes) = archive.read(file)? else { continue };
            if bytes.len() > 1 << 20 {
                return Err(format!("{file} exceeds 1 MiB"));
            }
            let metadata: Json = if platform == Platform::Velocity {
                serde_json::from_slice(&bytes).map_err(|e| format!("{file}: {e}"))?
            } else {
                let yaml = std::str::from_utf8(&bytes).map_err(|e| format!("{file}: {e}"))?;
                serde_saphyr::from_str_with_options(yaml, serde_saphyr::options! { duplicate_keys: serde_saphyr::DuplicateKeyPolicy::LastWins })
                    .map_err(|e| format!("{file}: {e}"))?
            };
            let mut manifest = Self::new(platform, metadata).map_err(|e| format!("{file}: {e}"))?;
            if !archive.has(&format!("{}.class", manifest.main)) {
                return Err(format!("missing entry point {}", manifest.main));
            }
            if platform==Platform::Bukkit{manifest.platform=Self::entry_platform(archive,&manifest.main)?;}
            return Ok(manifest);
        }
        crate::sponge::discover(archive, Platform::Sponge)?.into_iter().next().ok_or_else(|| "no plugin descriptor found".into())
    }

    fn new(platform: Platform, metadata: Json) -> Result<Self, String> {
        let required = |key: &str| text(&metadata[key])
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("missing {key}"));
        let name = required(if platform == Platform::Velocity { "id" } else { "name" })?;
        if name.len() > 128 || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_- .+".contains(c))
            || name.starts_with('.') || name.ends_with([' ', '.']) || name.trim() != name
        {
            return Err(format!("unsafe plugin name {name:?}"));
        }
        let main = required("main")?.replace('.', "/");
        let version = text(&metadata["version"]).unwrap_or_else(|| "unknown".to_owned());
        let provides = strings(&metadata["provides"]);
        let mut dependencies = Vec::new();
        for field in ["depend", "depends", "softdepend", "softDepends", "loadbefore"] {
            for name in strings(&metadata[field]) {
                dependencies.push(Dependency {
                    name,
                    required: matches!(field, "depend" | "depends"),
                    classpath: true,
                    order: if field == "loadbefore" { Order::After } else { Order::Before },
                });
            }
        }
        for stage in ["bootstrap", "server"] {
            if let Some(deps) = metadata["dependencies"][stage].as_object() {
                for (name, options) in deps {
                    dependencies.push(Dependency {
                        name: name.clone(),
                        required: options["required"].as_bool().unwrap_or(true),
                        classpath: options["join-classpath"].as_bool().unwrap_or(true),
                        order: match options["load"].as_str() {
                            Some("BEFORE") => Order::Before,
                            Some("AFTER") => Order::After,
                            _ => Order::Omit,
                        },
                    });
                }
            }
        }
        if let Some(deps) = metadata["dependencies"].as_array() {
            for dep in deps {
                if let Some(name) = text(&dep["id"]) {
                    dependencies.push(Dependency {
                        name,
                        required: !dep["optional"].as_bool().unwrap_or(false),
                        classpath: true,
                        order: Order::Before,
                    });
                }
            }
        }
        Ok(Self { name, version, main, platform, metadata, dependencies, provides })
    }
}

pub(crate) struct Candidate {
    pub jar: Archive,
    pub info: Manifest,
}

fn plugin_jar(path:&Path)->bool{
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar"))&&path.is_file()
}

pub fn has_plugins(dir:&Path)->bool{
    fs::read_dir(dir).is_ok_and(|mut entries|entries.any(|entry|entry.is_ok_and(|e|plugin_jar(&e.path()))))
}

pub(crate) fn discover(dir: &Path, errors: &mut Vec<String>) -> std::io::Result<Vec<Candidate>> {
    fs::create_dir_all(dir)?;
    let mut paths = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    let mut found = Vec::new();
    let mut names = HashSet::new();
    for path in paths {
        if !plugin_jar(&path) {
            continue;
        }
        let result = Archive::open(&path).and_then(|jar| {
            let info = Manifest::parse(&jar)?;
            if !names.insert(info.platform.key(&info.name)) {
                return Err(format!("duplicate plugin {}", info.name));
            }
            Ok(Candidate { jar, info })
        });
        match result {
            Ok(candidate) => found.push(candidate),
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }
    let order = resolve(&found.iter().map(|c| &c.info).collect::<Vec<_>>(), errors);
    let mut slots: Vec<_> = found.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|id| slots[id].take()).collect())
}

pub(crate) fn providers(plugins: &[&Manifest]) -> HashMap<String, usize> {
    let mut names: HashMap<_, _> = plugins.iter().enumerate()
        .map(|(id, plugin)| (plugin.platform.key(&plugin.name), id))
        .collect();
    for (id, plugin) in plugins.iter().enumerate() {
        for alias in &plugin.provides {
            names.entry(plugin.platform.key(alias)).or_insert(id);
        }
    }
    names
}

fn resolve(plugins: &[&Manifest], errors: &mut Vec<String>) -> Vec<usize> {
    let names = providers(plugins);
    let mut pending: Vec<_> = (0..plugins.len()).collect();
    let mut hard = vec![Vec::new(); plugins.len()];
    let mut soft = hard.clone();
    let mut failed = HashSet::new();
    for (id, plugin) in plugins.iter().enumerate() {
        for dep in &plugin.dependencies {
            let Some(&other) = names.get(&plugin.platform.key(&dep.name)) else {
                if dep.required {
                    errors.push(format!("{} requires missing plugin {}", plugin.name, dep.name));
                    failed.insert(id);
                }
                continue;
            };
            if other == id {
                continue;
            }
            match dep.order {
                Order::Before if dep.required => hard[id].push(other),
                Order::Before => soft[id].push(other),
                Order::After => soft[other].push(id),
                Order::Omit => {}
            }
        }
    }
    let mut placed = HashSet::new();
    let mut sorted = Vec::new();
    while !pending.is_empty() {
        let previous = pending.len();
        pending.retain(|&id| {
            if failed.contains(&id) {
                return false;
            }
            for dep in &plugins[id].dependencies {
                if dep.required && names.get(&plugins[id].platform.key(&dep.name)).is_some_and(|p| failed.contains(p)) {
                    errors.push(format!("{} requires unavailable plugin {}", plugins[id].name, dep.name));
                    failed.insert(id);
                    return false;
                }
            }
            true
        });
        if previous != pending.len() {
            continue;
        }
        let first = pending.iter().enumerate()
            .filter(|(_, id)| hard[**id].iter().all(|n| placed.contains(n)))
            .min_by_key(|(_, id)| (
                soft[**id].iter().any(|n| !placed.contains(n) && !failed.contains(n)),
                plugins[**id].metadata["load"] != "STARTUP",
            ));
        let Some((index, _)) = first else {
            let cycle = pending.iter().map(|&id| plugins[id].name.as_str()).collect::<Vec<_>>().join(", ");
            errors.push(format!("unresolved plugin dependency cycle: {cycle}"));
            break;
        };
        let id = pending.remove(index);
        placed.insert(id);
        sorted.push(id);
    }
    sorted
}
