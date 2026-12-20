use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use calcite_anvil::{ChunkRecord, Compression, DEFAULT_DEFLATE_LEVEL, ExternalWrite, HeaderProblem, RegionError, RegionFile};
use calcite_nbt::{Accounter, Compound, Oversized, read_named, write_named};

const MAX_OPEN_REGIONS: usize = 256;
const NAMED_COMPRESSIONS: [(&str, Compression); 3] = [("lz4", Compression::Lz4), ("none", Compression::None), ("deflate", Compression::Deflate)];

static SELECTED_COMPRESSION: AtomicU8 = AtomicU8::new(2);
static SYNC_WRITES: AtomicBool = AtomicBool::new(true);

pub fn configure_sync_writes(sync: bool) {
    SYNC_WRITES.store(sync, Ordering::Relaxed);
}

pub fn configure_region_compression(name: &str) -> Result<(), String> {
    let Some((_, compression)) = NAMED_COMPRESSIONS.iter().find(|(option, _)| *option == name) else {
        let names: Vec<&str> = NAMED_COMPRESSIONS.iter().map(|(option, _)| *option).collect();
        return Err(format!(
            "Invalid `region-file-compression` value `{name}` in server.properties. Please use one of: {}",
            names.join(", ")
        ));
    };
    SELECTED_COMPRESSION.store(compression.id(), Ordering::Relaxed);
    Ok(())
}

fn selected_compression() -> Compression {
    Compression::from_id(SELECTED_COMPRESSION.load(Ordering::Relaxed)).expect("only known compressions are selected")
}

pub struct ChunkStorage {
    dir: PathBuf,
    open: HashMap<(i32, i32), (u64, RegionFile)>,
    access: u64,
    header_problems: Option<Vec<(PathBuf, HeaderProblem)>>,
    oversized: Vec<Oversized>,
    external_writes: Vec<ExternalWrite>,
    mixed_streams: bool,
    deflate_level: u8,
}

pub enum ReadFailure {
    Stream(RegionError),
    Broken(String),
}

impl ChunkStorage {
    pub fn new(dir: PathBuf) -> ChunkStorage {
        ChunkStorage {
            dir,
            open: HashMap::new(),
            access: 0,
            header_problems: None,
            oversized: Vec::new(),
            external_writes: Vec::new(),
            mixed_streams: false,
            deflate_level: DEFAULT_DEFLATE_LEVEL,
        }
    }

    pub fn reporting(dir: PathBuf) -> ChunkStorage {
        ChunkStorage { header_problems: Some(Vec::new()), ..Self::new(dir) }
    }

    pub fn set_deflate_level(&mut self, level: u8) {
        self.deflate_level = level;
    }

    pub fn read(&mut self, x: i32, z: i32) -> Result<Option<Compound>, String> {
        self.read_checked(x, z).map_err(|failure| match failure {
            ReadFailure::Stream(error) => error.to_string(),
            ReadFailure::Broken(error) => error,
        })
    }

    pub fn read_checked(&mut self, x: i32, z: i32) -> Result<Option<Compound>, ReadFailure> {
        self.read_record(x, z)?.as_ref().map(Self::decode).transpose()
    }

    pub fn read_record(&mut self, x: i32, z: i32) -> Result<Option<ChunkRecord>, ReadFailure> {
        let Some(region) = self.region(x, z, false).map_err(ReadFailure::Broken)? else {
            return Ok(None);
        };
        let read = region.read_record(x, z);
        let mixed = region.take_mixed_streams();
        self.mixed_streams |= mixed;
        read.map_err(ReadFailure::from)
    }

    pub fn decode(record: &ChunkRecord) -> Result<Compound, ReadFailure> {
        let bytes = record.decode()?;
        read_named(&bytes, &mut Accounter::unlimited()).map_err(|error| ReadFailure::Broken(error.to_string()))
    }

    pub fn take_oversized(&mut self) -> Vec<Oversized> {
        std::mem::take(&mut self.oversized)
    }

