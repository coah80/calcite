use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use calcite_vanilla::Vanilla;
use sha2::{Digest, Sha256};

use crate::inputs;

const SOURCES: [&str; 10] = [
    "vanilla.toml",
    "Cargo.toml",
    "Cargo.lock",
    "crates/data/Cargo.toml",
    "crates/data/build",
    "crates/nbt",
    "crates/java",
    "crates/java-core",
    "crates/math",
    "crates/vanilla",
];
const KEPT_ENTRIES: usize = 8;
const ABANDONED_AFTER: Duration = Duration::from_secs(3600);
const LISTS: &str = "inputs";
const STAGING: &str = "staging-";
const OUTPUT: &str = "out";
const STAMP: &str = "used";

pub struct Cache {
    root: PathBuf,
    dir: PathBuf,
    sources: Vec<PathBuf>,
    list: PathBuf,
}

impl Cache {
    pub fn open(root: &Path, vanilla: &Vanilla) -> Option<Cache> {
        let home = std::env::var_os("HOME")?;
        let dir = PathBuf::from(home).join(".cache/calcite-data");
        let mut sources: Vec<PathBuf> = SOURCES.iter().map(|source| root.join(source)).collect();
        sources.extend(vanilla.classpath());
        sources.push(table_source(vanilla));
        let list = dir.join(LISTS).join(digest(root, &sources));
        Some(Cache { root: root.to_owned(), dir, sources, list })
    }

    pub fn restore(&self, out_dir: &Path) -> io::Result<bool> {
        let text = match fs::read_to_string(&self.list) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        let watched: Vec<PathBuf> = text.lines().map(|line| self.root.join(line)).collect();
        let entry = self.entry(&watched);
        if !entry.join(STAMP).is_file() {
            return Ok(false);
        }
        clear(out_dir)?;
        copy_tree(&entry.join(OUTPUT), out_dir)?;
        touch(&entry.join(STAMP))?;
        touch(&self.list)?;
        for path in &watched {
            inputs::watch(path);
        }
        Ok(true)
    }

    pub fn store(&self, out_dir: &Path, watched: &[PathBuf]) -> io::Result<()> {
        let lines: BTreeSet<String> = watched.iter().map(|path| relative(&self.root, path)).collect();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let lists = self.dir.join(LISTS);
        fs::create_dir_all(&lists)?;
        let staged_list = lists.join(format!("{STAGING}{}", std::process::id()));
        fs::write(&staged_list, text)?;
        fs::rename(&staged_list, &self.list)?;
        let entry = self.entry(watched);
        if entry.join(STAMP).is_file() {
            touch(&entry.join(STAMP))?;
        } else {
            let staged = self.dir.join(format!("{STAGING}{}", std::process::id()));
            fs::create_dir_all(&staged)?;
            copy_tree(out_dir, &staged.join(OUTPUT))?;
            fs::write(staged.join(STAMP), "")?;
            if let Err(error) = fs::rename(&staged, &entry) {
                fs::remove_dir_all(&staged)?;
                if !entry.join(STAMP).is_file() {
                    return Err(error);
                }
            }
        }
        prune(&lists, |path| path.clone())?;
        prune(&self.dir, |path| path.join(STAMP))
    }

    fn entry(&self, watched: &[PathBuf]) -> PathBuf {
        let mut inputs = self.sources.clone();
        inputs.extend_from_slice(watched);
        self.dir.join(digest(&self.root, &inputs))
    }
}

pub fn clear(dir: &Path) -> io::Result<()> {
    fs::remove_dir_all(dir)?;
    fs::create_dir_all(dir)
}

pub fn table_source(vanilla: &Vanilla) -> PathBuf {
    let tables = vanilla.table_dir(&vanilla.repository().join("crates/data"));
    if tables.is_dir() { return tables; }
    let java = vanilla.java();
    let home = java.ancestors().nth(2).expect("java sits in the JDK's bin folder");
    let release = home.join("release");
    assert!(release.is_file(), "the JDK in {} has no release file", home.display());
    release
}

fn relative(root: &Path, path: &Path) -> String {
    let inside = path
        .strip_prefix(root)
        .unwrap_or_else(|_| panic!("the input {} is outside {}", path.display(), root.display()));
    let parts: Vec<String> =
        inside.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    parts.join("/")
}

fn digest(root: &Path, paths: &[PathBuf]) -> String {
    let mut files = BTreeSet::new();
    let mut missing = BTreeSet::new();
    for path in paths {
        if path.is_dir() {
            collect_files(path, &mut files);
        } else if path.is_file() {
            files.insert(path.clone());
        } else {
            missing.insert(relative(root, path));
        }
    }
    let files: Vec<PathBuf> = files.into_iter().collect();
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let hashes: BTreeMap<String, Vec<u8>> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|worker| {
                let files = &files;
                scope.spawn(move || {
                    files
                        .iter()
                        .skip(worker)
                        .step_by(workers)
                        .map(|file| {
                            let bytes = fs::read(file)
                                .unwrap_or_else(|error| panic!("cannot read {}: {error}", file.display()));
                            (relative(root, file), Sha256::digest(&bytes).to_vec())
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    let mut combined = Sha256::new();
    for (name, hash) in &hashes {
        combined.update(name.as_bytes());
        combined.update([0]);
        combined.update(hash);
    }
    for name in &missing {
        combined.update(name.as_bytes());
        combined.update([1]);
    }
    combined.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn collect_files(dir: &Path, files: &mut BTreeSet<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()))
            .path();
        if path.is_dir() {
            collect_files(&path, files);
        } else {
            files.insert(path);
        }
    }
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn touch(path: &Path) -> io::Result<()> {
    fs::File::options().write(true).open(path)?.set_modified(SystemTime::now())
}

fn prune(dir: &Path, stamp: impl Fn(&PathBuf) -> PathBuf) -> io::Result<()> {
    let now = SystemTime::now();
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        if name == LISTS {
            continue;
        }
        if name.to_string_lossy().starts_with(STAGING) {
            let age = now.duration_since(entry.metadata()?.modified()?).unwrap_or_default();
            if age > ABANDONED_AFTER {
                remove(&path)?;
            }
            continue;
        }
        let used = fs::metadata(stamp(&path)).and_then(|metadata| metadata.modified());
        entries.push((used.unwrap_or(SystemTime::UNIX_EPOCH), path));
    }
    entries.sort();
    entries.reverse();
    for (_, path) in entries.into_iter().skip(KEPT_ENTRIES) {
        remove(&path)?;
    }
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}
