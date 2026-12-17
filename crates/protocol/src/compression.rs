use flate2::{Decompress, FlushDecompress};
use calcite_archive::Deflater;

use crate::reader::{DecodeError, Reader};
use crate::writer::write_varint;

pub const MAX_UNCOMPRESSED: usize = 8_388_608;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompressionError {
    PacketTooBig { size: usize },
    Decode(DecodeError),
    BelowThreshold { size: i32, threshold: usize },
    AboveMaximum { size: i32 },
    Corrupt(Option<String>),
    LengthMismatch { actual: usize, declared: usize },
}

impl CompressionError {
    pub fn java_message(&self) -> String {
        const DECODER: &str = "io.netty.handler.codec.DecoderException";
        match self {
            CompressionError::PacketTooBig { size } => format!(
                "io.netty.handler.codec.EncoderException: java.lang.IllegalArgumentException: Packet too big (is {size}, should be less than {MAX_UNCOMPRESSED})"
            ),
            CompressionError::Decode(DecodeError::VarIntTooBig) => {
                format!("{DECODER}: java.lang.RuntimeException: VarInt too big")
            }
            CompressionError::Decode(_) => {
                format!("{DECODER}: java.lang.IndexOutOfBoundsException")
            }
            CompressionError::BelowThreshold { size, threshold } => format!(
                "{DECODER}: Badly compressed packet - size of {size} is below server threshold of {threshold}"
            ),
            CompressionError::AboveMaximum { size } => format!(
                "{DECODER}: Badly compressed packet - size of {size} is larger than protocol maximum of {MAX_UNCOMPRESSED}"
            ),
            CompressionError::Corrupt(None) => {
                format!("{DECODER}: java.util.zip.DataFormatException")
            }
            CompressionError::Corrupt(Some(message)) => {
                format!("{DECODER}: java.util.zip.DataFormatException: {message}")
            }
            CompressionError::LengthMismatch { actual, declared } => format!(
                "{DECODER}: Badly compressed packet - actual length of uncompressed payload {actual} is does not match declared size {declared}"
            ),
        }
    }
}

pub struct Compressor {
    compress: Deflater,
}

impl Default for Compressor {
    fn default() -> Compressor {
        Compressor {
            compress: Deflater::new(1),
        }
    }
}

impl Compressor {
    pub fn encode(
        &mut self,
        packet: &[u8],
        threshold: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), CompressionError> {
        if packet.len() > MAX_UNCOMPRESSED {
            return Err(CompressionError::PacketTooBig { size: packet.len() });
        }
        if packet.len() < threshold {
            write_varint(out, 0);
            out.extend_from_slice(packet);
            return Ok(());
        }
        write_varint(out, packet.len() as i32);
        self.compress.append(packet, out)
            .map_err(|error| CompressionError::Corrupt(Some(error.to_string())))
    }
}

pub struct Decompressor {
    decompress: Decompress,
}

impl Default for Decompressor {
    fn default() -> Decompressor {
        Decompressor {
            decompress: Decompress::new(true),
        }
    }
}

impl Decompressor {
    pub fn decode(
        &mut self,
        body: &[u8],
        threshold: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), CompressionError> {
        let mut reader = Reader::new(body);
        let size = reader.varint().map_err(CompressionError::Decode)?;
        let payload = &body[body.len() - reader.remaining()..];
        if size == 0 {
            out.extend_from_slice(payload);
            return Ok(());
        }
        if i64::from(size) < threshold as i64 {
            return Err(CompressionError::BelowThreshold { size, threshold });
        }
        if size as usize > MAX_UNCOMPRESSED {
            return Err(CompressionError::AboveMaximum { size });
        }
        let declared = size as usize;
        let start = out.len();
        out.resize(start + declared, 0);
        self.decompress.reset(true);
        let result =
            self.decompress
                .decompress(payload, &mut out[start..], FlushDecompress::Finish);
        let actual = self.decompress.total_out() as usize;
        out.truncate(start + actual);
        result.map_err(|error| CompressionError::Corrupt(error.message().map(str::to_owned)))?;
        if actual != declared {
            return Err(CompressionError::LengthMismatch { actual, declared });
        }
        Ok(())
    }
}
