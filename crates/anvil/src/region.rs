use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::compression::{Compression, DEFAULT_DEFLATE_LEVEL};
use crate::sectors::Sectors;

const SECTOR_BYTES: usize = 4096;
const HEADER_BYTES: usize = 2 * SECTOR_BYTES;
const CHUNKS: usize = 1024;
const CHUNK_HEADER_SIZE: usize = 5;
const EXTERNAL_STREAM_FLAG: u8 = 128;
const EXTERNAL_CHUNK_THRESHOLD: usize = 256;
const CUSTOM_COMPRESSION: u8 = 127;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderProblem {
    TruncatedHeader { bytes: usize },
    OverlapsHeader { index: usize, sector: usize },
    ZeroSize { index: usize },
    OutOfBounds { index: usize, sector: usize },
}

#[derive(Debug)]
pub enum RegionError {
    Io(io::Error),
    TruncatedChunkHeader { expected: usize, read: usize },
    MissingStream,
    TruncatedStream { declared: i32, available: usize },
    NegativeLength(i32),
    UnknownCompression(u8),
    CustomCompression(String),
    MissingExternalFile(PathBuf),
}

impl fmt::Display for RegionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegionError::Io(error) => write!(formatter, "region file I/O failed: {error}"),
            RegionError::TruncatedChunkHeader { expected, read } => {
                write!(formatter, "chunk header is truncated: expected {expected} but read {read}")
            }
            RegionError::MissingStream => {
                write!(formatter, "chunk is allocated, but its stream is missing")
            }
            RegionError::TruncatedStream {
                declared,
                available,
            } => {
                write!(
                    formatter,
                    "chunk stream is truncated: declared {declared} bytes, found {available}"
                )
            }
            RegionError::NegativeLength(length) => {
                write!(formatter, "chunk declares a negative size {length}")
            }
            RegionError::UnknownCompression(id) => {
                write!(formatter, "chunk has unknown compression {id}")
            }
            RegionError::CustomCompression(name) => {
                write!(formatter, "chunk uses custom compression {name}")
            }
            RegionError::MissingExternalFile(path) => {
                write!(formatter, "external chunk {} is missing", path.display())
            }
        }
    }
}

impl std::error::Error for RegionError {}

impl From<io::Error> for RegionError {
    fn from(error: io::Error) -> RegionError {
        RegionError::Io(error)
    }
}

pub struct ExternalWrite {
    pub x: i32,
    pub z: i32,
    pub bytes: usize,
    pub path: PathBuf,
}

pub struct ChunkRecord {
    data: Vec<u8>,
}

impl ChunkRecord {
    pub fn encode(compression: Compression, nbt: &[u8], deflate_level: u8) -> io::Result<Self> {
        let version = compression.id();
        let mut data = vec![0, 0, 0, 0, version];
        compression.compress_at(nbt, &mut data, deflate_level)?;
        let length = i32::try_from(data.len() - CHUNK_HEADER_SIZE + 1)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "chunk exceeds 2 GiB"))?;
        data[..4].copy_from_slice(&length.to_be_bytes());
        Ok(Self { data })
    }

    pub fn decode(&self) -> Result<Vec<u8>, RegionError> {
        decompress(self.data[4], &self.data[CHUNK_HEADER_SIZE..])
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    fn external(&self) -> bool {
        self.bytes().div_ceil(SECTOR_BYTES) >= EXTERNAL_CHUNK_THRESHOLD
    }
}

pub struct RegionFile {
    file: File,
    external_dir: PathBuf,
    compression: Compression,
    offsets: [u32; CHUNKS],
    timestamps: [u32; CHUNKS],
    sectors: Sectors,
    mixed_streams: bool,
    external_writes: Vec<ExternalWrite>,
}

