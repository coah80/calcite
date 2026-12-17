use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use super::Vanilla;

impl Vanilla {
    pub fn table_dir(&self, manifest: &Path) -> PathBuf {
        let mut sources = fs::read_dir(manifest.join("build")).expect("missing build directory")
            .map(|entry| entry.expect("cannot read extractor filename").path())
            .filter(|file| file.extension().is_some_and(|e| e == "java"))
            .collect::<Vec<_>>();
        sources.sort();
        let mut hash = Sha256::new();
        hash.update(self.game_sha256.as_bytes());
        for file in sources {
            hash.update(file.file_name().unwrap_or_default().as_encoded_bytes());
            hash.update(Sha256::digest(fs::read(&file).expect("cannot read extractor")));
        }
        let digest: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        self.dir().join("tables").join(manifest.file_name().expect("missing crate name")).join(digest)
    }

    pub fn restore_tables(&self, manifest: &Path, outputs: &[&Path]) -> bool {
        let dir = self.table_dir(manifest);
        if !dir.is_dir() { return false; }
        for output in outputs {
            let file = dir.join(output.file_name().expect("missing table name"));
            if !file.is_file() { return false; }
            println!("cargo::rerun-if-changed={}", file.display());
            fs::copy(&file, output).unwrap_or_else(|error| panic!("cannot restore {}: {error}", file.display()));
        }
        true
    }

    pub fn save_tables(&self, manifest: &Path, outputs: &[&Path]) {
        let dir = self.table_dir(manifest);
        if let Err(error) = save(&dir, outputs) {
            println!("cargo::warning=cannot save extracted game tables at {}: {error}", dir.display());
        }
    }
}

fn save(dir: &Path, outputs: &[&Path]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for output in outputs {
        let file = dir.join(output.file_name().expect("missing table name"));
        let staging = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::copy(output, &staging)?;
        if let Err(error) = fs::rename(&staging, &file) {
            let _ = fs::remove_file(staging);
            if !file.is_file() { return Err(error); }
        }
    }
    Ok(())
}
