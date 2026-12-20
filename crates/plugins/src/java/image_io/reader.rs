use super::{
    Data, Execution, Fault, IMAGE, IN_STREAM, ImageFormat, Member, READER, Result, Value, arg, decode, gif,
    invalid,
};
use crate::java::xml::METADATA_NODE;
use Value::{Int, Null};

pub(super) const PARAM: &str = "javax/imageio/ImageReadParam";
pub(super) const METADATA: &str = "javax/imageio/metadata/IIOMetadata";
const IMAGE_TREE: &str = "javax_imageio_gif_image_1.0";
const STREAM_TREE: &str = "javax_imageio_gif_stream_1.0";
const DISPOSAL: [&str; 8] = [
    "none",
    "doNotDispose",
    "restoreToBackgroundColor",
    "restoreToPrevious",
    "undefinedDisposalMethod4",
    "undefinedDisposalMethod5",
    "undefinedDisposalMethod6",
    "undefinedDisposalMethod7",
];

pub(super) fn supported(format: &ImageFormat) -> bool {
    *format == ImageFormat::Gif || format.reading_enabled()
}

impl Execution<'_> {
    pub(super) fn image_input(&mut self, input: Value) -> Result<Vec<u8>> {
        match self.vm.heap.class(input)? {
            "java/io/File" => self.read_file(&self.file_path(input)?),
            "java/net/URL" => {
                let stream = self.virtual_call(input, "openStream", "()Ljava/io/InputStream;", &[])?;
                self.remaining_bytes(stream)
            }
            "[B" => Ok(self.bytes(input)?.to_vec()),
            _ => self.remaining_bytes(input),
        }
    }

    pub(super) fn image_readers(&mut self, input: Value) -> Result<Value> {
        let mut readers = Vec::new();
        if let Some(format) = image::guess_format(self.image_stream_bytes(input)?)
            .ok()
            .filter(supported)
        {
            let name = format.extensions_str()[0];
            readers.push(self.allocate(READER, Data::Text(name.to_owned()))?);
        }
        self.iterator_of(readers)
    }

    fn image_stream_bytes(&self, input: Value) -> Result<&[u8]> {
        if self.field(input, "closed").truth() {
            return Err(invalid("closed image input"));
        }
        let cursor = self.field(input, "cursor").int().unwrap_or_default() as usize;
        self.bytes(input)?
            .get(cursor..)
            .ok_or_else(|| invalid("invalid image stream position"))
    }

    fn set_reader_input(&mut self, reader: Value, input: Value) -> Result<()> {
        self.put(reader, "input", input)?;
        self.put(reader, "frames", Null)?;
        if input == Null {
            return Ok(());
        }
        let length = self.image_stream_bytes(input)?.len();
        self.charge(length / 8)?;
        let bytes = self.image_stream_bytes(input)?;
        let mut frames = Vec::new();
        if self.text(reader)?.eq_ignore_ascii_case("gif") {
            let animation = gif::decode_frames(bytes, false)?;
            self.put(reader, "width", Int(animation.width as i32))?;
            self.put(reader, "height", Int(animation.height as i32))?;
            for frame in animation.frames {
                let (width, height) = frame.image.dimensions();
                self.charge(frame.image.len() / 16)?;
                let image = self.allocate(IMAGE, Data::Bytes(frame.image.into_raw()))?;
                self.set_image_size(image, width, height, 2)?;
                self.put(image, "left", Int(frame.left.into()))?;
                self.put(image, "top", Int(frame.top.into()))?;
                self.put(image, "delay", Int(frame.delay.into()))?;
                self.put(image, "disposal", Int(frame.disposal.into()))?;
                self.put(
                    image,
                    "transparent",
                    frame.transparent.map_or(Null, |v| Int(v.into())),
                )?;
                self.put(image, "interlaced", frame.interlaced.into())?;
                frames.push(image);
            }
        } else {
            let image = decode(bytes)?.ok_or_else(|| invalid("unsupported image format"))?;
            let (width, height) = image.dimensions();
            self.charge(image.len() / 16)?;
            let image = self.allocate(IMAGE, Data::Bytes(image.into_raw()))?;
            self.set_image_size(image, width, height, 2)?;
            frames.push(image);
        }
        let list = self.list(frames)?;
        self.put(reader, "frames", list)
    }

    fn gif_node(&mut self, root: Value, name: &str, attributes: &[(&str, String)]) -> Result<()> {
        let node = self.xml_node(root, METADATA_NODE, name, None)?;
        let mut pairs = Vec::with_capacity(attributes.len());
        for (key, value) in attributes {
            pairs.push((self.string(*key)?, self.string(value)?));
        }
        let attrs = self.allocate("java/util/LinkedHashMap", Data::Map(pairs))?;
        self.put(node, "attributes", attrs)
    }

    fn gif_metadata(&mut self, source: Value, format: &str) -> Result<Value> {
        let metadata = self.allocate(METADATA, Data::Text(format.to_owned()))?;
        self.put(metadata, "source", source)?;
        Ok(metadata)
    }

    fn gif_tree(&mut self, metadata: Value, name: Value) -> Result<Value> {
        let format = self.text(metadata)?.to_owned();
        if self.text(name)? != format {
            return Err(Fault::new(
                "java/lang/IllegalArgumentException",
                "unsupported metadata format",
            ));
        }
        let source = self.field(metadata, "source");
        let root = self.xml_node(Null, METADATA_NODE, &format, None)?;
        let number = |key| self.field(source, key).int().map(|n| n.to_string());
        if format == STREAM_TREE {
            self.gif_node(
                root,
                "LogicalScreenDescriptor",
                &[
                    ("logicalScreenWidth", number("width")?),
                    ("logicalScreenHeight", number("height")?),
                ],
            )?;
        } else {
            self.gif_node(
                root,
                "ImageDescriptor",
                &[
                    ("imageLeftPosition", number("left")?),
                    ("imageTopPosition", number("top")?),
                    ("imageWidth", number("width")?),
                    ("imageHeight", number("height")?),
                    (
                        "interlaceFlag",
                        if self.field(source, "interlaced").truth() {
                            "TRUE"
                        } else {
                            "FALSE"
                        }
                        .into(),
                    ),
                ],
            )?;
            let transparent = self.field(source, "transparent");
            let disposal = DISPOSAL[self.field(source, "disposal").int()? as usize];
            self.gif_node(
                root,
                "GraphicControlExtension",
                &[
                    ("delayTime", self.field(source, "delay").int()?.to_string()),
                    ("disposalMethod", disposal.into()),
                    (
                        "transparentColorFlag",
                        if transparent == Null { "FALSE" } else { "TRUE" }.into(),
                    ),
                    (
                        "transparentColorIndex",
                        transparent.int().unwrap_or_default().to_string(),
                    ),
                ],
            )?;
        }
        Ok(root)
    }

    pub(super) fn image_reader_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        Ok(Some(match (m.class, m.name) {
            (METADATA, "getNativeMetadataFormatName") | (READER, "getFormatName") => {
                self.string(self.text(this)?.to_owned())?
            }
            (METADATA, "getAsTree") => self.gif_tree(this, first()?)?,
            ("java/awt/Point", "<init>") => {
                for (i, key) in ["x", "y"].into_iter().enumerate() {
                    self.put(this, key, args.get(i).copied().unwrap_or(Int(0)))?;
                }
                Null
            }
            (READER, "getDefaultReadParam") => self.new_object(PARAM)?,
            (PARAM, "setDestination" | "setDestinationOffset") => {
                self.put(this, &m.name[3..], first()?)?;
                Null
            }
            (PARAM, "getDestination" | "getDestinationOffset") => self.field(this, &m.name[3..]),
            (READER, "getInput") => self.field(this, "input"),
            (READER, "setInput" | "reset" | "dispose") => {
                self.set_reader_input(this, args.first().copied().unwrap_or(Null))?;
                Null
            }
            (READER, "getStreamMetadata") if self.text(this)?.eq_ignore_ascii_case("gif") => {
                self.gif_metadata(this, STREAM_TREE)?
            }
            (READER, "getStreamMetadata") => Null,
            (READER, "getNumImages" | "getImageMetadata" | "getWidth" | "getHeight" | "read") => {
                let list = self.field(this, "frames");
                if list == Null {
                    return Err(Fault::new("java/lang/IllegalStateException", "no image input"));
                }
                let frames = self.vm.heap.values(list)?;
                if m.name == "getNumImages" {
                    return Ok(Some(Int(frames.len() as i32)));
                }
                let frame = frames
                    .get(first()?.int()? as usize)
                    .copied()
                    .ok_or_else(|| Fault::new("java/lang/IndexOutOfBoundsException", "no image at index"))?;
                drop(frames);
                match m.name {
                    "getImageMetadata" if self.text(this)?.eq_ignore_ascii_case("gif") => {
                        self.gif_metadata(frame, IMAGE_TREE)?
                    }
                    "getImageMetadata" => Null,
                    "getWidth" => self.field(frame, "width"),
                    "getHeight" => self.field(frame, "height"),
                    _ if let Some(&param) = args.get(1)
                        && self.field(param, "Destination") != Null =>
                    {
                        let dest = self.field(param, "Destination");
                        let offset = self.field(param, "DestinationOffset");
                        let x = self.field(offset, "x").int().unwrap_or_default();
                        let y = self.field(offset, "y").int().unwrap_or_default();
                        let graphics = self.new_object(super::GRAPHICS)?;
                        self.put(graphics, "image", dest)?;
                        let src = self.named("java/awt/AlphaComposite", "Src")?;
                        self.put(graphics, "composite", src)?;
                        self.draw_buffered(graphics, &[frame, Int(x), Int(y), Null])?;
                        dest
                    }
                    _ => self.copy_object(frame, IMAGE)?,
                }
            }
            (IN_STREAM, "length") => Value::Long(self.bytes(this)?.len() as i64),
            (IN_STREAM, "getStreamPosition") => {
                Value::Long(self.field(this, "cursor").int().unwrap_or_default().into())
            }
            (IN_STREAM, "seek") => {
                let offset = first()?.long()?;
                if !(0..=i64::from(i32::MAX)).contains(&offset) {
                    return Err(invalid("invalid image stream position"));
                }
                self.put(this, "cursor", Int(offset as i32))?;
                Null
            }
            (IN_STREAM, _) => {
                return self.io(
                    Member::new("java/io/InputStream", m.name, m.descriptor),
                    this,
                    args,
                );
            }
            _ => return Ok(None),
        }))
    }
}
