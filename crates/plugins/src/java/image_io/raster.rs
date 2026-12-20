use super::{Data, Execution, GRAPHICS, IMAGE, Member, Result, RgbaImage, Value, arg, bounds, pixels};
use Value::{Int, Null};

const RASTER: &str = "java/awt/image/Raster";
const WRITABLE: &str = "java/awt/image/WritableRaster";
const BUFFER: &str = "java/awt/image/DataBuffer";
const INTS: &str = "java/awt/image/DataBufferInt";

pub(super) fn native(name: &str) -> bool {
    matches!(name, RASTER | WRITABLE | BUFFER | INTS)
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!((name, target), (WRITABLE, RASTER) | (INTS, BUFFER))
}

pub(super) fn area_average(source: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    fn coverage(at: u32, source: u32, target: u32) -> impl Iterator<Item = (u32, u64)> {
        let start = at * source;
        let end = start + source;
        (start / target..end.div_ceil(target)).map(move |i| {
            let length = end.min((i + 1) * target) - start.max(i * target);
            (i, u64::from(length))
        })
    }
    let (sw, sh) = source.dimensions();
    let area = u64::from(sw * sh);
    RgbaImage::from_fn(width, height, |x, y| {
        let mut alpha = 0;
        let mut rgb = [0; 3];
        for (row, dy) in coverage(y, sh, height) {
            for (col, dx) in coverage(x, sw, width) {
                let pixel = source.get_pixel(col, row);
                let weight = dx * dy * u64::from(pixel[3]);
                alpha += weight;
                for (total, &channel) in rgb.iter_mut().zip(&pixel.0) {
                    *total += weight * u64::from(channel);
                }
            }
        }
        if alpha == 0 {
            return image::Rgba([0; 4]);
        }
        let [r, g, b] = rgb.map(|sum| ((sum + alpha / 2) / alpha) as u8);
        image::Rgba([r, g, b, ((alpha + area / 2) / area) as u8])
    })
}

fn argb(pixel: &[u8]) -> i32 {
    i32::from_be_bytes([pixel[3], pixel[0], pixel[1], pixel[2]])
}

