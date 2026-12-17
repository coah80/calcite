use std::path::{Path, PathBuf};
use std::sync::Arc;

use turso_core::io::FileId;
use turso_core::{Clock, File, IO, LimboError, MonotonicInstant, OpenFlags, PlatformIO, Result, WallClockInstant};

pub struct Storage {
    database: PathBuf,
    io: PlatformIO,
}

fn denied() -> LimboError {
    LimboError::InvalidArgument("path outside plugin database".into())
}

impl Storage {
    pub fn new(path: &Path) -> Result<Self> {
        if !path.is_absolute() || path.file_name().is_none() {
            return Err(denied());
        }
        let storage = Self { database: path.to_path_buf(), io: PlatformIO::new()? };
        storage.permit(path.to_str().ok_or_else(denied)?)?;
        Ok(storage)
    }

    fn permit(&self, path: &str) -> Result<()> {
        let suffix = path.strip_prefix(self.database.to_str().ok_or_else(denied)?).ok_or_else(denied)?;
        if !matches!(suffix, "" | "-wal" | "-shm" | "-journal") {
            return Err(denied());
        }
        let path = Path::new(path);
        if path.parent() != self.database.parent() {
            return Err(denied());
        }
        let mut current = PathBuf::new();
        for component in path.components() {
            if matches!(component, std::path::Component::ParentDir) {
                return Err(denied());
            }
            current.push(component);
            match current.symlink_metadata() {
                Ok(meta) if meta.is_symlink() || if current == path { !meta.is_file() } else { !meta.is_dir() } => {
                    return Err(denied());
                }
                Ok(_) => {}
                Err(err) if current == path && err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(turso_core::io_error(err, "plugin database path")),
            }
        }
        Ok(())
    }
}

impl Clock for Storage {
    fn current_time_monotonic(&self) -> MonotonicInstant {
        self.io.current_time_monotonic()
    }

    fn current_time_wall_clock(&self) -> WallClockInstant {
        self.io.current_time_wall_clock()
    }
}

impl IO for Storage {
    fn open_file(&self, path: &str, flags: OpenFlags, direct: bool) -> Result<Arc<dyn File>> {
        self.permit(path)?;
        self.io.open_file(path, flags, direct)
    }

    fn remove_file(&self, path: &str) -> Result<()> {
        self.permit(path)?;
        if self.database == Path::new(path) {
            return Err(denied());
        }
        self.io.remove_file(path)
    }

    fn file_id(&self, path: &str) -> Result<FileId> {
        self.permit(path)?;
        self.io.file_id(path)
    }
}
