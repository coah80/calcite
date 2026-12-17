use std::collections::BTreeMap;
use std::env;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use serde_json::{Map, Value};
use calcite_vanilla::Vanilla;

use cache::Cache;
use extractor::Extraction;

mod attributes;
mod cache;
mod block_placing;
mod block_rules;
mod block_sounds;
mod commands;
mod damage_types;
mod crafting_data;
mod dimensions;
mod effects;
mod entity_data;
mod entity_types;
mod environment_attributes;
mod extractor;
mod fluids;
mod game_rules;
mod inputs;
mod insides;
mod interactions;
mod item_components;
mod light;
mod map_rules;
mod network;
mod physics;
mod random_ticks;
mod debug_names;
mod game_events;
mod predicates;
mod redstone;
mod slot_ranges;
mod spawns;
mod unmapped;
mod villagers;
mod wire;

type Step<'a> = Box<dyn FnOnce(&mut String) + Send + 'a>;

const EXTRACTIONS: [&Extraction; 24] = [
    &physics::EXTRACTION,
    &block_rules::EXTRACTION,
    &interactions::EXTRACTION,
    &redstone::EXTRACTION,
    &random_ticks::EXTRACTION,
    &game_events::EXTRACTION,
    &debug_names::EXTRACTION,
    &environment_attributes::EXTRACTION,
    &insides::EXTRACTION,
    &light::EXTRACTION,
    &map_rules::EXTRACTION,
    &block_placing::EXTRACTION,
    &block_sounds::EXTRACTION,
    &fluids::EXTRACTION,
    &commands::EXTRACTION,
    &attributes::EXTRACTION,
    &effects::EXTRACTION,
    &entity_types::EXTRACTION,
    &entity_data::EXTRACTION,
    &game_rules::EXTRACTION,
    &villagers::EXTRACTION,
    &slot_ranges::EXTRACTION,
    &spawns::EXTRACTION,
    &crafting_data::EXTRACTION,
];

fn main() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let root = manifest_dir.ancestors().nth(2).expect("the crate sits two folders below the workspace");
    let vanilla = Vanilla::for_build_script(&manifest_dir);
    let cache = Cache::open(root, &vanilla);
    if let Some(cache) = &cache {
        match cache.restore(&out_dir) {
            Ok(true) => return,
            Ok(false) => {}
            Err(error) => println!("cargo::warning=the generated data cache could not be read: {error}"),
        }
    }
    cache::clear(&out_dir).expect("OUT_DIR is writable");
    generate(&manifest_dir, root, &vanilla, &out_dir);
    if let Some(cache) = &cache
        && let Err(error) = cache.store(&out_dir, &inputs::watched())
    {
        println!("cargo::warning=the generated data cache could not be written: {error}");
    }
}