impl RegionFile {
    pub fn open(
        path: &Path,
        compression: Compression,
    ) -> io::Result<(RegionFile, Vec<HeaderProblem>)> {
        let external_dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let size = file.metadata()?.len();
        let mut header = vec![0; HEADER_BYTES];
        let read = read_up_to(&mut file, &mut header)?;
        let mut offsets = [0; CHUNKS];
        let mut timestamps = [0; CHUNKS];
        for index in 0..CHUNKS {
            offsets[index] = u32::from_be_bytes(
                header[index * 4..index * 4 + 4]
                    .try_into()
                    .expect("4 bytes"),
            );
            let at = SECTOR_BYTES + index * 4;
            timestamps[index] = u32::from_be_bytes(header[at..at + 4].try_into().expect("4 bytes"));
        }
        let mut sectors = Sectors::default();
        sectors.force(0, 2);
        let mut problems = Vec::new();
        if read > 0 {
            if read != HEADER_BYTES {
                problems.push(HeaderProblem::TruncatedHeader { bytes: read });
            }
            for (index, offset) in offsets.iter_mut().enumerate() {
                if *offset == 0 {
                    continue;
                }
                let (sector, count) = unpack(*offset);
                let problem = if sector < 2 {
                    Some(HeaderProblem::OverlapsHeader { index, sector })
                } else if count == 0 {
                    Some(HeaderProblem::ZeroSize { index })
                } else if sector as u64 * SECTOR_BYTES as u64 > size {
                    Some(HeaderProblem::OutOfBounds { index, sector })
                } else {
                    None
                };
                match problem {
                    Some(problem) => {
                        problems.push(problem);
                        *offset = 0;
                    }
                    None => sectors.force(sector, count),
                }
            }
        }
        let region = RegionFile {
            file,
            external_dir,
            compression,
            offsets,
            timestamps,
            sectors,
            mixed_streams: false,
            external_writes: Vec::new(),
        };
        Ok((region, problems))
    }

    pub fn has_chunk(&self, x: i32, z: i32) -> bool {
        self.offsets[index(x, z)] != 0
    }

    pub fn chunk_exists(&mut self, x: i32, z: i32) -> bool {
        let offset = self.offsets[index(x, z)];
        if offset == 0 {
            return false;
        }
        let (sector, count) = unpack(offset);
        let mut header = [0; CHUNK_HEADER_SIZE];
        let read = self
            .file
            .seek(SeekFrom::Start((sector * SECTOR_BYTES) as u64))
            .and_then(|_| read_up_to(&mut self.file, &mut header));
        if !matches!(read, Ok(CHUNK_HEADER_SIZE)) {
            return false;
        }
        let length = i32::from_be_bytes(header[0..4].try_into().expect("4 bytes"));
        let version = header[4];
        if version & EXTERNAL_STREAM_FLAG != 0 {
            return valid_version(version & !EXTERNAL_STREAM_FLAG)
                && self.external_path(x, z).is_file();
        }
        if !valid_version(version) || length == 0 {
            return false;
        }
        let stream_length = length.wrapping_sub(1);
        stream_length >= 0 && stream_length as usize <= SECTOR_BYTES * count
    }

    pub fn timestamp(&self, x: i32, z: i32) -> u32 {
        self.timestamps[index(x, z)]
    }

    pub fn read_chunk(&mut self, x: i32, z: i32) -> Result<Option<Vec<u8>>, RegionError> {
        self.read_record(x, z)?.map(|record| record.decode()).transpose()
    }

