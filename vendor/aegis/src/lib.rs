use std::fmt;
mod aes_soft;
use aes_soft::{AesBlock, AesBlock2, AesBlock4};
pub mod aegis128l;
pub mod aegis128x2;
pub mod aegis128x4;
pub mod aegis256;
pub mod aegis256x2;
pub mod aegis256x4;
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error {
    InvalidTag,

    OutputBufferTooSmall,

    MessageTooLong,
}

#[cfg(feature = "std")]
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidTag => write!(f, "Invalid tag"),
            Error::OutputBufferTooSmall => write!(f, "Output buffer too small"),
            Error::MessageTooLong => write!(f, "Message too long"),
        }
    }
}

impl std::error::Error for Error {}
