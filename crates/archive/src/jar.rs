use std::fs::File;
use std::io;

use crate::{GameJar, Stored};

use crate::zip::inflate_limited;

pub struct Jar {
    file: File,
}

impl Jar {
    pub fn new(file: File) -> Jar {
        Jar { file }
    }

    pub fn read_limited(&self, stored: Stored, limit: usize) -> io::Result<Vec<u8>> {
        let size = stored.length as usize;
        if size > limit {
            return Err(io::Error::other("jar entry exceeds size limit"));
        }
        let mut data = vec![0; size];
        read_at(&self.file, &mut data, stored.offset)?;
        if stored.deflated { inflate_limited(&data, limit) } else { Ok(data) }
    }
}

impl GameJar for Jar {
    fn read(&self, stored: Stored) -> io::Result<Vec<u8>> {
        self.read_limited(stored, usize::MAX)
    }
}

#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buffer, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<()> {
    let mut done = 0;
    while done < buffer.len() {
        let read = std::os::windows::fs::FileExt::seek_read(file, &mut buffer[done..], offset + done as u64)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        done += read;
    }
    Ok(())
}