fn generate(manifest_dir: &Path, root: &Path, vanilla: &Vanilla, out_dir: &Path) {
    let reports = vanilla.reports();
    let resources = vanilla.resources();
    let registries = read_json(&reports.join("registries.json"));
    let blocks = read_json(&reports.join("blocks.json"));
    let packets = read_json(&reports.join("packets.json"));
    let version_path = resources.join("version.json");
    let version = read_json(&version_path);
    let mut out = String::new();
    generate_version(&version, &mut out);
    generate_registries(&registries, &mut out);
    let state_count = generate_blocks(&blocks, &registries["minecraft:block"], &mut out);
    let dimension_types = dimensions::generate(&resources);
    let classes = network::serverbound_classes(&resources);
    generate_packets(&packets, &classes, &mut out);
    let network = network::generate(manifest_dir, &resources, &registries, &mut out);
    extractor::run(manifest_dir, vanilla, out_dir, &EXTRACTIONS);
    let steps: Vec<Step> = vec![
        Box::new(|out| physics::generate(state_count, out)),
        Box::new(|out| block_rules::generate(state_count, out)),
        Box::new(|out| interactions::generate(state_count, out)),
        Box::new(|out| redstone::generate(state_count, out)),
        Box::new(|out| random_ticks::generate(state_count, out)),
        Box::new(|out| game_events::generate(out)),
        Box::new(|out| debug_names::generate(out)),
        Box::new(|out| environment_attributes::generate(out)),
        Box::new(|out| insides::generate(out)),
        Box::new(|out| light::generate(state_count, out)),
        Box::new(|out| map_rules::generate(state_count, out)),
        Box::new(|out| block_placing::generate(state_count, out)),
        Box::new(|out| block_sounds::generate(state_count, out)),
        Box::new(|out| fluids::generate(state_count, out)),
        Box::new(|out| inputs::watch(&item_components::generate(&reports, &registries, out_dir, out))),
        Box::new(|out| commands::generate(out_dir, out)),
        Box::new(|out| inputs::watch(&predicates::generate(&resources, out))),
        Box::new(|out| attributes::generate(out_dir, out)),
        Box::new(|out| effects::generate(out_dir, out)),
        Box::new(|out| damage_types::generate(&network, out)),
        Box::new(|out| entity_types::generate(out_dir, out)),
        Box::new(|out| entity_data::generate(out_dir, out)),
        Box::new(|out| game_rules::generate(out_dir, out)),
        Box::new(|out| villagers::generate(state_count, out_dir, out)),
        Box::new(|out| slot_ranges::generate(out_dir, out)),
        Box::new(|out| {
            for dir in spawns::generate(vanilla, &registries, out_dir, out) {
                inputs::watch(&dir);
            }
        }),
        Box::new(|out| crafting_data::generate(&registries, out_dir, out)),
    ];
    let parts: Vec<String> = thread::scope(|scope| {
        let running: Vec<_> = steps
            .into_iter()
            .map(|step| {
                scope.spawn(move || {
                    let mut part = String::new();
                    step(&mut part);
                    part
                })
            })
            .collect();
        running
            .into_iter()
            .map(|step| step.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    for part in parts {
        out.push_str(&part);
    }
    unmapped::check();
    fs::write(out_dir.join("generated.rs"), out).expect("OUT_DIR is writable");
    for file in ["registries.json", "blocks.json", "packets.json"] {
        inputs::watch(&reports.join(file));
    }
    inputs::watch(&version_path);
    for dir in dimension_types {
        inputs::watch(&dir);
    }
    for input in &network.inputs {
        inputs::watch(input);
    }
    inputs::watch(&resources.join("net/minecraft/network/protocol"));
    inputs::watch(&root.join("vanilla.toml"));
    for jar in vanilla.classpath() {
        inputs::watch(&jar);
    }
    inputs::watch(&cache::table_source(vanilla));
}

pub(crate) fn read_json(path: &Path) -> Map<String, Value> {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    match serde_json::from_str(&text) {
        Ok(Value::Object(object)) => object,
        Ok(_) => panic!("{} is not a JSON object", path.display()),
        Err(error) => panic!("invalid {}: {error}", path.display()),
    }
}

pub(crate) fn object<'a>(value: &'a Value, what: &str) -> &'a Map<String, Value> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("{what} is not an object"))
}

pub(crate) fn number(value: &Value, what: &str) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{what} is not a number"))
}

fn protocol_ordered<'a>(entries: &'a Map<String, Value>, what: &str) -> Vec<&'a str> {
    let mut ordered = vec![None; entries.len()];
    for (name, entry) in entries {
        let id = number(&entry["protocol_id"], &format!("{what} {name}")) as usize;
        let slot = ordered
            .get_mut(id)
            .unwrap_or_else(|| panic!("{what} {name} has id {id} past the end"));
        assert!(slot.is_none(), "{what} id {id} is used twice");
        *slot = Some(name.as_str());
    }
    ordered
        .into_iter()
        .map(|name| name.expect("ids are dense"))
        .collect()
}

fn sorted_index(names: &[&str]) -> Vec<usize> {
    let mut index: Vec<usize> = (0..names.len()).collect();
    index.sort_by_key(|&id| names[id]);
    index
}

