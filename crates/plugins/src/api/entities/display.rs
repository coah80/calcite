use super::BRIGHTNESS;
use crate::api::location::illegal;
use crate::java::arg;
use crate::java::vectors::{QUATERNION, VECTOR};
use crate::message::message_tag;
use crate::vm::{Execution, Member, Result, Value};
use crate::{Item, Message};
use calcite_nbt::{Compound, Tag};

pub(in crate::api) const TRANSFORMATION: &str = "org/bukkit/util/Transformation";
const TEXT: &str = "org/bukkit/craftbukkit/entity/CraftTextDisplay";
const ITEM: &str = "org/bukkit/craftbukkit/entity/CraftItemDisplay";
const BLOCK: &str = "org/bukkit/craftbukkit/entity/CraftBlockDisplay";
const BILLBOARD: &str = "org/bukkit/entity/Display$Billboard";
const ALIGNMENT: &str = "org/bukkit/entity/TextDisplay$TextAlignment";
const ITEM_TRANSFORM: &str = "org/bukkit/entity/ItemDisplay$ItemDisplayTransform";
const START: &str = "start_interpolation";
const NO_COLOR: i32 = -1;
const MAX_TELEPORT_DURATION: i32 = 59;
const PARTS: [(&str, &str, &str, [f32; 4]); 4] = [
    ("translation", "translation", VECTOR, [0., 0., 0., 0.]),
    (
        "leftRotation",
        "left_rotation",
        QUATERNION,
        [0., 0., 0., 1.],
    ),
    ("scale", "scale", VECTOR, [1., 1., 1., 0.]),
    (
        "rightRotation",
        "right_rotation",
        QUATERNION,
        [0., 0., 0., 1.],
    ),
];
const FLOATS: [(&str, &str, f32); 5] = [
    ("ViewRange", "view_range", 1.),
    ("ShadowRadius", "shadow_radius", 0.),
    ("ShadowStrength", "shadow_strength", 1.),
    ("DisplayWidth", "width", 0.),
    ("DisplayHeight", "height", 0.),
];
const INTS: [(&str, &str, i32); 3] = [
    ("InterpolationDuration", "interpolation_duration", 0),
    ("TeleportDuration", "teleport_duration", 0),
    ("LineWidth", "line_width", 200),
];
const FLAGS: [(&str, &str); 3] = [
    ("Shadowed", "shadow"),
    ("SeeThrough", "see_through"),
    ("DefaultBackground", "default_background"),
];

fn width(class: &str) -> usize {
    if class == QUATERNION { 4 } else { 3 }
}

fn constant(key: &str) -> String {
    key.to_ascii_uppercase()
}

fn key(constant: &str) -> String {
    constant.to_ascii_lowercase()
}

fn brightness_tag(block: i32, sky: i32) -> Tag {
    let mut tag = Compound::new();
    tag.insert("block".into(), Tag::Int(block));
    tag.insert("sky".into(), Tag::Int(sky));
    Tag::Compound(tag)
}

fn transformation_tag(parts: &[[f32; 4]; 4]) -> Tag {
    let mut tag = Compound::new();
    for ((_, key, class, _), part) in PARTS.iter().zip(parts) {
        tag.insert(
            (*key).into(),
            Tag::List(
                part[..width(class)]
                    .iter()
                    .map(|&value| Tag::from_float(value))
                    .collect(),
            ),
        );
    }
    Tag::Compound(tag)
}

fn transformation_parts(tag: Option<&Compound>) -> [[f32; 4]; 4] {
    PARTS.map(|(_, key, class, default)| {
        let Some(values) = tag
            .and_then(|tag| tag.list(key))
            .filter(|values| values.len() == width(class))
        else {
            return default;
        };
        let mut part = default;
        for (slot, value) in part.iter_mut().zip(values) {
            *slot = value.float_value().unwrap_or(0.);
        }
        part
    })
}

fn axis_angle([angle, x, y, z]: [f32; 4]) -> [f32; 4] {
    let (sin, cos) = (angle * 0.5).sin_cos();
    [x * sin, y * sin, z * sin, cos]
}