    pub fn take_mixed_streams(&mut self) -> bool {
        std::mem::take(&mut self.mixed_streams)
    }

    pub fn take_external_writes(&mut self) -> Vec<ExternalWrite> {
        std::mem::take(&mut self.external_writes)
    }

    pub fn take_header_problems(&mut self) -> Vec<(PathBuf, HeaderProblem)> {
        self.header_problems.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub fn write(&mut self, x: i32, z: i32, chunk: &Compound) -> Result<(), String> {
        let (record, oversized) = Self::encode(chunk, self.deflate_level);
        self.oversized.extend(oversized);
        self.write_records(&[(x, z, &record?)])
    }

    pub fn encode(chunk: &Compound, deflate_level: u8) -> (Result<ChunkRecord, String>, Vec<Oversized>) {
        let mut bytes = Vec::new();
        let oversized = write_named(chunk, &mut bytes);
        let record = ChunkRecord::encode(selected_compression(), &bytes, deflate_level);
        (record.map_err(|error| error.to_string()), oversized)
    }

    pub fn write_records(&mut self, records: &[(i32, i32, &ChunkRecord)]) -> Result<(), String> {
        let Some(&(x, z, _)) = records.first() else { return Ok(()) };
        let region = self.region(x, z, true)?.expect("created on demand");
        let written = region.write_batch(records, SYNC_WRITES.load(Ordering::Relaxed));
        let external = region.take_external_writes();
        self.external_writes.extend(external);
        written.map_err(|error| error.to_string())
    }

    pub fn clear(&mut self, x: i32, z: i32) -> Result<(), String> {
        let Some(region) = self.region(x, z, false)? else {
            return Ok(());
        };
        region.clear(x, z).map_err(|error| error.to_string())?;
        synced(region)
    }

    pub fn close(&mut self) -> Result<(), String> {
        let mut result = Ok(());
        for (_, (_, region)) in self.open.drain() {
            if let Err(error) = region.close() {
                result = Err(error.to_string());
            }
        }
        result
    }

    fn region(&mut self, x: i32, z: i32, create: bool) -> Result<Option<&mut RegionFile>, String> {
        let key = (x >> 5, z >> 5);
        if !self.open.contains_key(&key) {
            let path = self.dir.join(format!("r.{}.{}.mca", key.0, key.1));
            if !create && !path.is_file() {
                return Ok(None);
            }
            if self.open.len() >= MAX_OPEN_REGIONS {
                let oldest = *self.open.iter().min_by_key(|(_, (access, _))| *access).expect("cache is full").0;
                if let Some((_, region)) = self.open.remove(&oldest) {
                    region.close().map_err(|error| error.to_string())?;
                }
            }
            fs::create_dir_all(&self.dir).map_err(|error| format!("{}: {error}", self.dir.display()))?;
            let (region, problems) = RegionFile::open(&path, selected_compression())
                .map_err(|error| format!("{}: {error}", path.display()))?;
            self.note_problems(&path, problems);
            self.open.insert(key, (0, region));
        }
        self.access += 1;
        Ok(self.open.get_mut(&key).map(|(access, region)| {
            *access = self.access;
            region
        }))
    }

    fn note_problems(&mut self, path: &Path, problems: Vec<HeaderProblem>) {
        if let Some(noted) = &mut self.header_problems {
            noted.extend(problems.into_iter().map(|problem| (path.to_path_buf(), problem)));
        }
    }
}

impl From<RegionError> for ReadFailure {
    fn from(error: RegionError) -> Self {
        match error {
            RegionError::Io(error) => Self::Broken(error.to_string()),
            error => Self::Stream(error),
        }
    }
}

fn synced(region: &RegionFile) -> Result<(), String> {
    if SYNC_WRITES.load(Ordering::Relaxed) {
        region.sync_data().map_err(|error| error.to_string())?;
    }
    Ok(())
}