fn generate_version(version: &Map<String, Value>, out: &mut String) {
    let name = version["name"].as_str().expect("version.json name is text");
    let protocol = version["protocol_version"]
        .as_i64()
        .and_then(|protocol| i32::try_from(protocol).ok())
        .expect("version.json protocol_version is an int");
    let id = version["id"].as_str().expect("version.json id is text");
    writeln!(out, "pub const VERSION_NAME: &str = {name:?};").unwrap();
    writeln!(out, "pub const VERSION_ID: &str = {id:?};").unwrap();
    writeln!(out, "pub const PROTOCOL_VERSION: i32 = {protocol};").unwrap();
    let world = version["world_version"].as_i64().expect("version.json world_version is an int");
    let series = version["series_id"].as_str().expect("version.json series_id is text");
    let build_time = version["build_time"].as_str().expect("version.json build_time is text");
    let stable = version["stable"].as_bool().expect("version.json stable is a boolean");
    let packs = version["pack_version"].as_object().expect("version.json pack_version is an object");
    let pack = |kind: &str| {
        let part = |name: &str| {
            packs[&format!("{kind}_{name}")]
                .as_i64()
                .expect("pack versions are ints")
        };
        match part("minor") {
            minor if minor == i64::from(i32::MAX) => format!("{}.*", part("major")),
            minor => format!("{}.{minor}", part("major")),
        }
    };
    writeln!(out, "pub const WORLD_VERSION: i32 = {world};").unwrap();
    writeln!(out, "pub const VERSION_SERIES: &str = {series:?};").unwrap();
    writeln!(out, "pub const BUILD_TIME: &str = {build_time:?};").unwrap();
    writeln!(out, "pub const STABLE: bool = {stable};").unwrap();
    writeln!(out, "pub const RESOURCE_PACK_VERSION: &str = {:?};", pack("resource")).unwrap();
    writeln!(out, "pub const DATA_PACK_VERSION: &str = {:?};", pack("data")).unwrap();
    let format = |kind: &str| [packs[&format!("{kind}_major")].as_i64(), packs[&format!("{kind}_minor")].as_i64()].map(|part| part.expect("pack versions are ints"));
    let [data_major, data_minor] = format("data");
    writeln!(out, "pub const DATA_PACK_FORMAT: [i32; 2] = [{data_major}, {data_minor}];").unwrap();
}

fn generate_registries(registries: &Map<String, Value>, out: &mut String) {
    let ordered = protocol_ordered(registries, "registry");
    writeln!(
        out,
        "pub static REGISTRIES: [Registry; {}] = [",
        ordered.len()
    )
    .unwrap();
    for name in ordered {
        let registry = object(&registries[name], name);
        let entries = protocol_ordered(object(&registry["entries"], name), name);
        let default = registry.get("default").and_then(Value::as_str);
        writeln!(
            out,
            "Registry {{ name: {name:?}, default: {default:?}, entries: &{entries:?}, sorted: &{:?} }},",
            sorted_index(&entries)
        )
        .unwrap();
    }
    writeln!(out, "];").unwrap();
}

