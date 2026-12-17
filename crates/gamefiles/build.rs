use std::fmt::Write;
use std::path::PathBuf;
use std::{env, fs};

use calcite_vanilla::Vanilla;
use sha2::{Digest, Sha256};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let vanilla = Vanilla::for_build_script(&manifest_dir);
    let mut out = String::new();
    writeln!(out, "pub const VERSION: &str = {:?};", vanilla.version).unwrap();
    writeln!(out, "const SERVER_URL: &str = {:?};", vanilla.server_url).unwrap();
    writeln!(out, "const SERVER_SHA1: &str = {:?};", vanilla.server_sha1).unwrap();
    writeln!(out, "pub const GAME_SHA256: &str = {:?};", vanilla.game_sha256).unwrap();
    let game_jar = vanilla.game_jar();
    let game = fs::read(&game_jar).unwrap_or_else(|error| panic!("cannot read {}: {error}", game_jar.display()));
    let sha256: String = Sha256::digest(&game).iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(sha256, vanilla.game_sha256, "{} doesn't match game_sha256 in vanilla.toml: run tools/vanilla.sh", game_jar.display());
    writeln!(out, "const GAME_CRC32: u32 = {};", crc32fast::hash(&game)).unwrap();
    fs::write(out_dir.join("pins.rs"), out).expect("OUT_DIR is writable");
}
