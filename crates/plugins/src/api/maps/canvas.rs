use super::*;
use crate::MapCursor;
use crate::vm::{
    Data,
    Value::{Int, Null},
};

fn offset(x: i32, y: i32) -> Option<usize> {
    ((0..128).contains(&x) && (0..128).contains(&y)).then(|| (x + y * 128) as usize)
}

impl Execution<'_> {
    pub(super) fn map_image_colors(&mut self, image: Value) -> Result<(usize, Vec<u8>)> {
        let w = self.field(image, "width").int()? as u32;
        let h = self.field(image, "height").int()? as u32;
        let rgba = self.image_pixels(image, w, h)?;
        self.charge(rgba.len() / 4)?;
        let mut previous = None;
        let mut matched = 0;
        let colors = rgba
            .pixels()
            .map(|p| {
                let [r, g, b, a] = p.0;
                if a < 128 {
                    return 0;
                }
                if previous != Some(p.0) {
                    matched = match_color([r.into(), g.into(), b.into()]) as u8;
                    previous = Some(p.0);
                }
                matched
            })
            .collect();
        Ok((w as usize, colors))
    }

    fn draw_map_text(&mut self, canvas: Value, args: &[Value]) -> Result<()> {
        let (start, mut y, font) = (arg(args, 0)?.int()?, arg(args, 1)?.int()?, arg(args, 2)?);
        let text = self.text(arg(args, 3)?)?.to_owned();
        let height = self.virtual_call(font, "getHeight", "()I", &[])?.int()?;
        let mut chars = text.chars();
        let mut x = start;
        let mut color = 44u8;
        while let Some(ch) = chars.next() {
            if ch == '\n' {
                x = start;
                y = y.saturating_add(height.saturating_add(1));
                continue;
            }
            if ch == '§' {
                let mut code = String::new();
                loop {
                    match chars.next() {
                        Some(';') => break,
                        Some(c) => code.push(c),
                        None => return Err(illegal("unterminated map color")),
                    }
                }
                color = code.parse::<i8>().map_err(|_| illegal("invalid map color"))? as u8;
                continue;
            }
            let sprite = self.font_char(font, ch)?;
            if sprite == Null {
                return Err(illegal("invalid map font character"));
            }
            let width = self.field(sprite, "width").int()?;
            let data = self.field(sprite, "data");
            let length = self.object(data)?.data.array_len()?;
            self.charge(length)?;
            for i in 0..length {
                if width <= 0 {
                    break;
                }
                if let Some(at) = offset(
                    x.saturating_add(i as i32 % width),
                    y.saturating_add(i as i32 / width),
                ) && self.object(data)?.data.array_get(i)?.truth()
                {
                    self.object_mut(canvas)?.data.array_set(at, Int(color.into()))?;
                }
            }
            x = x.saturating_add(width.saturating_add(1));
        }
        Ok(())
    }

    pub(super) fn canvas_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        if m.class == CURSOR {
            return self.cursor_api(m, this, args);
        }
        if m.class == CURSORS {
            return Ok(Some(match m.name {
                "<init>" => {
                    self.object_mut(this)?.data = Data::Values(Vec::new());
                    Null
                }
                "size" => Int(self.vm.heap.values(this)?.len() as i32),
                "getCursor" => arg(&self.vm.heap.values(this)?, first()?.int()? as usize)?,
                "removeCursor" => {
                    let cursor = first()?;
                    let list = self.vm.heap.values_mut(this)?;
                    let before = list.len();
                    list.retain(|v| *v != cursor);
                    (before != list.len()).into()
                }
                "addCursor" => {
                    let cursor = if args.len() == 1 {
                        first()?
                    } else {
                        let c = self.new_object(CURSOR)?;
                        self.init_cursor(c, args)?;
                        c
                    };
                    self.vm.heap.values_mut(this)?.push(cursor);
                    cursor
                }
                _ => return Ok(None),
            }));
        }
        let location = || Ok::<_, Fault>(offset(first()?.int()?, arg(args, 1)?.int()?));
        Ok(Some(match m.name {
            "getMapView" => self.field(this, "view"),
            "getCursors" => self.field(this, "cursors"),
            "setCursors" => {
                self.put(this, "cursors", first()?)?;
                Null
            }
            "setPixel" | "setPixelColor" => {
                if let Some(i) = location()? {
                    let input = arg(args, 2)?;
                    let color = if m.name == "setPixel" {
                        input
                    } else if input == Null {
                        Int(-1)
                    } else {
                        self.map_api(
                            Member::new(PALETTE, "matchColor", "(Ljava/awt/Color;)B"),
                            Null,
                            &[input],
                        )?
                        .ok_or_else(|| illegal("invalid color"))?
                    };
                    self.object_mut(this)?.data.array_set(i, color)?;
                }
                Null
            }
            "getPixel" | "getBasePixel" | "getPixelColor" | "getBasePixelColor" => {
                let source = if m.name.starts_with("getBase") {
                    self.field(this, "base")
                } else {
                    this
                };
                let color = if let Some(i) = location()? {
                    self.object(source)?.data.array_get(i)?
                } else {
                    Int(0)
                };
                if !m.name.ends_with("Color") {
                    color
                } else if color == Int(-1) {
                    Null
                } else {
                    self.map_api(
                        Member::new(PALETTE, "getColor", "(B)Ljava/awt/Color;"),
                        Null,
                        &[color],
                    )?
                    .unwrap_or(Null)
                }
            }
            "drawImage" => {
                let (x, y) = (first()?.int()?, arg(args, 1)?.int()?);
                let (width, colors) = self.map_image_colors(arg(args, 2)?)?;
                let Data::Bytes(buffer) = &mut self.object_mut(this)?.data else {
                    return Err(illegal("missing canvas"));
                };
                for (i, color) in colors.into_iter().enumerate() {
                    if color != 0
                        && let Some(at) = offset(
                            x.saturating_add((i % width) as i32),
                            y.saturating_add((i / width) as i32),
                        )
                    {
                        buffer[at] = color;
                    }
                }
                Null
            }
            "drawText" => {
                self.draw_map_text(this, args)?;
                Null
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn cursor_type(&mut self, id: u32) -> Result<Value> {
        let key = calcite_data::registry(DECORATIONS)
            .and_then(|r| r.name_of(id as usize))
            .or_else(|| {
                calcite_data::synchronized_entries(DECORATIONS)?
                    .get(id as usize)
                    .copied()
            })
            .ok_or_else(|| illegal("invalid map cursor type"))?;
        self.registry_entry(TYPE, key)
    }

    fn init_cursor(&mut self, c: Value, args: &[Value]) -> Result<()> {
        for (i, key) in ["X", "Y", "Direction"].iter().enumerate() {
            self.put(c, key, Int(arg(args, i)?.int()? as i8 as i32))?;
        }
        let ty = match args.get(3) {
            Some(Value::Ref(_)) => args[3],
            Some(Int(n)) => self.cursor_type(*n as u8 as u32)?,
            _ => self.cursor_type(0)?,
        };
        self.put(c, "Type", ty)?;
        self.put(c, "Visible", args.get(4).copied().unwrap_or(Int(1)))?;
        self.put(c, "Caption", args.get(5).copied().unwrap_or(Null))
    }

    fn cursor_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        Ok(Some(match m.name {
            "<init>" => {
                self.init_cursor(this, args)?;
                Null
            }
            "isVisible" => self.field(this, "Visible"),
            "getRawType" => Int(self.cursor_kind(self.field(this, "Type"))? as i8 as i32),
            "setRawType" => {
                let ty = self.cursor_type(arg(args, 0)?.int()? as u8 as u32)?;
                self.put(this, "Type", ty)?;
                Null
            }
            "getCaption" | "caption" if args.is_empty() => {
                let c = self.field(this, "Caption");
                if c == Null {
                    Null
                } else {
                    let msg = self.message(c)?;
                    if m.name == "caption" {
                        self.component(msg)?
                    } else {
                        self.string(msg.text())?
                    }
                }
            }
            "caption" => {
                self.put(this, "Caption", arg(args, 0)?)?;
                Null
            }
            name if name.starts_with("get") => self.field(this, &name[3..]),
            name if name.starts_with("set") => {
                self.put(this, &name[3..], arg(args, 0)?)?;
                Null
            }
            _ => return Ok(None),
        }))
    }

    pub(in crate::api) fn cursor_kind(&self, ty: Value) -> Result<u32> {
        let key = self.text(self.field(ty, "registryKey"))?;
        calcite_data::entry_id(DECORATIONS, key).ok_or_else(|| illegal("unknown map cursor"))
    }

    pub(super) fn wire_cursors(&mut self, cursors: &[Value]) -> Result<Vec<MapCursor>> {
        let mut result = Vec::new();
        for &c in cursors {
            if !self.field(c, "Visible").truth() {
                continue;
            }
            let caption = self.field(c, "Caption");
            result.push(MapCursor {
                kind: self.cursor_kind(self.field(c, "Type"))?,
                x: self.field(c, "X").int()? as i8,
                y: self.field(c, "Y").int()? as i8,
                rotation: self.field(c, "Direction").int()? as i8,
                name: if caption == Null {
                    None
                } else {
                    Some(self.message(caption)?)
                },
            });
        }
        Ok(result)
    }
}
