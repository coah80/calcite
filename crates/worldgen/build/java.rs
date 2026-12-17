use std::env;
use std::path::Path;
use std::process::Command;

use calcite_vanilla::Vanilla;

pub fn run(manifest_dir: &Path, vanilla: &Vanilla, source: &str, out_dir: &Path, args: &[&Path]) {
    if !vanilla.restore_tables(manifest_dir, args) {
        let classpath = env::join_paths(vanilla.classpath()).expect("classpath entries contain a separator");
        let status = Command::new(vanilla.java())
            .arg("-cp")
            .arg(classpath)
            .arg(manifest_dir.join(source))
            .args(args)
            .current_dir(out_dir)
            .status()
            .unwrap_or_else(|error| panic!("cannot start java for {source}: {error}"));
        assert!(status.success(), "{source} failed with {status}");
        vanilla.save_tables(manifest_dir, args);
    }
    println!("cargo::rerun-if-changed={}", manifest_dir.join(source).display());
}