fn block_text(tag: Option<&Compound>) -> String {
    let Some(tag) = tag else {
        return "minecraft:air".into();
    };
    let name = tag.string("Name").unwrap_or("minecraft:air");
    let properties = tag
        .compound("Properties")
        .map(|properties| {
            properties
                .keys()
                .filter_map(|key| Some(format!("{key}={}", properties.string(key)?)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if properties.is_empty() {
        name.into()
    } else {
        format!("{name}[{}]", properties.join(","))
    }
}

fn required(value: Value, what: &str) -> Result<Value> {
    if value == Value::Null {
        Err(illegal(format!("{what} cannot be null")))
    } else {
        Ok(value)
    }
}

impl Execution<'_> {
    fn joml_parts(&self, value: Value, class: &str) -> Result<[f32; 4]> {
        let mut parts = [0.; 4];
        for (part, axis) in parts
            .iter_mut()
            .zip(["x", "y", "z", "w"])
            .take(width(class))
        {
            *part = self.field(value, axis).number()? as f32;
        }
        Ok(parts)
    }

    fn rotation_parts(&self, value: Value) -> Result<[f32; 4]> {
        if self.vm.heap.class(value)?.starts_with(QUATERNION) {
            return self.joml_parts(value, QUATERNION);
        }
        let mut parts = [0.; 4];
        for (part, name) in parts.iter_mut().zip(["angle", "x", "y", "z"]) {
            *part = self.field(value, name).number()? as f32;
        }
        Ok(axis_angle(parts))
    }

    fn bukkit_transformation(&mut self, parts: &[[f32; 4]; 4]) -> Result<Value> {
        let transformation = self.new_object(TRANSFORMATION)?;
        for ((field, _, class, _), part) in PARTS.into_iter().zip(parts) {
            let value = self.joml(class, part.map(f64::from))?;
            self.put(transformation, field, value)?;
        }
        Ok(transformation)
    }

    fn transformation_of(&self, transformation: Value) -> Result<[[f32; 4]; 4]> {
        let mut parts = [[0.; 4]; 4];
        for ((field, _, class, _), part) in PARTS.into_iter().zip(parts.iter_mut()) {
            *part = self.joml_parts(required(self.field(transformation, field), field)?, class)?;
        }
        Ok(parts)
    }

    fn bukkit_transformation_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        Ok(Some(match m.name {
            "<init>" if args.len() == 4 => {
                for (index, (field, _, class, _)) in PARTS.into_iter().enumerate() {
                    let part = required(args[index], field)?;
                    let copy = if class == QUATERNION {
                        self.rotation_parts(part)?
                    } else {
                        self.joml_parts(part, class)?
                    };
                    let value = self.joml(class, copy.map(f64::from))?;
                    self.put(this, field, value)?;
                }
                Value::Null
            }
            "getTranslation" => self.field(this, "translation"),
            "getLeftRotation" => self.field(this, "leftRotation"),
            "getScale" => self.field(this, "scale"),
            "getRightRotation" => self.field(this, "rightRotation"),
            "equals" => {
                let other = arg(args, 0)?;
                if other == this {
                    return Ok(Some(true.into()));
                }
                if other == Value::Null || self.vm.heap.class(other)? != TRANSFORMATION {
                    return Ok(Some(false.into()));
                }
                let mut same = true;
                for (field, ..) in PARTS {
                    same &= self
                        .virtual_call(
                            self.field(this, field),
                            "equals",
                            "(Ljava/lang/Object;)Z",
                            &[self.field(other, field)],
                        )?
                        .truth();
                }
                same.into()
            }
            "hashCode" => {
                let mut hash = 5i32;
                for (field, ..) in PARTS {
                    let part = self
                        .virtual_call(self.field(this, field), "hashCode", "()I", &[])?
                        .int()?;
                    hash = hash.wrapping_mul(11).wrapping_add(part);
                }
                Value::Int(hash)
            }
            "toString" => {
                let mut text = String::from("Transformation{");
                for (index, (field, ..)) in PARTS.into_iter().enumerate() {
                    let part = self.virtual_call(
                        self.field(this, field),
                        "toString",
                        "()Ljava/lang/String;",
                        &[],
                    )?;
                    if index > 0 {
                        text.push_str(", ");
                    }
                    text.push_str(field);
                    text.push('=');
                    text.push_str(self.text(part)?);
                }
                text.push('}');
                self.string(text)?
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn display_entity_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let kind = match self.vm.heap.class(this) {
            Ok(TRANSFORMATION) => return self.bukkit_transformation_api(m, this, args),
            Ok(TEXT) => TEXT,
            Ok(ITEM) => ITEM,
            Ok(BLOCK) => BLOCK,
            _ => return Ok(None),
        };
        let set = args.len() == 1;
        let first = || arg(args, 0);
        let property = m
            .name
            .strip_prefix(if set { "set" } else { "get" })
            .or_else(|| m.name.strip_prefix("is").filter(|_| !set))
            .unwrap_or(m.name);
        let id = self.id(this)?;
        if let Some(&(_, key, default)) = FLOATS.iter().find(|entry| entry.0 == property) {
            if set {
                return self
                    .set_entity_tag(id, key, Tag::from_float(first()?.float()?))
                    .map(Some);
            }
            return Ok(Some(Value::Float(
                self.entity_tags(id)?.float(key).unwrap_or(default),
            )));
        }
        if let Some(&(_, key, default)) = INTS
            .iter()
            .find(|entry| entry.0 == property && (kind == TEXT || entry.0 != "LineWidth"))
        {
            if !set {
                return Ok(Some(Value::Int(
                    self.entity_tags(id)?.int(key).unwrap_or(default),
                )));
            }
            let value = first()?.int()?;
            if property == "TeleportDuration" && !(0..=MAX_TELEPORT_DURATION).contains(&value) {
                return Err(illegal(format!(
                    "duration ({value}) cannot be lower than 0 or higher than {MAX_TELEPORT_DURATION}"
                )));
            }
            return self.set_entity_tag(id, key, Tag::Int(value)).map(Some);
        }
        if kind == TEXT
            && let Some(&(_, key)) = FLAGS
                .iter()
                .find(|entry| entry.0 == property && (set || m.name.starts_with("is")))
        {
            if set {
                return self
                    .set_entity_tag(id, key, Tag::Byte(i8::from(first()?.truth())))
                    .map(Some);
            }
            return Ok(Some(
                self.entity_tags(id)?.boolean(key).unwrap_or(false).into(),
            ));
        }
        let result = match (kind, property) {
            (_, "InterpolationDelay") => {
                if set {
                    return self
                        .set_entity_tag(id, START, Tag::Int(first()?.int()?))
                        .map(Some);
                }
                Value::Int(
                    self.server()?
                        .interpolation_delay(id)
                        .ok_or_else(super::runtime::unavailable)?,
                )
            }
            (_, "Billboard") | (TEXT, "Alignment") | (ITEM, "ItemDisplayTransform") => {
                let (key_name, class, default) = match property {
                    "Billboard" => ("billboard", BILLBOARD, "fixed"),
                    "Alignment" => ("alignment", ALIGNMENT, "center"),
                    _ => ("item_display", ITEM_TRANSFORM, "none"),
                };
                if set {
                    let name = key(self.text(required(first()?, property)?)?);
                    return self
                        .set_entity_tag(id, key_name, Tag::String(name))
                        .map(Some);
                }
                let name = constant(self.entity_tags(id)?.string(key_name).unwrap_or(default));
                self.enum_value(class, &name)?
            }
            (_, "Brightness") => {
                if set {
                    let brightness = first()?;
                    if brightness == Value::Null {
                        return self
                            .edit_entity(id, crate::EntityEdit::Remove("brightness"))
                            .map(Some);
                    }
                    let tag = brightness_tag(
                        self.field(brightness, "blockLight").int()?,
                        self.field(brightness, "skyLight").int()?,
                    );
                    return self.set_entity_tag(id, "brightness", tag).map(Some);
                }
                let data = self.entity_tags(id)?;
                let Some(levels) = data.compound("brightness") else {
                    return Ok(Some(Value::Null));
                };
                let (block, sky) = (
                    levels.int("block").unwrap_or(0),
                    levels.int("sky").unwrap_or(0),
                );
                let brightness = self.new_object(BRIGHTNESS)?;
                self.put(brightness, "blockLight", Value::Int(block))?;
                self.put(brightness, "skyLight", Value::Int(sky))?;
                brightness
            }
            (_, "GlowColorOverride") | (TEXT, "BackgroundColor") => {
                let glow = property == "GlowColorOverride";
                let (key_name, default) = if glow {
                    ("glow_color_override", NO_COLOR)
                } else {
                    ("background", 0x4000_0000)
                };
                if set {
                    let color = first()?;
                    let mut packed = default;
                    if color != Value::Null {
                        packed = self.field(color, "value").int()?;
                        if glow {
                            packed &= 0x00ff_ffff;
                        }
                    }
                    return self
                        .set_entity_tag(id, key_name, Tag::Int(packed))
                        .map(Some);
                }
                let packed = self.entity_tags(id)?.int(key_name).unwrap_or(default);
                if packed == default {
                    Value::Null
                } else {
                    self.color(if glow { packed | !0x00ff_ffff } else { packed })?
                }
            }
            (_, "Transformation") => {
                if set {
                    let parts = self.transformation_of(required(first()?, "Transformation")?)?;
                    return self
                        .set_entity_tag(id, "transformation", transformation_tag(&parts))
                        .map(Some);
                }
                let parts = transformation_parts(self.entity_tags(id)?.compound("transformation"));
                self.bukkit_transformation(&parts)?
            }
            (TEXT, "TextOpacity") => {
                if set {
                    return self
                        .set_entity_tag(id, "text_opacity", Tag::Byte(first()?.int()? as i8))
                        .map(Some);
                }
                Value::Int(i32::from(
                    self.entity_tags(id)?.byte("text_opacity").unwrap_or(-1),
                ))
            }
            (TEXT, "Text" | "text") => {
                if set {
                    let value = first()?;
                    let message = if value == Value::Null {
                        Message::literal("")
                    } else if m.name == "text" {
                        self.message(value)?
                    } else {
                        Message::legacy(self.text(value)?, '§')
                    };
                    return self
                        .set_entity_tag(id, "text", message_tag(&message))
                        .map(Some);
                }
                let data = self.entity_tags(id)?;
                let message = data
                    .get("text")
                    .map_or_else(|| Message::literal(""), Message::from_tag);
                if m.name == "text" {
                    self.component(message)?
                } else {
                    self.string(message.serialize_legacy('§', true, true))?
                }
            }
            (ITEM, "ItemStack") => {
                if set {
                    let value = first()?;
                    let item = if value == Value::Null {
                        Item::empty()
                    } else {
                        self.item_data(value)?.clone()
                    };
                    if item.is_empty() {
                        return self
                            .edit_entity(id, crate::EntityEdit::Remove("item"))
                            .map(Some);
                    }
                    return self
                        .set_entity_tag(id, "item", Tag::Compound(item.to_nbt()?))
                        .map(Some);
                }
                let item = match self.entity_tags(id)?.compound("item") {
                    Some(tag) => Item::from_nbt(tag)?,
                    None => Item::empty(),
                };
                self.item_value(item)?
            }
            (BLOCK, "Block") => {
                if set {
                    let state =
                        self.resolve_block(self.text(required(first()?, "Block data")?)?)?;
                    let mut tag = Compound::new();
                    tag.insert("Name".into(), Tag::String(state.kind.into()));
                    if !state.properties.is_empty() {
                        let mut properties = Compound::new();
                        for (name, value) in state.properties {
                            properties.insert(name.into(), Tag::String(value.into()));
                        }
                        tag.insert("Properties".into(), Tag::Compound(properties));
                    }
                    return self
                        .set_entity_tag(id, "block_state", Tag::Compound(tag))
                        .map(Some);
                }
                let text = block_text(self.entity_tags(id)?.compound("block_state"));
                let state = self.resolve_block(&text)?;
                self.block_data(state)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
