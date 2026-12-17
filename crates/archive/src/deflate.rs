use flate2::{Compress, Compression, FlushCompress, Status};
use std::io;

pub struct Deflater(Compress);

impl Deflater {
    pub fn new(level: u8) -> Self {
        Self(Compress::new(Compression::new(u32::from(level.min(9))), true))
    }

    pub fn append(&mut self, data: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
        let start = out.len();
        self.0.reset();
        out.reserve(zlib_rs::compress_bound(data.len()));
        loop {
            let consumed = self.0.total_in() as usize;
            match self.0.compress_vec(&data[consumed..], out, FlushCompress::Finish) {
                Ok(Status::StreamEnd) => return Ok(()),
                Ok(_) if out.capacity() == out.len() => out.reserve(4096),
                Ok(_) if self.0.total_in() as usize > consumed => {}
                result => {
                    out.truncate(start);
                    return Err(io::Error::other(format!("DEFLATE failed with {result:?}")));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Deflater;
    use std::io::Read;

    #[test]
    fn append_independent_zlib_records() {
        let mut random = 1u32;
        let bytes: Vec<u8> = (0..131_073).map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as u8
        }).collect();
        for level in 0..=12 {
            let mut encoder = Deflater::new(level);
            let mut out = vec![12, 42];
            for size in [0, 1, 8, 16, 65_535, 65_536, bytes.len(), 0] {
                let start = out.len();
                let input = &bytes[..size];
                encoder.append(input, &mut out).unwrap();
                let mut decoded = Vec::new();
                let mut reader = flate2::read::ZlibDecoder::new(&out[start..]);
                reader.read_to_end(&mut decoded).unwrap();
                assert_eq!(reader.total_in() as usize, out.len() - start);
                assert_eq!(decoded, input);
                assert_eq!(out[..2], [12, 42]);
            }
        }
    }
}
