pub(super) const LINKED_TREE_MAP:&str="com/google/gson/internal/LinkedTreeMap";
mod writer;
pub(super) use writer::ADAPTER;
mod reader;
mod exclusion;
use serde_json::Value as Json;

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const UUID_ADAPTER:&str="com/mojang/util/UUIDTypeAdapter";
const GSON: &str = "com/google/gson/Gson";
const BUILDER: &str = "com/google/gson/GsonBuilder";
pub(super) const TYPES:&str="com/google/gson/internal/$Gson$Types";
pub(super) const TOKEN: &str = "com/google/gson/reflect/TypeToken";
const PARSER: &str = "com/google/gson/JsonParser";
const ELEMENT: &str = "com/google/gson/JsonElement";
const ARRAY: &str = "com/google/gson/JsonArray";
pub(super) const OBJECT: &str = "com/google/gson/JsonObject";
const PRIMITIVE: &str = "com/google/gson/JsonPrimitive";
pub(super) const NULL: &str = "com/google/gson/JsonNull";

pub(super) fn assignable(name: &str, target: &str) -> bool {
    name==UUID_ADAPTER&&target==ADAPTER || target == ELEMENT && matches!(name, ARRAY | OBJECT | PRIMITIVE | NULL) || name == ARRAY && target == "java/lang/Iterable"
}

