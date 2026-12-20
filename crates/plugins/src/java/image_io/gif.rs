use super::{MAX_PIXELS, Result, RgbaImage, invalid, pixels};

pub(super) struct Animation {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Frame>,
}

pub(super) struct Frame {
    pub image: RgbaImage,
    pub left: u16,
    pub top: u16,
    pub delay: u16,
    pub disposal: u8,
    pub transparent: Option<u8>,
    pub interlaced: bool,
}

struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let (data, rest) = self
            .0
            .split_at_checked(size)
            .ok_or_else(|| invalid("truncated GIF"))?;
        self.0 = rest;
        Ok(data)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn word(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn palette(&mut self, flags: u8) -> Result<&'a [u8]> {
        self.take(if flags & 128 != 0 { 6 << (flags & 7) } else { 0 })
    }

    fn blocks(&mut self, mut output: Option<&mut Vec<u8>>) -> Result<()> {
        loop {
            let size = self.byte()?;
            if size == 0 {
                return Ok(());
            }
            let bytes = self.take(usize::from(size))?;
            if let Some(ref mut output) = output {
                output.extend_from_slice(bytes);
            }
        }
    }
}

fn indices(bytes: &[u8], size: u8, count: usize) -> Result<Vec<u8>> {
    if !(2..=8).contains(&size) {
        return Err(invalid("invalid GIF code size"));
    }
    let clear = 1usize << size;
    let stop = clear + 1;
    let mut next = stop + 1;
    let mut width = size + 1;
    let mut dictionary = [(0u32, 0u16); 4096];
    let mut output: Vec<u8> = Vec::with_capacity(count);
    let mut last = None;
    let (mut bits, mut pending) = (0u32, 0u8);
    let mut input = bytes.iter();
    loop {
        while pending < width {
            let byte = input.next().ok_or_else(|| invalid("missing GIF end code"))?;
            bits |= u32::from(*byte) << pending;
            pending += 8;
        }
        let code = (bits as usize) & ((1 << width) - 1);
        bits >>= width;
        pending -= width;
        if code == clear {
            next = stop + 1;
            width = size + 1;
            last = None;
            continue;
        }
        if code == stop {
            break;
        }
        let start = output.len();
        if start >= count {
            return Err(invalid("too many GIF pixels"));
        }
        if code < clear {
            output.push(code as u8);
        } else if code < next {
            let (at, length) = dictionary[code];
            let at = at as usize;
            let end = at + usize::from(length);
            if end > start || start + usize::from(length) > count {
                return Err(invalid("invalid GIF dictionary entry"));
            }
            output.extend_from_within(at..end);
        } else if code == next
            && let Some(at) = last
        {
            if start + (start - at) + 1 > count {
                return Err(invalid("too many GIF pixels"));
            }
            output.extend_from_within(at..start);
            output.push(output[at]);
        } else {
            return Err(invalid("invalid GIF code"));
        }
        if next < dictionary.len()
            && let Some(at) = last
        {
            dictionary[next] = (at as u32, (start - at + 1) as u16);
            next += 1;
            if width < 12 && next == 1 << width {
                width += 1;
            }
        }
        last = Some(start);
    }
    if output.len() != count {
        return Err(invalid("incomplete GIF image"));
    }
    Ok(output)
}

pub(super) fn decode_frames(data: &[u8], first_only: bool) -> Result<Animation> {
    let mut input = Input(data);
    if !matches!(input.take(6)?, b"GIF87a" | b"GIF89a") {
        return Err(invalid("invalid GIF signature"));
    }
    let width = u32::from(input.word()?);
    let height = u32::from(input.word()?);
    pixels(width, height)?;
    let flags = input.byte()?;
    input.take(2)?;
    let global = input.palette(flags)?;
    let mut frames = Vec::new();
    let mut compressed = Vec::new();
    let mut control = None;
    let mut total = 0;
    loop {
        match input.byte()? {
            0x3b => break,
            0x21 => {
                let extension = input.byte()?;
                if extension == 0xf9 {
                    if input.byte()? != 4 {
                        return Err(invalid("invalid GIF control extension"));
                    }
                    let flags = input.byte()?;
                    let delay = input.word()?;
                    let transparent = input.byte()?;
                    if input.byte()? != 0 {
                        return Err(invalid("unterminated GIF control extension"));
                    }
                    control = Some((delay, (flags >> 2) & 7, (flags & 1 != 0).then_some(transparent)));
                } else {
                    input.blocks(None)?;
                    if extension == 1 {
                        control = None;
                    }
                }
            }
            0x2c => {
                let (left, top) = (input.word()?, input.word()?);
                let (w, h) = (u32::from(input.word()?), u32::from(input.word()?));
                let count = pixels(w, h)?;
                total += count;
                if total > 2 * MAX_PIXELS || frames.len() >= 4096 {
                    return Err(invalid("GIF animation exceeds image limits"));
                }
                let flags = input.byte()?;
                let interlaced = flags & 64 != 0;
                let local = input.palette(flags)?;
                let palette = if local.is_empty() { global } else { local };
                let size = input.byte()?;
                compressed.clear();
                input.blocks(Some(&mut compressed))?;
                let indices = indices(&compressed, size, count)?;
                let (delay, disposal, transparent) = control.take().unwrap_or_default();
                let mut image = RgbaImage::new(w, h);
                let passes: &[(u32, usize)] = if interlaced {
                    &[(0, 8), (4, 8), (2, 4), (1, 2)]
                } else {
                    &[(0, 1)]
                };
                let rows = passes.iter().flat_map(|&(start, step)| (start..h).step_by(step));
                for (y, row) in rows.zip(indices.chunks_exact(w as usize)) {
                    for (x, &index) in row.iter().enumerate() {
                        if Some(index) == transparent {
                            continue;
                        }
                        let at = usize::from(index) * 3;
                        let rgb = palette
                            .get(at..at + 3)
                            .ok_or_else(|| invalid("missing GIF palette entry"))?;
                        image.put_pixel(x as u32, y, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
                    }
                }
                frames.push(Frame {
                    image,
                    left,
                    top,
                    delay,
                    disposal,
                    transparent,
                    interlaced,
                });
                if first_only {
                    break;
                }
            }
            _ => return Err(invalid("unknown GIF block")),
        }
    }
    if frames.is_empty() {
        return Err(invalid("no GIF images"));
    }
    Ok(Animation {
        width,
        height,
        frames,
    })
}
