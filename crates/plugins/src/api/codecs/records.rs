use super::super::keys::IDENTIFIER;
use super::{CODEC, DYNAMIC, JSON_OPS, NBT_OPS};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use calcite_nbt::{Compound, Tag, json_to_tag};

const BUILDER: &str = "com/mojang/serialization/codecs/RecordCodecBuilder";
const INSTANCE: &str = "com/mojang/serialization/codecs/RecordCodecBuilder$Instance";
const PRODUCT: &str = "com/mojang/datafixers/Products$P";
const MAP: &str = "com/mojang/serialization/MapCodec";
const UNBOUNDED: &str = "com/mojang/serialization/codecs/UnboundedMapCodec";
const PRIMITIVE: &str = "com/mojang/serialization/codecs/PrimitiveCodec";
const RECORD_BUILDER: &str = "com/mojang/serialization/RecordBuilder$MapBuilder";
const MAP_LIKE: &str = "com/mojang/serialization/MapLike";
const RESOURCE_KEY: &str = "RESOURCE_KEY";
const ENCODE: &str = "(Ljava/lang/Object;Lcom/mojang/serialization/DynamicOps;Lcom/mojang/serialization/RecordBuilder;)Lcom/mojang/serialization/RecordBuilder;";
const DECODE: &str = "(Lcom/mojang/serialization/DynamicOps;Lcom/mojang/serialization/MapLike;)Lcom/mojang/serialization/DataResult;";
pub(in crate::api) fn assignable(class: &str, target: &str) -> bool {
    match class {
        INSTANCE => target == "com/mojang/datafixers/kinds/Applicative",
        BUILDER => target == "com/mojang/datafixers/kinds/App",
        RECORD_BUILDER => target == "com/mojang/serialization/RecordBuilder",
        PRIMITIVE | UNBOUNDED | CODEC => {
            matches!(target, CODEC | super::VALUE_DECODER | super::VALUE_ENCODER)
        }
        _ => false,
    }
}

const PRIMITIVES: [&str; 8] = [
    "BOOL", "BYTE", "SHORT", "INT", "LONG", "FLOAT", "DOUBLE", "STRING",
];

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        BUILDER
            | INSTANCE
            | MAP
            | UNBOUNDED
            | PRIMITIVE
            | RECORD_BUILDER
            | MAP_LIKE
            | "com/mojang/datafixers/kinds/App"
            | "com/mojang/datafixers/kinds/Applicative"
    ) || class
        .strip_prefix(PRODUCT)
        .is_some_and(|n| n.parse::<u8>().is_ok_and(|i| (1..=16).contains(&i)))
}

fn invalid() -> Fault {
    Fault::new(
        "java/lang/IllegalArgumentException",
        "value does not match codec",
    )
}