fn generate_blocks(blocks: &Map<String, Value>, block_registry: &Value, out: &mut String) -> usize {
    let order = protocol_ordered(
        object(&block_registry["entries"], "block registry"),
        "block",
    );
    assert_eq!(
        order.len(),
        blocks.len(),
        "blocks.json and the block registry disagree"
    );
    let mut properties: BTreeMap<(String, Vec<String>), usize> = BTreeMap::new();
    let mut definitions = Vec::new();
    let mut state_to_block = Vec::new();
    for (block_id, name) in order.iter().enumerate() {
        let block = object(
            blocks
                .get(*name)
                .unwrap_or_else(|| panic!("{name} missing from blocks.json")),
            name,
        );
        let empty = Map::new();
        let declared = block
            .get("properties")
            .map_or(&empty, |value| object(value, name));
        let mut keys: Vec<&String> = declared.keys().collect();
        keys.sort();
        let mut strides = Vec::new();
        let mut stride = 1;
        for key in keys.iter().rev() {
            let values: Vec<String> = declared[*key]
                .as_array()
                .unwrap_or_else(|| panic!("{name}.{key} values are not a list"))
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("{name}.{key} value is not text"))
                        .to_owned()
                })
                .collect();
            let count = values.len();
            let next = properties.len();
            let property = *properties.entry(((*key).clone(), values)).or_insert(next);
            strides.push((property, stride, count));
            stride *= count;
        }
        strides.reverse();
        let states = block["states"]
            .as_array()
            .unwrap_or_else(|| panic!("{name} states are not a list"));
        assert_eq!(
            states.len(),
            stride,
            "{name} has {} states, its properties allow {stride}",
            states.len()
        );
        let first = state_to_block.len();
        let mut default = None;
        for state in states {
            let id = number(&state["id"], name) as usize;
            let offset: usize = keys
                .iter()
                .zip(&strides)
                .map(|(key, (_, stride, _))| {
                    let value = state["properties"][key.as_str()]
                        .as_str()
                        .unwrap_or_else(|| panic!("{name} state {id} lacks {key}"));
                    let position = declared[key.as_str()]
                        .as_array()
                        .and_then(|values| values.iter().position(|candidate| candidate == value))
                        .unwrap_or_else(|| panic!("{name} state {id} has unknown {key}={value}"));
                    position * stride
                })
                .sum();
            assert_eq!(
                id,
                first + offset,
                "{name} state {id} is not where its properties put it"
            );
            if state.get("default").and_then(Value::as_bool) == Some(true) {
                assert!(
                    default.replace(id).is_none(),
                    "{name} has two default states"
                );
            }
        }
        let default = default.unwrap_or_else(|| panic!("{name} has no default state"));
        state_to_block.extend(std::iter::repeat_n(block_id, stride));
        let property_list: Vec<String> = strides
            .iter()
            .map(|(property, stride, _)| format!("({property}, {stride})"))
            .collect();
        definitions.push(format!(
            "BlockDefinition {{ name: {name:?}, first_state: {first}, state_count: {stride}, default_state: {default}, properties: &[{}] }},",
            property_list.join(", ")
        ));
    }
    let mut property_table = vec![String::new(); properties.len()];
    for ((name, values), id) in &properties {
        property_table[*id] =
            format!("PropertyDefinition {{ name: {name:?}, values: &{values:?} }},");
    }
    writeln!(
        out,
        "pub static PROPERTIES: [PropertyDefinition; {}] = [{}];",
        property_table.len(),
        property_table.join("")
    )
    .unwrap();
    writeln!(
        out,
        "pub static BLOCKS: [BlockDefinition; {}] = [{}];",
        definitions.len(),
        definitions.join("")
    )
    .unwrap();
    writeln!(
        out,
        "pub static STATE_TO_BLOCK: [u16; {}] = {state_to_block:?};",
        state_to_block.len()
    )
    .unwrap();
    state_to_block.len()
}

fn constant_name(name: &str) -> String {
    let name = name
        .strip_prefix("minecraft:")
        .unwrap_or_else(|| panic!("{name} is not in the minecraft namespace"));
    assert!(
        name.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '/'),
        "{name} cannot become a constant"
    );
    assert!(
        name.starts_with(|c: char| c.is_ascii_lowercase()),
        "{name} cannot become a constant"
    );
    name.replace('/', "_").to_ascii_uppercase()
}

fn generate_packets(
    packets: &Map<String, Value>,
    classes: &std::collections::HashMap<String, String>,
    out: &mut String,
) {
    writeln!(out, "pub mod packets {{").unwrap();
    for (state, directions) in packets {
        writeln!(out, "pub mod {state} {{").unwrap();
        for (direction, entries) in object(directions, state) {
            writeln!(out, "pub mod {direction} {{").unwrap();
            let ordered = protocol_ordered(
                object(entries, direction),
                &format!("{state} {direction} packet"),
            );
            for name in &ordered {
                let id = number(&entries[*name]["protocol_id"], name);
                writeln!(out, "pub const {}: i32 = {id};", constant_name(name)).unwrap();
            }
            if direction == "clientbound" {
                let names: Vec<&str> = ordered.iter().map(|name| name.trim_start_matches("minecraft:")).collect();
                writeln!(out, "pub static NAMES: [&str; {}] = {names:?};", names.len()).unwrap();
            }
            if direction == "serverbound" {
                let named: Vec<(&str, &str)> = ordered
                    .iter()
                    .map(|name| {
                        let class = classes.get(*name).unwrap_or_else(|| {
                            panic!("no Java class found for serverbound packet {name}")
                        });
                        (*name, class.as_str())
                    })
                    .collect();
                writeln!(
                    out,
                    "pub static BY_ID: [(&str, &str); {}] = {named:?};",
                    named.len()
                )
                .unwrap();
            }
            writeln!(out, "}}").unwrap();
        }
        writeln!(out, "}}").unwrap();
    }
    writeln!(out, "}}").unwrap();
}