impl Execution<'_> {
    pub(super) fn read_adapter(&mut self,adapter:Value,input:Value)->Result<Value>{
        let reader=self.new_object(reader::READER)?;
        self.put(reader,"current",input)?;
        self.virtual_call(adapter,"read","(Lcom/google/gson/stream/JsonReader;)Ljava/lang/Object;",&[reader])
    }

    fn read_json(&mut self, input: Value, lenient: bool) -> Result<Json> {
        if self.vm.heap.class(input).ok()==Some(reader::READER){
            let element=self.take_json_value(input)?;
            return self.encode_data(element);
        }
        if input == Value::Null { return Ok(Json::Null); }
        if assignable(self.vm.heap.class(input)?, ELEMENT) { return self.encode_data(input); }
        let bytes = if self.vm.heap.class(input)? == "java/lang/String" {
            self.bytes(input)?.to_vec()
        } else { self.remaining_bytes(input)? };
        self.charge(bytes.len())?;
        if bytes.iter().all(u8::is_ascii_whitespace) { return Ok(Json::Null); }
        let parsed=serde_json::from_slice(&bytes);
        if lenient&&parsed.is_err()&&let Ok(text)=std::str::from_utf8(&bytes)&&let Ok(value)=calcite_java::json::parse_lenient(text){
            return serde_json::from_str(&value.to_string()).map_err(|e| Fault::new("com/google/gson/JsonSyntaxException",e.to_string()));
        }
        parsed.map_err(|e| Fault::new("com/google/gson/JsonSyntaxException", e.to_string()))
    }

    pub(crate) fn json_element(&mut self, value: Json, depth: u32) -> Result<Value> {
        if depth > 64 { return Err(Fault::invalid("JSON nesting exceeds 64")); }
        self.charge(1)?;
        match value {
            Json::Null => self.named(NULL, "null"),
            Json::Array(array) => {
                let values = array.into_iter().map(|v| self.json_element(v, depth + 1)).collect::<Result<_>>()?;
                self.allocate(ARRAY, Data::Values(values))
            }
            Json::Object(map) => {
                let mut pairs = Vec::with_capacity(map.len());
                for (key, value) in map {
                    pairs.push((self.string(key)?, self.json_element(value, depth + 1)?));
                }
                self.allocate(OBJECT, Data::Map(pairs))
            }
            other => {
                let v = self.decode_data(other, "java/util/LinkedHashMap")?;
                let item = self.allocate(PRIMITIVE, Data::Empty)?;
                self.put(item, "value", v)?;
                Ok(item)
            }
        }
    }

    pub(super) fn gson(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            ("com/google/gson/internal/Primitives", "wrap" | "unwrap" | "isWrapperType") => {
                return self.guava(Member::new("com/google/common/primitives/Primitives", m.name, m.descriptor), this, args);
            }
            ("com/google/gson/internal/Primitives", "isPrimitive") => {
                let name = self.text(first()?)?;
                super::members::PRIMITIVES.iter().any(|p| name == p.0).into()
            }
            (OBJECT|ARRAY|ELEMENT|PRIMITIVE|NULL,"deepCopy")=>{
                if matches!(self.vm.heap.class(this)?,PRIMITIVE|NULL){this}else{
                    let data=self.encode_data(this)?;
                    self.json_element(data,0)?
                }
            }
            (GSON | BUILDER | PARSER | writer::ADAPTER | UUID_ADAPTER, "<init>") => Null,
            (BUILDER,"excludeFieldsWithModifiers")=>{
                let mut mask=0;
                for flag in self.vm.heap.values(first()?)?.iter(){mask|=flag.int()?;}
                self.put(this,"modifiers",Int(mask))?;
                self.put(this,"custom",true.into())?;
                this
            }
            (BUILDER,"setDateFormat") if m.descriptor.starts_with("(Ljava/lang/String;")=>{
                let pattern=first()?;
                let formatter=if pattern==Null||self.text(pattern)?.trim().is_empty(){Null}else{
                    let value=self.new_object("java/text/SimpleDateFormat")?;
                    self.time_api(Member::new("java/text/SimpleDateFormat","<init>","(Ljava/lang/String;)V"),value,&[pattern])?;
                    value
                };
                self.put(this,"dateFormat",formatter)?;
                self.put(this,"custom",true.into())?;
                this
            }
            (UUID_ADAPTER|ADAPTER,"read"|"fromString"|"write"|"fromUUID") if m.class==UUID_ADAPTER||self.vm.heap.class(this).ok()==Some(UUID_ADAPTER)=>{
                if matches!(m.name,"read"|"fromString"){
                    let value=if m.name=="read"{self.virtual_call(first()?,"nextString","()Ljava/lang/String;",&[])?}else{first()?};
                    let raw=self.text(value)?;
                    let id=if raw.len()==32&&raw.bytes().all(|v|v.is_ascii_hexdigit()){u128::from_str_radix(raw,16).ok()}else{calcite_java_core::uuid::uuid_from_string(raw)};
                    self.uuid(id.ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid UUID"))?)?
                }else{
                    let value=arg(args,usize::from(m.name=="write"))?;
                    let text=if value==Null{Null}else{let raw=self.describe(value,"")?.replace('-', "");self.string(raw)?};
                    if m.name=="write"{
                        self.virtual_call(first()?,"value","(Ljava/lang/String;)Lcom/google/gson/stream/JsonWriter;",&[text])?;
                        Null
                    }else{text}
                }
            }
            (writer::ADAPTER,"write") if self.field(this,"gson")!=Null=>{
                let tree=self.gson_default_tree(self.field(this,"gson"),arg(args,1)?,self.field(this,"type"),0)?;
                self.writer_add(first()?,tree)?;
                Null
            }
            (reader::READER,_)=>return self.json_reader(m,this,args),
            (BUILDER,"setObjectToNumberStrategy"|"setNumberToNumberStrategy")=>{
                self.put(this,m.name,first()?)?;
                this
            }
            (BUILDER, "setVersion") => {
                let version = first()?.number()?;
                if version.is_nan() || version < 0.0 {
                    return Err(Fault::new("java/lang/IllegalArgumentException", "invalid serialization version"));
                }
                self.put(this, "version", Value::Double(version))?;
                self.put(this, "custom", true.into())?;
                this
            }
            (BUILDER,"setStrictness")=>{
                self.put(this,"setLenient",(self.text(first()?)?=="LENIENT").into())?;
                self.put(this,"strictness",first()?)?;
                this
            }
            (GSON,"newJsonReader")=>{
                let reader=self.new_object(reader::READER)?;
                self.put(reader,"source",first()?)?;
                self.put(reader,"lenient",self.field(this,"setLenient"))?;
                self.put(reader,"strictness",self.field(this,"strictness"))?;
                reader
            }
            (writer::WRITER,_)=>return self.json_writer(m,this,args),
            (writer::ADAPTER,"nullSafe")=>{self.put(this,"nullSafe",true.into())?;this}
            (writer::CONTEXT,"serialize")=>self.gson_tree(self.field(this,"gson"),first()?,args.get(1).copied().unwrap_or_default(),0)?,
            (BUILDER, "registerTypeAdapterFactory") => {
                self.put(this,"custom",true.into())?;
                let factories = self.field(this,"factories");
                let mut values = self.vm.heap.values(factories).unwrap_or_default().to_vec();
                values.insert(0,first()?);
                let list = self.list(values)?;
                self.put(this,"factories",list)?;
                this
            }
            (BUILDER, "registerTypeAdapter" | "registerTypeHierarchyAdapter") => {
                self.put(this,"custom",true.into())?;
                let target=first()?;
                let adapter=arg(args,1)?;
                if m.name=="registerTypeHierarchyAdapter"{
                    let mut map=self.field(this,"hierarchy");
                    if map==Null{
                        map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                        self.put(this,"hierarchy",map)?;
                    }
                    self.map_put(map,target,adapter)?;
                }
                let ty=self.text(target)?.to_owned();
                let serializer=self.is_instance(adapter,"com/google/gson/JsonSerializer")?;
                let deserializer=self.is_instance(adapter,"com/google/gson/JsonDeserializer")?;
                if serializer || !deserializer{self.put(this,&format!("writer:{ty}"),adapter)?;}
                if deserializer || !serializer{self.put(this,&format!("adapter:{ty}"),adapter)?;}
                this
            }
            (GSON,"getAdapter"|"getDelegateAdapter")=>{
                let delegate=m.name=="getDelegateAdapter";
                let token=arg(args,usize::from(delegate))?;
                let target=if self.vm.heap.class(token)?==TOKEN{self.field(token,"type")}else{token};
                let mut value=Null;
                if delegate{
                    let factories=self.vm.heap.values(self.field(this,"factories")).unwrap_or_default().to_vec();
                    let skip=first()?;
                    let start=factories.iter().position(|&v|v==skip).map_or(0,|n|n+1);
                    for factory in factories.into_iter().skip(start){
                        value=self.create_gson_adapter(factory,this,token)?;
                        if value!=Null{break;}
                    }
                }else{value=self.gson_adapter(this,token)?;}
                if value==Null{
                    value=self.new_object(writer::ADAPTER)?;
                    self.put(value,"gson",this)?;
                    self.put(value,"type",target)?;
                }
                value
            }
            (writer::ADAPTER,"read"|"fromJsonTree"|"fromJson") if self.field(this,"gson")!=Null=>{
                let gson=self.field(this,"gson");
                let target=self.field(this,"type");
                let ty=self.text(target)?.to_owned();
                let json=self.read_json(first()?,self.field(gson,"setLenient").truth())?;
                let owner=if crate::vm::Classes::platform(&ty){self.owner}else{self.object(target)?.owner};
                self.in_loader(owner,|exec|exec.decode_adapted(gson,json,&ty,0,Some(Null)))?
            }
            (exclusion::ATTRIBUTES,_)=>return self.field_attributes(m,this,args),
            (BUILDER,"setExclusionStrategies"|"addSerializationExclusionStrategy"|"addDeserializationExclusionStrategy")=>{
                self.exclusions(this,m.name,first()?)?;
                this
            }
            (BUILDER,"setFieldNamingPolicy")=>{
                self.put(this,"namingPolicy",first()?)?;
                self.put(this,"custom",true.into())?;
                this
            }
            (BUILDER, "setLenient" | "enableComplexMapKeySerialization" | "setPrettyPrinting" | "disableHtmlEscaping" | "serializeNulls" | "excludeFieldsWithoutExposeAnnotation") => {
                if m.name=="excludeFieldsWithoutExposeAnnotation"{self.put(this,"custom",true.into())?;}
                self.put(this, m.name, true.into())?;
                this
            }
            (BUILDER, "create") => {
                let gson = self.new_object(GSON)?;
                self.object_mut(gson)?.fields = self.object(this)?.fields.clone();
                gson
            }
            (TYPES,"canonicalize")=>{
                let source=first()?;
                if self.vm.heap.class(source)?==super::types::GENERIC||!self.is_instance(source,super::types::GENERIC)?{source}else{
                    let raw=self.virtual_call(source,"getRawType","()Ljava/lang/reflect/Type;",&[])?;
                    let mut sig=format!("L{}<",self.text(raw)?);
                    let args=self.virtual_call(source,"getActualTypeArguments","()[Ljava/lang/reflect/Type;",&[])?;
                    for ty in self.vm.heap.values(args)?.iter().copied(){
                        let name=self.text(ty)?;
                        if name.starts_with('[')||self.vm.heap.class(ty)?==super::types::GENERIC{sig.push_str(name);}
                        else{sig.push('L');sig.push_str(name);sig.push(';');}
                        if sig.len()>65_535{return Err(Fault::invalid("oversized type signature"));}
                    }
                    sig.push_str(">;");
                    self.generic_type(self.owner,&sig)?
                }
            }
            (TOKEN, "<init>") => {
                let ty = if let Some(&ty) = args.first() { ty } else { self.captured_type(this)? };
                self.token_type(this,ty)?;
                Null
            }
            (TOKEN, "get") => {
                let token = self.new_object(TOKEN)?;
                self.token_type(token,first()?)?
            }
            (TOKEN,"getRawType")=>self.raw_type(self.field(this,"type"))?,
            (TOKEN, "getType") => self.field(this, "type"),
            (GSON, "fromJson")|("com/google/gson/JsonDeserializationContext","deserialize") => {
                let lenient = self.field(this, "strictness") == Null || self.field(this, "setLenient").truth();
                let json = self.read_json(first()?, lenient)?;
                let target=arg(args,1)?;
                let ty=self.text(target).or_else(|_|self.text(self.field(target,"type")))?.to_owned();
                if matches!(ty.as_str(), ELEMENT | OBJECT | ARRAY | PRIMITIVE) {
                    self.json_element(json, 0)?
                } else {
                    let (gson,depth)=if m.class==GSON{(this,0)}else{(self.field(this,"gson"),self.field(this,"depth").int()? as usize+1)};
                    let owner=if crate::vm::Classes::platform(&ty){self.owner}else{self.object(target)?.owner};
                    self.in_loader(owner,|exec|exec.decode_typed(gson,json,&ty,depth))?
                }
            }
            (PARSER, "parse" | "parseString" | "parseReader") => {
                let json = self.read_json(first()?,true)?;
                self.json_element(json, 0)?
            }
            (GSON,"toJson"|"toJsonTree")|(ELEMENT|OBJECT|ARRAY|PRIMITIVE|NULL,"toString")=>{
                let input=if m.class==GSON{first()?}else{this};
                let custom=self.field(this,"custom").truth()||self.field(this,"enableComplexMapKeySerialization").truth();
                let output=args.last().copied().unwrap_or_default();
                let writer=self.vm.heap.class(output).ok()==Some(writer::WRITER);
                let data=if custom||writer||m.name=="toJsonTree"{
                    let ty=if matches!(m.arguments().nth(1),Some("Ljava/lang/Class;"|"Ljava/lang/reflect/Type;")){arg(args,1)?}else{Null};
                    let element=self.gson_tree(this,input,ty,0)?;
                    if m.name=="toJsonTree"{return Ok(Some(element));}
                    if writer{
                        self.writer_add(output,element)?;
                        return Ok(Some(Null));
                    }
                    self.encode_data(element)?
                }else{self.encode_data(input)?};
                let text = if self.field(this, "setPrettyPrinting").truth() {
                    serde_json::to_string_pretty(&data)
                } else { serde_json::to_string(&data) }.map_err(|e| Fault::invalid(e.to_string()))?;
                let value = self.string(text)?;
                if m.result() == "V" {
                    self.virtual_call(*args.last().ok_or_else(|| Fault::missing(&m))?, "append",
                        "(Ljava/lang/CharSequence;)Ljava/lang/Appendable;", &[value])?;
                    Null
                } else { value }
            }
            (OBJECT, "<init>") => { self.object_mut(this)?.data = Data::Map(Vec::new()); Null }
            (ARRAY, "<init>") => { self.object_mut(this)?.data = Data::Values(Vec::new()); Null }
            (PRIMITIVE, "<init>") => { self.put(this, "value", first()?)?; Null }
            (OBJECT, "add" | "addProperty") | (ARRAY, "add") => {
                let input = arg(args, usize::from(m.class == OBJECT))?;
                let element = if input == Null { self.named(NULL, "null")? }
                    else if assignable(self.vm.heap.class(input)?, ELEMENT) { input }
                    else {
                        let v = self.new_object(PRIMITIVE)?;
                        self.put(v, "value", input)?;
                        v
                    };
                if m.class == OBJECT {
                    self.map_put(this, first()?, element)?;
                } else {
                    self.vm.heap.reserve(size_of::<Value>())?;
                    self.vm.heap.values_mut(this)?.push(element);
                }
                Null
            }
            (OBJECT, "get" | "has" | "getAsJsonObject" | "getAsJsonArray" | "getAsJsonPrimitive" | "remove") if !args.is_empty() => {
                let key = first()?;
                let pos = self.pairs(this)?.iter().position(|(k, _)| self.equal(*k, key));
                match pos {
                    _ if m.name == "has" => pos.is_some().into(),
                    Some(i) if m.name == "remove" => self.pairs_mut(this)?.remove(i).1,
                    Some(i) => self.pairs(this)?[i].1,
                    _ => Null,
                }
            }
            (OBJECT,"asMap")|(ARRAY,"asList")=>{
                let view=self.new_object(if m.class==OBJECT{"java/util/Map"}else{"java/util/List"})?;
                self.put(view,"collectionSource",this)?;
                view
            }
            (OBJECT, "entrySet" | "keySet" | "size" | "isEmpty") =>
                return self.collections(Member::new("java/util/Map",m.name,m.descriptor),this,args),
            (ARRAY, "iterator" | "size" | "contains" | "isEmpty" | "set" | "remove") =>
                return self.collections(Member::new("java/util/List",m.name,m.descriptor),this,args),
            (ARRAY, "get") => self.vm.heap.values(this)?.get(first()?.int()? as usize).copied()
                .ok_or_else(|| Fault::new("java/lang/IndexOutOfBoundsException", "array index"))?,
            (ELEMENT | OBJECT | ARRAY | PRIMITIVE | NULL, "isJsonArray" | "isJsonObject" | "isJsonNull" | "isJsonPrimitive") =>
                self.vm.heap.class(this)?.ends_with(&m.name[2..]).into(),
            (ELEMENT | OBJECT | ARRAY | PRIMITIVE, "getAsJsonObject" | "getAsJsonArray" | "getAsJsonPrimitive") => {
                if !self.vm.heap.class(this)?.ends_with(&m.name[5..]) {
                    return Err(Fault::new("java/lang/IllegalStateException", m.name));
                }
                this
            }
            (PRIMITIVE,"isString"|"isNumber"|"isBoolean")=>{
                let class=match m.name{
                    "isString"=>"java/lang/String",
                    "isBoolean"=>"java/lang/Boolean",
                    _=>"java/lang/Number"
                };
                self.is_instance(self.field(this,"value"),class)?.into()
            }
            (ELEMENT | PRIMITIVE, "getAsString" | "getAsBoolean" | "getAsInt" | "getAsLong" | "getAsDouble" | "getAsFloat") => {
                let text = self.describe(self.field(this, "value"), "")?;
                match m.name {
                    "getAsBoolean" => text.eq_ignore_ascii_case("true").into(),
                    "getAsInt" => Int(text.parse().map_err(|_| bad_number(&text))?),
                    "getAsLong" => Value::Long(text.parse().map_err(|_| bad_number(&text))?),
                    "getAsDouble" => Value::Double(text.parse().map_err(|_| bad_number(&text))?),
                    "getAsFloat" => Value::Float(text.parse().map_err(|_| bad_number(&text))?),
                    _ => self.string(text)?,
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

fn bad_number(text: &str) -> Fault {
    Fault::new("java/lang/NumberFormatException", text)
}