    pub fn read_record(&mut self, x: i32, z: i32) -> Result<Option<ChunkRecord>, RegionError> {
        let offset = self.offsets[index(x, z)];
        if offset == 0 {
            return Ok(None);
        }
        let (sector, count) = unpack(offset);
        let mut buffer = vec![0; count * SECTOR_BYTES];
        self.file
            .seek(SeekFrom::Start((sector * SECTOR_BYTES) as u64))?;
        let available = read_up_to(&mut self.file, &mut buffer)?;
        if available < CHUNK_HEADER_SIZE {
            return Err(RegionError::TruncatedChunkHeader {
                expected: buffer.len(),
                read: available,
            });
        }
        let length = i32::from_be_bytes(buffer[0..4].try_into().expect("4 bytes"));
        let version = buffer[4];
        if length == 0 {
            return Err(RegionError::MissingStream);
        }
        if version & EXTERNAL_STREAM_FLAG != 0 {
            if length != 1 {
                self.mixed_streams = true;
            }
            let path = self.external_path(x, z);
            if !path.is_file() {
                return Err(RegionError::MissingExternalFile(path));
            }
            let mut file = File::open(path)?;
            let mut data = vec![0, 0, 0, 0, version & !EXTERNAL_STREAM_FLAG];
            file.read_to_end(&mut data)?;
            let length = (data.len() - CHUNK_HEADER_SIZE + 1) as i32;
            data[..4].copy_from_slice(&length.to_be_bytes());
            return Ok(Some(ChunkRecord { data }));
        }
        let stream_length = length.wrapping_sub(1);
        let remaining = available - CHUNK_HEADER_SIZE;
        if i64::from(stream_length) > remaining as i64 {
            return Err(RegionError::TruncatedStream {
                declared: stream_length,
                available: remaining,
            });
        }
        if stream_length < 0 {
            return Err(RegionError::NegativeLength(length));
        }
        buffer.truncate(CHUNK_HEADER_SIZE + stream_length as usize);
        Ok(Some(ChunkRecord { data: buffer }))
    }

    pub fn take_mixed_streams(&mut self) -> bool {
        std::mem::take(&mut self.mixed_streams)
    }

    pub fn take_external_writes(&mut self) -> Vec<ExternalWrite> {
        std::mem::take(&mut self.external_writes)
    }

    pub fn write_chunk(&mut self, x: i32, z: i32, nbt: &[u8]) -> io::Result<()> {
        self.write_chunk_at(x, z, nbt, DEFAULT_DEFLATE_LEVEL)
    }

    pub fn write_chunk_at(&mut self, x: i32, z: i32, nbt: &[u8], deflate_level: u8) -> io::Result<()> {
        let record = ChunkRecord::encode(self.compression, nbt, deflate_level)?;
        self.write_batch(&[(x, z, &record)], false)
    }

