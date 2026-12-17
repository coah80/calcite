use std::env;
use std::path::Path;
use std::process::Command;

use calcite_vanilla::Vanilla;

use crate::inputs;

const LAUNCHER: &str = "build/Extractors.java";

pub struct Extraction {
    pub source: &'static str,
    pub outputs: &'static [&'static str],
}

pub fn run(manifest_dir: &Path, vanilla: &Vanilla, out_dir: &Path, extractions: &[&Extraction]) {
    let tables = vanilla.table_dir(manifest_dir);
    let launcher = manifest_dir.join(LAUNCHER);
    inputs::watch(&launcher);
    for extraction in extractions {
        inputs::watch(&manifest_dir.join(extraction.source));
    }
    let table_paths = |dir: &Path| {
        std::fs::read_dir(dir).expect("missing table directory").map(|entry| entry.expect("cannot read table").path())
            .filter(|path| path.is_file() && matches!(path.extension().and_then(|ext| ext.to_str()), Some("bin" | "json" | "txt")))
            .map(|path| out_dir.join(path.file_name().expect("missing file name")))
            .collect::<Vec<_>>()
    };
    if tables.is_dir() {
        let paths = table_paths(&tables);
        let outputs = paths.iter().map(|path| path.as_path()).collect::<Vec<_>>();
        let complete = extractions.iter().flat_map(|e| e.outputs).all(|&name| name == "." || tables.join(name).is_file());
        if complete && vanilla.restore_tables(manifest_dir, &outputs) { return; }
    }
    let classpath =
        env::join_paths(vanilla.classpath()).expect("classpath entries contain a separator");
    let mut command = Command::new(vanilla.java());
    command.arg("-cp").arg(classpath).arg(&launcher);
    for extraction in extractions {
        command.arg(manifest_dir.join(extraction.source));
        command.arg(extraction.outputs.len().to_string());
        for output in extraction.outputs {
            command.arg(out_dir.join(output));
        }
    }
    let status = command
        .current_dir(out_dir)
        .status()
        .unwrap_or_else(|error| panic!("cannot start java for {LAUNCHER}: {error}"));
    assert!(status.success(), "{LAUNCHER} failed with {status}");
    let paths = table_paths(out_dir);
    vanilla.save_tables(manifest_dir, &paths.iter().map(|path| path.as_path()).collect::<Vec<_>>());
}