impl Execution<'_> {
    pub(super) fn primitive_codec(&mut self, name: &str) -> Result<Option<Value>> {
        if !PRIMITIVES.contains(&name) {
            return Ok(None);
        }
        self.named(PRIMITIVE, name).map(Some)
    }

    pub(in crate::api) fn resource_key_codec(&mut self, registry: Value) -> Result<Value> {
        let codec = self.allocate(CODEC, Data::Text(RESOURCE_KEY.into()))?;
        self.put(codec, "registry", registry)?;
        Ok(codec)
    }

    pub(super) fn record_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (BUILDER, "create" | "mapCodec") => {
                let instance = self.new_object(INSTANCE)?;
                let group = self.apply_fn(first()?, instance)?;
                let class = if m.name == "create" { CODEC } else { MAP };
                let codec = self.new_object(class)?;
                self.put(codec, "group", group)?;
                codec
            }
            (INSTANCE, "group") if (1..=16).contains(&args.len()) => self.allocate(
                &format!("{PRODUCT}{}", args.len()),
                Data::Values(args.to_vec()),
            )?,
            (class, "apply") if class.starts_with(PRODUCT) => {
                let builder = self.new_object(BUILDER)?;
                self.put(builder, "fields", this)?;
                self.put(builder, "constructor", arg(args, 1)?)?;
                builder
            }
            (MAP, "<init>") if args.is_empty() => Value::Null,
            (MAP, "encode") if args.len() == 3 => {
                let Tag::Compound(part) = self.write_codec(this, first()?, 0)? else {
                    return Err(invalid());
                };
                let builder = arg(args, 2)?;
                let mut data = self.native_compound(self.field(builder, "tag"))?;
                data.extend(part);
                self.put_builder(builder, data)?;
                builder
            }
            (MAP, "decode") if args.len() == 2 => {
                let tag = self.stored_tag(self.field(arg(args, 1)?, "tag"), 0, &mut (16 << 20))?;
                let result = self.read_codec(this, &tag, 0);
                self.codec_result(result)?
            }
            (MAP_LIKE, "get") => {
                let Tag::Compound(data) = self.stored_tag(self.field(this, "tag"), 0, &mut (16 << 20))? else {
                    return Err(invalid());
                };
                let key = self.text(first()?)?;
                match data.get(key).cloned() {
                    Some(tag) => self.native_tag(&tag)?,
                    None => Value::Null,
                }
            }
            (RECORD_BUILDER, "add") if args.len() == 2 => {
                let key = self.text(first()?)?.to_owned();
                let value = self.stored_tag(arg(args, 1)?, 0, &mut (16 << 20))?;
                let mut data = self.native_compound(self.field(this, "tag"))?;
                data.insert(key, value);
                self.put_builder(this, data)?;
                this
            }
            (MAP, "codec") => {
                let codec = self.new_object(CODEC)?;
                self.put(codec, "delegate", this)?;
                codec
            }
            (MAP, "forGetter") => {
                let builder = self.new_object(BUILDER)?;
                self.put(builder, "map", this)?;
                self.put(builder, "getter", first()?)?;
                builder
            }
            (CODEC | PRIMITIVE | UNBOUNDED | MAP, "fieldOf" | "optionalFieldOf") => {
                let field = self.new_object(MAP)?;
                self.put(field, "name", first()?)?;
                self.put(field, "element", this)?;
                self.put(field, "optional", (m.name == "optionalFieldOf").into())?;
                if let Some(&default) = args.get(1) {
                    self.put(field, "default", default)?;
                }
                field
            }
            (CODEC | PRIMITIVE, "listOf") | (CODEC, "list")
                if args.len() == usize::from(this == Value::Null) =>
            {
                let codec = self.new_object(CODEC)?;
                self.put(
                    codec,
                    "list",
                    if this == Value::Null { first()? } else { this },
                )?;
                codec
            }
            (CODEC | PRIMITIVE, "sizeLimitedListOf" | "listOf") if this != Value::Null => {
                let (min, max) = match args {
                    [max] => (0, max.int()?),
                    [min, max] => (min.int()?, max.int()?),
                    _ => return Ok(None),
                };
                let codec = self.new_object(CODEC)?;
                self.put(codec, "list", this)?;
                self.put(codec, "minSize", Value::Int(min))?;
                self.put(codec, "maxSize", Value::Int(max))?;
                codec
            }
            (CODEC, "unboundedMap") => {
                let codec = self.new_object(UNBOUNDED)?;
                self.put(codec, "keys", first()?)?;
                self.put(codec, "values", arg(args, 1)?)?;
                codec
            }
            (
                CODEC | PRIMITIVE | UNBOUNDED | MAP,
                "xmap" | "flatXmap" | "flatComapMap" | "comapFlatMap",
            ) => {
                let codec = self.new_object(if m.class == MAP { MAP } else { CODEC })?;
                self.put(
                    codec,
                    "flatDecode",
                    matches!(m.name, "flatXmap" | "comapFlatMap").into(),
                )?;
                self.put(
                    codec,
                    "flatEncode",
                    matches!(m.name, "flatXmap" | "flatComapMap").into(),
                )?;
                self.put(codec, "delegate", this)?;
                self.put(codec, "decode", first()?)?;
                self.put(codec, "encode", arg(args, 1)?)?;
                codec
            }
            (CODEC, "intRange" | "floatRange" | "doubleRange") => {
                let kind=match m.name{"intRange"=>"INT","floatRange"=>"FLOAT",_=>"DOUBLE"};
                let codec = self.allocate(PRIMITIVE, Data::Text(kind.into()))?;
                self.put(codec, "min", first()?)?;
                self.put(codec, "max", arg(args, 1)?)?;
                codec
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn put_builder(&mut self, builder: Value, data: Compound) -> Result<()> {
        let tag = self.native_tag(&Tag::Compound(data))?;
        self.put(builder, "tag", tag)
    }

    fn custom_map_codec(&mut self, codec: Value) -> Result<bool> {
        Ok(self.vm.heap.class(codec)? != MAP && self.is_instance(codec, MAP)?)
    }

    pub(super) fn built_codec(&self, codec: Value) -> bool {
        matches!(self.vm.heap.class(codec), Ok(PRIMITIVE | UNBOUNDED | MAP))
            || matches!(self.text(codec), Ok(IDENTIFIER | "PASSTHROUGH" | RESOURCE_KEY))
            || ["delegate", "list", "group"]
                .iter()
                .any(|k| self.field(codec, k) != Value::Null)
    }

    fn convert_codec(&mut self, codec: Value, input: Value, encode: bool) -> Result<Value> {
        let f = self.field(codec, if encode { "encode" } else { "decode" });
        if f == Value::Null {
            return Ok(input);
        }
        let value = self.apply_fn(f, input)?;
        if !self
            .field(codec, if encode { "flatEncode" } else { "flatDecode" })
            .truth()
        {
            return Ok(value);
        }
        let error = self.field(value, "error");
        if error != Value::Null {
            return Err(Fault::new(
                "java/lang/IllegalArgumentException",
                self.text(error)?,
            ));
        }
        Ok(self.field(value, "value"))
    }

    fn check_range(&self, codec: Value, tag: &Tag) -> Result<()> {
        let max=self.field(codec,"max");
        match (self.field(codec,"min"),tag) {
            (Value::Int(min),Tag::Int(n)) if !(min..=max.int()?).contains(n)=>return Err(invalid()),
            (Value::Float(min),Tag::Float(n)) if !(min..=max.float()?).contains(n)=>return Err(invalid()),
            (Value::Double(min),Tag::Double(n)) if !(min..=max.double()?).contains(n)=>return Err(invalid()),
            _=>{}
        }
        Ok(())
    }

    fn record_fields(&self, group: Value) -> Result<Vec<Value>> {
        Ok(self.vm.heap.values(self.field(group, "fields"))?.to_vec())
    }

    fn check_list_size(&self, codec: Value, length: usize) -> Result<()> {
        let max = self.field(codec, "maxSize");
        if max == Value::Null {
            return Ok(());
        }
        let (min, max) = (self.field(codec, "minSize").int()?, max.int()?);
        let length = i32::try_from(length).unwrap_or(i32::MAX);
        if length < min || length > max {
            return Err(Fault::new(
                "java/lang/IllegalStateException",
                format!("List is too {}: {length}, expected range [{min}-{max}]", if length < min { "short" } else { "long" }),
            ));
        }
        Ok(())
    }

    pub(super) fn read_codec(&mut self, codec: Value, input: &Tag, depth: usize) -> Result<Value> {
        if depth > 64 {
            return Err(invalid());
        }
        self.charge(3)?;
        let next = depth + 1;
        let delegate = self.field(codec, "delegate");
        if delegate != Value::Null {
            let value = self.read_codec(delegate, input, next)?;
            return self.convert_codec(codec, value, false);
        }
        if self.custom_map_codec(codec)? {
            let ops = self.named(NBT_OPS, "INSTANCE")?;
            let map = self.allocate(MAP_LIKE, Data::Empty)?;
            let tag = self.native_tag(input)?;
            self.put(map, "tag", tag)?;
            let result = self.virtual_call(codec, "decode", DECODE, &[ops, map])?;
            return self.virtual_call(result, "getOrThrow", "()Ljava/lang/Object;", &[]);
        }
        let element = self.field(codec, "list");
        if element != Value::Null {
            let Tag::List(items) = input else {
                return Err(invalid());
            };
            self.check_list_size(codec, items.len())?;
            let values = items
                .iter()
                .map(|v| self.read_codec(element, v, next))
                .collect::<Result<_>>()?;
            return self.list(values);
        }
        let keys = self.field(codec, "keys");
        if keys != Value::Null {
            let Tag::Compound(data) = input else {
                return Err(invalid());
            };
            let mut entries = Vec::new();
            for (k, v) in data.iter() {
                let key = self.read_codec(keys, &Tag::String(k.to_owned()), next)?;
                entries.push((key, self.read_codec(self.field(codec, "values"), v, next)?));
            }
            return self.allocate("java/util/LinkedHashMap", Data::Map(entries));
        }
        let group = self.field(codec, "group");
        if group != Value::Null {
            let mut values = Vec::new();
            for field in self.record_fields(group)? {
                values.push(self.read_codec(self.field(field, "map"), input, next)?);
            }
            let desc = format!(
                "({})Ljava/lang/Object;",
                "Ljava/lang/Object;".repeat(values.len())
            );
            return self.virtual_call(self.field(group, "constructor"), "apply", &desc, &values);
        }
        let element = self.field(codec, "element");
        if element != Value::Null {
            let Tag::Compound(data) = input else {
                return Err(invalid());
            };
            let name = self.text(self.field(codec, "name"))?;
            let default = self.field(codec, "default");
            let optional = self.field(codec, "optional").truth();
            let value = match data.get(name) {
                Some(v) => self.read_codec(element, v, next)?,
                None if optional => default,
                None => {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        format!("missing field {name}"),
                    ));
                }
            };
            return if optional && default == Value::Null {
                self.boxed("java/util/Optional", value)
            } else {
                Ok(value)
            };
        }
        let tag = match self.text(codec)? {
            IDENTIFIER if let Tag::String(id) = input => return self.key_class(id, IDENTIFIER),
            RESOURCE_KEY if let Tag::String(id) = input => {
                let registry = self.text(self.field(codec, "registry"))?.to_owned();
                let key = self.key_class(id, IDENTIFIER)?;
                let key = self.text(key)?.to_owned();
                return self.resource_key(&registry, &key);
            }
            "PASSTHROUGH" => {
                let dynamic = self.new_object(DYNAMIC)?;
                let ops = self.named(NBT_OPS, "INSTANCE")?;
                let value = self.native_tag(input)?;
                self.put(dynamic, "ops", ops)?;
                self.put(dynamic, "value", value)?;
                return Ok(dynamic);
            }
            "BOOL" => {
                return self.boxed(
                    "java/lang/Boolean",
                    (input.byte_value().ok_or_else(invalid)? != 0).into(),
                );
            }
            "BYTE" => Tag::Byte(input.byte_value().ok_or_else(invalid)?),
            "SHORT" => Tag::Short(input.int_value().ok_or_else(invalid)? as i16),
            "INT" => Tag::Int(input.int_value().ok_or_else(invalid)?),
            "LONG" => Tag::Long(input.long_value().ok_or_else(invalid)?),
            "FLOAT" => Tag::Float(input.float_value().ok_or_else(invalid)?),
            "DOUBLE" => Tag::Double(input.double_value().ok_or_else(invalid)?),
            "STRING" if let Tag::String(text) = input => return self.string(text.clone()),
            _ => return Err(invalid()),
        };
        self.check_range(codec,&tag)?;
        self.tag_object(&tag, true)
    }

    pub(super) fn write_codec(&mut self, codec: Value, value: Value, depth: usize) -> Result<Tag> {
        if depth > 64 {
            return Err(invalid());
        }
        self.charge(3)?;
        let next = depth + 1;
        let delegate = self.field(codec, "delegate");
        if delegate != Value::Null {
            let inner = self.convert_codec(codec, value, true)?;
            return self.write_codec(delegate, inner, next);
        }
        if self.custom_map_codec(codec)? {
            let ops = self.named(NBT_OPS, "INSTANCE")?;
            let builder = self.allocate(RECORD_BUILDER, Data::Empty)?;
            self.put_builder(builder, Compound::new())?;
            let result = self.virtual_call(codec, "encode", ENCODE, &[value, ops, builder])?;
            return self.stored_tag(self.field(result, "tag"), 0, &mut (16 << 20));
        }
        let element = self.field(codec, "list");
        if element != Value::Null {
            let items = self.iterable_items(value)?;
            self.check_list_size(codec, items.len())?;
            return items
                .into_iter()
                .map(|v| self.write_codec(element, v, next))
                .collect::<Result<_>>()
                .map(Tag::List);
        }
        let mut data = Compound::new();
        let keys = self.field(codec, "keys");
        let group = self.field(codec, "group");
        let element = self.field(codec, "element");
        if keys != Value::Null {
            for (k, v) in self.map_items(value)? {
                let Tag::String(key) = self.write_codec(keys, k, next)? else {
                    return Err(invalid());
                };
                data.insert(key, self.write_codec(self.field(codec, "values"), v, next)?);
            }
        } else if group != Value::Null {
            for field in self.record_fields(group)? {
                let v = self.apply_fn(self.field(field, "getter"), value)?;
                let Tag::Compound(part) = self.write_codec(self.field(field, "map"), v, next)?
                else {
                    return Err(invalid());
                };
                for (k, v) in part {
                    data.insert(k, v);
                }
            }
        } else if element != Value::Null {
            let default = self.field(codec, "default");
            let optional = self.field(codec, "optional").truth();
            let v = if optional && default == Value::Null {
                self.field(value, "value")
            } else {
                value
            };
            if !optional || !self.equal(v, default) {
                let name = self.text(self.field(codec, "name"))?.to_owned();
                data.insert(name, self.write_codec(element, v, next)?);
            }
        } else {
            let id = match self.text(codec)? {
                "PASSTHROUGH" => {
                    let input = self.field(value, "value");
                    return if self.vm.heap.class(self.field(value, "ops"))? == JSON_OPS {
                        Ok(json_to_tag(&self.encode_data(input)?))
                    } else {
                        self.stored_tag(input, 0, &mut (16 << 20))
                    };
                }
                IDENTIFIER => return Ok(Tag::String(self.text(value)?.to_owned())),
                RESOURCE_KEY => return Ok(Tag::String(self.text(self.field(value, "id"))?.to_owned())),
                "BOOL" => return Ok(Tag::Byte(i8::from(self.adapt(value, "Z")?.truth()))),
                "BYTE" => 1,
                "SHORT" => 2,
                "INT" => 3,
                "LONG" => 4,
                "FLOAT" => 5,
                "DOUBLE" => 6,
                "STRING" => 8,
                _ => return Err(invalid()),
            };
            let tag = self.primitive_tag(id, value)?;
            self.check_range(codec,&tag)?;
            return Ok(tag);
        }
        Ok(Tag::Compound(data))
    }

    pub(super) fn parse_record(&mut self, codec: Value, ops: Value, input: Value) -> Result<Value> {
        let tag = if self.vm.heap.class(ops)? == JSON_OPS {
            json_to_tag(&self.encode_data(input)?)
        } else {
            self.stored_tag(input, 0, &mut (16 << 20))?
        };
        self.read_codec(codec, &tag, 0)
    }
}