    pub fn write_batch(&mut self, records: &[(i32, i32, &ChunkRecord)], sync: bool) -> io::Result<()> {
        if records.is_empty() {
            return Ok(());
        }
        let mut seen = [0u64; CHUNKS / 64];
        for &(x, z, _) in records {
            let i = index(x, z);
            let bit = 1 << (i % 64);
            if seen[i / 64] & bit != 0 || (x >> 5, z >> 5) != (records[0].0 >> 5, records[0].1 >> 5) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected distinct chunks in one region"));
            }
            seen[i / 64] |= bit;
        }
        let mut changes = Vec::with_capacity(records.len());
        let staged = (|| {
            for &(x, z, record) in records {
                let count = if record.external() { 1 } else { record.bytes().div_ceil(SECTOR_BYTES) };
                let sector = self.sectors.allocate(count);
                if sector > 0xff_ffff {
                    self.sectors.free(sector, count);
                    return Err(io::Error::other("region offset exceeds 24 bits"));
                }
                let i = index(x, z);
                changes.push((i, self.offsets[i], pack(sector, count)));
                if record.external() {
                    self.write_at(sector, &[0, 0, 0, 1, record.data[4] | EXTERNAL_STREAM_FLAG])?;
                } else {
                    self.write_at(sector, &record.data)?;
                }
            }
            if sync {
                self.sync_data()?;
            }
            for &(x, z, record) in records {
                if record.external() {
                    self.write_external(x, z, record, sync)?;
                }
            }
            Ok::<_, io::Error>(())
        })();
        if let Err(error) = staged {
            for (_, _, new) in changes {
                let (sector, count) = unpack(new);
                self.sectors.free(sector, count);
            }
            return Err(error);
        }
        let stamp = now();
        for &(i, _, new) in &changes {
            self.offsets[i] = new;
            self.timestamps[i] = stamp;
        }
        self.write_header()?;
        if sync {
            self.sync_data()?;
        }
        for (_, old, _) in changes {
            if old != 0 {
                let (sector, count) = unpack(old);
                self.sectors.free(sector, count);
            }
        }
        for &(x, z, record) in records {
            if !record.external() {
                remove_if_exists(&self.external_path(x, z))?;
            }
        }
        Ok(())
    }

    fn write_external(&mut self, x: i32, z: i32, record: &ChunkRecord, sync: bool) -> io::Result<()> {
        let path = self.external_path(x, z);
        let temporary = self.external_dir.join(format!("tmp.{x}.{z}.tmp"));
        let result = (|| {
            let mut file = File::create(&temporary)?;
            file.write_all(&record.data[CHUNK_HEADER_SIZE..])?;
            if sync {
                file.sync_all()?;
            }
            drop(file);
            fs::rename(&temporary, &path)?;
            #[cfg(unix)]
            if sync {
                File::open(&self.external_dir)?.sync_all()?;
            }
            Ok::<_, io::Error>(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        self.external_writes.push(ExternalWrite { x, z, bytes: record.bytes(), path });
        Ok(())
    }

    pub fn sync_data(&self) -> io::Result<()> {
        self.file.sync_data()
    }

    pub fn clear(&mut self, x: i32, z: i32) -> io::Result<()> {
        let index = index(x, z);
        let offset = self.offsets[index];
        if offset == 0 {
            return Ok(());
        }
        self.set_offset(index, 0)?;
        remove_if_exists(&self.external_path(x, z))?;
        let (sector, count) = unpack(offset);
        self.sectors.free(sector, count);
        Ok(())
    }

    pub fn close(mut self) -> io::Result<()> {
        let size = self.file.metadata()?.len();
        let padded = size.div_ceil(SECTOR_BYTES as u64) * SECTOR_BYTES as u64;
        if size != padded {
            self.file.seek(SeekFrom::Start(padded - 1))?;
            self.file.write_all(&[0])?;
        }
        self.file.sync_all()
    }

    fn external_path(&self, x: i32, z: i32) -> PathBuf {
        self.external_dir.join(format!("c.{x}.{z}.mcc"))
    }

    fn write_at(&mut self, sector: usize, data: &[u8]) -> io::Result<()> {
        self.file
            .seek(SeekFrom::Start((sector * SECTOR_BYTES) as u64))?;
        self.file.write_all(data)
    }

    fn set_offset(&mut self, index: usize, offset: u32) -> io::Result<()> {
        self.offsets[index] = offset;
        self.timestamps[index] = now();
        self.write_header()
    }

    fn write_header(&mut self) -> io::Result<()> {
        let mut header = Vec::with_capacity(HEADER_BYTES);
        self.offsets
            .iter()
            .for_each(|offset| header.extend_from_slice(&offset.to_be_bytes()));
        self.timestamps
            .iter()
            .for_each(|timestamp| header.extend_from_slice(&timestamp.to_be_bytes()));
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)
    }
}

fn valid_version(id: u8) -> bool {
    id == CUSTOM_COMPRESSION || Compression::from_id(id).is_some()
}

fn decompress(version: u8, stream: &[u8]) -> Result<Vec<u8>, RegionError> {
    if version == CUSTOM_COMPRESSION {
        return Err(RegionError::CustomCompression(custom_compression_name(stream)?));
    }
    let compression =
        Compression::from_id(version).ok_or(RegionError::UnknownCompression(version))?;
    Ok(compression.decompress(stream)?)
}

fn custom_compression_name(stream: &[u8]) -> io::Result<String> {
    let length = stream
        .get(..2)
        .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]) as usize)
        .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
    let name = stream
        .get(2..2 + length)
        .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
    String::from_utf8(name.to_vec()).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn index(x: i32, z: i32) -> usize {
    ((x & 31) + (z & 31) * 32) as usize
}

fn pack(sector: usize, count: usize) -> u32 {
    ((sector as u32) << 8) | count as u32
}

fn unpack(offset: u32) -> (usize, usize) {
    (
        ((offset >> 8) & 0xFF_FFFF) as usize,
        (offset & 0xFF) as usize,
    )
}

fn now() -> u32 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    seconds as u32
}

fn read_up_to(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    Ok(filled)
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
