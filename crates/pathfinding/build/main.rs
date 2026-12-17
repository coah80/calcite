use std::env;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use calcite_vanilla::Vanilla;

const EXTRACTOR: &str = "build/PathfindingBlocks.java";

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let vanilla = Vanilla::for_build_script(&manifest_dir);
    let extracted = out_dir.join("pathfinding_blocks.txt");
    if !vanilla.restore_tables(&manifest_dir, &[&extracted]) {
        let classpath = env::join_paths(vanilla.classpath()).expect("classpath entries contain a separator");
        let status = Command::new(vanilla.java())
            .arg("-cp")
            .arg(classpath)
            .arg(manifest_dir.join(EXTRACTOR))
            .arg(&extracted)
            .current_dir(&out_dir)
            .status()
            .unwrap_or_else(|error| panic!("cannot start java for {EXTRACTOR}: {error}"));
        assert!(status.success(), "{EXTRACTOR} failed with {status}");
        vanilla.save_tables(&manifest_dir, &[&extracted]);
    }
    println!("cargo::rerun-if-changed={}", manifest_dir.join(EXTRACTOR).display());
    let text = fs::read_to_string(&extracted).expect("the extractor wrote its output");
    let mut facts: Vec<u16> = Vec::new();
    let mut rules: Vec<(u32, u8, u8, u8)> = Vec::new();
    for (state, line) in text.lines().enumerate() {
        let numbers: Vec<u16> = line
            .split(' ')
            .map(|number| number.parse().unwrap_or_else(|_| panic!("{EXTRACTOR} wrote the unexpected line {line}")))
            .collect();
        assert!(numbers.len() % 3 == 1, "{EXTRACTOR} wrote the unexpected line {line}");
        facts.push(numbers[0]);
        for rule in numbers[1..].chunks(3) {
            rules.push((state as u32, rule[0] as u8, rule[1] as u8, rule[2] as u8));
        }
    }
    let mut out = String::new();
    writeln!(out, "pub static STATE_FACTS: [u16; {}] = {:?};", facts.len(), facts).expect("writing to a string works");
    writeln!(out, "pub static FLUID_TAG_RULES: [(u32, u8, u8, u8); {}] = {:?};", rules.len(), rules).expect("writing to a string works");
    fs::write(out_dir.join("generated.rs"), out).expect("the generated file can be written");
}