impl Execution<'_> {
    fn raster(&mut self, image: Value) -> Result<Value> {
        let existing = self.field(image, "writableRaster");
        if existing != Null {
            return Ok(existing);
        }
        let (root, start, _) = self.image_layout(image)?;
        let raster = self.new_object(WRITABLE)?;
        self.put(raster, "raster", root)?;
        self.put(raster, "offset", Int(start as i32))?;
        for key in ["width", "height", "imageType"] {
            self.put(raster, key, self.field(image, key))?;
        }
        self.put(image, "writableRaster", raster)?;
        Ok(raster)
    }

    fn int_data(&mut self, root: Value) -> Result<Value> {
        let array = self.field(root, "argb");
        if array != Null {
            return Ok(array);
        }
        let count = self.bytes(root)?.len() / 4;
        let array = self.array("[I", &[Int(count as i32)])?;
        let Data::Bytes(bytes) = std::mem::replace(&mut self.object_mut(root)?.data, Data::Empty) else {
            return Err(bounds());
        };
        let target = &mut self.object_mut(array)?.data;
        for (index, pixel) in bytes.chunks_exact(4).enumerate() {
            target.array_set(index, Int(argb(pixel)))?;
        }
        self.put(root, "argb", array)?;
        Ok(array)
    }

    pub(super) fn write_pixels(&mut self, target: Value, image: &RgbaImage) -> Result<()> {
        let (root, start, stride) = self.image_layout(target)?;
        let array = self.field(root, "argb");
        let width = image.width() as usize;
        if start % stride + width > stride {
            return Err(bounds());
        }
        let target = &mut self.object_mut(if array == Null { root } else { array })?.data;
        for (row, data) in image.as_raw().chunks_exact(width * 4).enumerate() {
            let offset = start + row * stride;
            if let Data::Bytes(bytes) = target {
                bytes
                    .get_mut(offset * 4..offset * 4 + data.len())
                    .ok_or_else(bounds)?
                    .copy_from_slice(data);
            } else {
                for (column, pixel) in data.chunks_exact(4).enumerate() {
                    target.array_set(offset + column, Int(argb(pixel)))?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn fill_rect(
        &mut self,
        image: Value,
        [x, y, w, h]: [i32; 4],
        color: i32,
        blend: bool,
    ) -> Result<()> {
        use image::{Pixel, Rgba};
        let right = x.saturating_add(w).min(self.field(image, "width").int()?);
        let bottom = y.saturating_add(h).min(self.field(image, "height").int()?);
        let (x, y) = (x.max(0), y.max(0));
        if right <= x || bottom <= y {
            return Ok(());
        }
        self.charge(((right - x) * (bottom - y)) as usize)?;
        let [a, r, g, b] = color.to_be_bytes();
        let src = Rgba([r, g, b, a]);
        for row in y..bottom {
            for col in x..right {
                let value = if blend {
                    let [a, r, g, b] = self.pixel(image, col, row, None)?.to_be_bytes();
                    let mut dest = Rgba([r, g, b, a]);
                    dest.blend(&src);
                    argb(&dest.0)
                } else {
                    color
                };
                self.pixel(image, col, row, Some(value))?;
            }
        }
        Ok(())
    }

    pub(super) fn raster_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        Ok(Some(match (m.class, m.name) {
            (IMAGE, "getRaster") => self.raster(this)?,
            (IMAGE, "copyData") => {
                let width = self.field(this, "width").int()? as u32;
                let height = self.field(this, "height").int()? as u32;
                self.charge(pixels(width, height)?)?;
                let image = self.image_pixels(this, width, height)?;
                let raster = first()?;
                if raster == Null {
                    let raster = self.allocate(WRITABLE, Data::Bytes(image.into_raw()))?;
                    self.set_image_size(raster, width, height, self.field(this, "imageType").int()?)?;
                    raster
                } else {
                    self.write_pixels(raster, &image)?;
                    raster
                }
            }
            (IMAGE, "<init>") if m.descriptor.starts_with("(Ljava/awt/image/ColorModel;") => {
                let raster = arg(args, 1)?;
                let (root, start, _) = self.image_layout(raster)?;
                self.put(this, "raster", root)?;
                self.put(this, "offset", Int(start as i32))?;
                self.put(this, "writableRaster", raster)?;
                self.put(this, "colorModel", first()?)?;
                self.put(this, "imageType", self.field(first()?, "imageType"))?;
                for key in ["width", "height"] {
                    self.put(this, key, self.field(raster, key))?;
                }
                Null
            }
            (RASTER | WRITABLE, "getDataBuffer") => {
                let (root, _, _) = self.image_layout(this)?;
                let buffer = self.field(root, "dataBuffer");
                if buffer != Null {
                    return Ok(Some(buffer));
                }
                let buffer = self.new_object(INTS)?;
                self.put(buffer, "image", root)?;
                self.put(root, "dataBuffer", buffer)?;
                buffer
            }
            (INTS | BUFFER, "getData" | "getSize" | "getElem" | "setElem") => {
                let array = self.int_data(self.field(this, "image"))?;
                match m.name {
                    "getData" => array,
                    "getSize" => Int(self.object(array)?.data.array_len()? as i32),
                    "getElem" => self.object(array)?.data.array_get(first()?.int()? as usize)?,
                    _ => {
                        self.object_mut(array)?
                            .data
                            .array_set(first()?.int()? as usize, arg(args, 1)?)?;
                        Null
                    }
                }
            }
            (GRAPHICS | "java/awt/Graphics", "setBackground" | "setColor") => {
                let key = if m.name == "setColor" {
                    "color"
                } else {
                    "background"
                };
                if first()? != Null {
                    self.put(this, key, self.field(first()?, "value"))?;
                }
                Null
            }
            (GRAPHICS | "java/awt/Graphics", "clearRect" | "fillRect") => {
                let target = self.field(this, "image");
                let (color, blend) = if m.name == "clearRect" {
                    (self.field(this, "background").int().unwrap_or(-16777216), false)
                } else {
                    let color = self.field(this, "color").int().unwrap_or(-1);
                    match self.text(self.field(this, "composite")).unwrap_or_default() {
                        "Clear" => (0, false),
                        "Src" => (color, false),
                        _ => (color, color.to_be_bytes()[0] != 255),
                    }
                };
                let int = |i| arg(args, i)?.int();
                self.fill_rect(target, [int(0)?, int(1)?, int(2)?, int(3)?], color, blend)?;
                Null
            }
            _ => return Ok(None),
        }))
    }
}
