mod deflate;
mod jar;

pub use deflate::Deflater;
pub mod zip;

use std::io;

pub use jar::Jar;

#[derive(Clone, Copy, Debug)]
pub struct Stored {
    pub offset: u64,
    pub length: u32,
    pub deflated: bool,
}

pub trait GameJar: Send + Sync {
    fn read(&self, stored: Stored) -> io::Result<Vec<u8>>;
}
