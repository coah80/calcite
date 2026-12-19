use std::sync::Arc;

use ristretto_classfile::{ClassAccessFlags, FieldAccessFlags, attributes::{Annotation, AnnotationElement}};
use serde_json::Value as Json;

use crate::api::registry::game::{IDENTIFIER, RESOURCE_KEY};
use crate::vm::{Class, Data, Execution, Fault, Member, Result, Value, type_sequence};

const OBJECT: &str = "java/lang/Object";

struct Field {
    key: String,
    exposed:[bool;2],
    flags:u16,
    property: String,
    ty: String,
    descriptor: String,
    adapter: Option<String>,
    null_safe:bool,
}

impl Field {
    fn excluded(&self,exec:&mut Execution<'_>,gson:Value,writing:bool)->Result<bool>{
        if exec.field(gson,"excludeFieldsWithoutExposeAnnotation").truth()&&!self.exposed[usize::from(writing)]{return Ok(true);}
        let (class,name)=self.key.rsplit_once('.').ok_or_else(||syntax("missing field name"))?;
        let ty=super::members::PRIMITIVES.iter().find(|(_,sig,_)|*sig==self.descriptor).map(|(name,_,_)|*name)
            .or_else(||crate::vm::reference_type(&self.descriptor)).unwrap_or(&self.descriptor);
        exec.gson_skip(gson,writing,ty,Some((class,name,&self.descriptor,self.flags)))
    }
}

fn syntax(message: impl Into<String>) -> Fault {
    Fault::new("com/google/gson/JsonSyntaxException", message)
}

fn decode_identifier(data: &Json) -> Result<String> {
    let namespace = data["namespace"].as_str().ok_or_else(|| syntax("missing identifier namespace"))?;
    let path = data["path"].as_str().ok_or_else(|| syntax("missing identifier path"))?;
    calcite_data::identifier::parse(&format!("{namespace}:{path}")).ok_or_else(|| syntax("invalid identifier"))
}

fn json_adapter(class:&Class,attributes:&[ristretto_classfile::attributes::Attribute])->Result<(Option<String>,bool)>{
    let mut adapter=None;
    let mut null_safe=true;
    for annotation in class.annotations(attributes) {
        if class.utf8(annotation.type_index)?=="Lcom/google/gson/annotations/JsonAdapter;"{
            for element in &annotation.elements{
                match (class.utf8(element.name_index)?,&element.value){
                    ("value",AnnotationElement::Class{class_info_index})=>{
                        adapter=crate::vm::reference_type(class.utf8(*class_info_index)?).map(str::to_owned);
                    }
                    ("nullSafe",AnnotationElement::Boolean{const_value_index})=>{
                        null_safe=*class.file.constant_pool.try_get_integer(*const_value_index).map_err(|e|syntax(e.to_string()))?!=0;
                    }
                    _=>{}
                }
            }
        }
    }
    Ok((adapter,null_safe))
}

fn serialized_names<'a>(class: &'a Class, annotation: &Annotation) -> Result<(Option<&'a str>, Vec<&'a str>)> {
    let mut primary = None;
    let mut aliases = Vec::new();
    if class.utf8(annotation.type_index)? == "Lcom/google/gson/annotations/SerializedName;" {
        for element in &annotation.elements {
            match (class.utf8(element.name_index)?, &element.value) {
                ("value", AnnotationElement::String { const_value_index }) => {
                    primary = Some(class.utf8(*const_value_index)?);
                }
                ("alternate", AnnotationElement::Array { values }) => {
                    for value in values {
                        if let AnnotationElement::String { const_value_index } = value {
                            aliases.push(class.utf8(*const_value_index)?);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok((primary, aliases))
}

fn property_name(name:&str,policy:&str)->String{
    let separator=match policy{
        "UPPER_CAMEL_CASE_WITH_SPACES"=>" ",
        "UPPER_CASE_WITH_UNDERSCORES"|"LOWER_CASE_WITH_UNDERSCORES"=>"_",
        "LOWER_CASE_WITH_DASHES"=>"-",
        "LOWER_CASE_WITH_DOTS"=>".",
        "UPPER_CAMEL_CASE"=>"",
        _=>return name.to_owned()
    };
    let mut property=String::new();
    for ch in name.chars(){
        if !property.is_empty()&&ch.is_uppercase(){property.push_str(separator);}
        property.push(ch);
    }
    if policy.starts_with("UPPER_CAMEL_CASE"){
        if let Some((i,c))=property.char_indices().find(|(_,c)|c.is_alphabetic()){
            property.replace_range(i..i+c.len_utf8(),&c.to_uppercase().to_string());
        }
        property
    }else if policy.starts_with("UPPER_"){property.to_uppercase()}else{property.to_lowercase()}
}

fn version_excluded(class: &Class, attributes: &[ristretto_classfile::attributes::Attribute], version: Value) -> Result<bool> {
    let Value::Double(version) = version else { return Ok(false) };
    for annotation in class.annotations(attributes) {
        let since = match class.utf8(annotation.type_index)? {
            "Lcom/google/gson/annotations/Since;" => true,
            "Lcom/google/gson/annotations/Until;" => false,
            _ => continue,
        };
        for element in &annotation.elements {
            if let AnnotationElement::Double { const_value_index } = element.value {
                let limit = *class.file.constant_pool.try_get_double(const_value_index).map_err(|e| syntax(e.to_string()))?;
                if (version < limit) == since { return Ok(true); }
            }
        }
    }
    Ok(false)
}

fn fields(class: &Class, policy: &str, version: Value, modifiers:u16) -> Result<Vec<Field>> {
    let mut fields = Vec::new();
    for field in &class.file.fields {
        if field.access_flags.bits() & (modifiers | FieldAccessFlags::SYNTHETIC.bits())!=0 {
            continue;
        }
        if version_excluded(class, &field.attributes, version)? { continue; }
        let name = class.utf8(field.name_index)?;
        let mut property = property_name(name,policy);
        let (adapter,null_safe)=json_adapter(class,&field.attributes)?;
        let mut exposed=[false;2];
        for annotation in class.annotations(&field.attributes) {
            if class.utf8(annotation.type_index)?=="Lcom/google/gson/annotations/Expose;"{
                exposed=[true;2];
                for element in &annotation.elements{
                    if let AnnotationElement::Boolean{const_value_index}=element.value{
                        let writing=class.utf8(element.name_index)?=="serialize";
                        exposed[usize::from(writing)]=*class.file.constant_pool.try_get_integer(const_value_index).map_err(|e|syntax(e.to_string()))?!=0;
                    }
                }
            }
            if let (Some(name), _) = serialized_names(class, annotation)? {
                property = name.to_owned();
            }
        }
        let descriptor = class.utf8(field.descriptor_index)?;
        let ty = class.generic_signature(&field.attributes).unwrap_or(descriptor);
        fields.push(Field {
            exposed,
            flags:field.access_flags.bits(),
            key: format!("{}.{name}", class.name),
            property,
            ty: ty.into(),
            descriptor: descriptor.into(),
            adapter,
            null_safe,
        });
    }
    Ok(fields)
}

fn primitive(ty: &str, data: &Json) -> Result<Option<Value>> {
    use Value::{Double, Float, Int, Long};
    let number = || data.as_f64().or_else(|| data.as_str()?.parse().ok()).ok_or_else(|| syntax("expected a number"));
    let integer = || {
        if let Some(value) = data.as_i64().or_else(|| data.as_str()?.parse().ok()) { return Ok(value); }
        let n = number()?;
        if n.fract() == 0.0 && n >= i64::MIN as f64 && n < -(i64::MIN as f64) { Ok(n as i64) }
        else { Err(syntax("expected an integer")) }
    };
    let value = match ty {
        "Z" | "boolean" | "java/lang/Boolean" => data.as_bool()
            .or_else(|| data.as_str().map(|s| s.eq_ignore_ascii_case("true"))).ok_or_else(|| syntax("expected a boolean"))?.into(),
        "C" | "char" | "java/lang/Character" => {
            let mut chars = data.as_str().ok_or_else(|| syntax("expected a character"))?.encode_utf16();
            let unit = chars.next().ok_or_else(|| syntax("empty character"))?;
            if chars.next().is_some() { return Err(syntax("expected one character")); }
            Int(i32::from(unit))
        }
        "B" | "byte" | "java/lang/Byte" => Int(i32::from(integer()? as i8)),
        "S" | "short" | "java/lang/Short" => Int(i32::from(integer()? as i16)),
        "I" | "int" | "java/lang/Integer" => Int(integer()?.try_into().map_err(|_| syntax("integer overflow"))?),
        "J" | "long" | "java/lang/Long" => Long(integer()?),
        "F" | "float" | "java/lang/Float" => Float(number()? as f32),
        "D" | "double" | "java/lang/Double" => Double(number()?),
        _ => return Ok(None),
    };
    Ok(Some(value))
}

impl Execution<'_> {
    fn mapped_fields(&mut self, class: Arc<Class>,gson:Value) -> Result<Vec<Field>> {
        let policy=self.text(self.field(gson,"namingPolicy")).unwrap_or_default().to_owned();
        let version = self.field(gson, "version");
        let modifiers=self.field(gson,"modifiers").int().map_or((FieldAccessFlags::STATIC|FieldAccessFlags::TRANSIENT).bits(),|v|v as u16);
        let mut result = fields(&class, &policy, version,modifiers)?;
        let mut current = class;
        for _ in 0..64 {
            let Some(parent) = &current.parent else { break };
            let Some(ty) = self.vm.classes.find(current.owner, parent)? else { break };
            result.extend(fields(&ty, &policy, version,modifiers)?);
            current = ty;
        }
        self.charge(result.len())?;
        Ok(result)
    }

    pub(super) fn gson_object(&mut self,gson:Value,value:Value,class:Arc<Class>,depth:usize)->Result<Value>{
        if version_excluded(&class, &class.file.attributes, self.field(gson, "version"))? || self.gson_skip(gson,true,&class.name,None)?{return self.json_element(Json::Null,0);}
        let serialize_nulls=self.field(gson,"serializeNulls").truth();
        let owner=class.owner;
        let mut pairs=Vec::new();
        for field in self.mapped_fields(class,gson)?{
            let input=self.object(value)?.get(&field.key).unwrap_or_else(||Value::zero(&field.descriptor));
            if input==value||input==Value::Null&&!serialize_nulls||field.excluded(self,gson,true)?{continue;}
            let element=match field.descriptor.as_str(){
                "Z"=>self.json_element(input.truth().into(),0)?,
                "C"=>{let text=self.describe(input,"C")?;self.json_element(text.into(),0)?}
                _=>{
                    let ty=self.generic_type(owner,&field.ty)?;
                    self.gson_tree(gson,input,ty,depth+1)?
                }
            };
            if !serialize_nulls&&self.vm.heap.class(element)?==super::gson::NULL{continue;}
            let key=self.string(field.property)?;
            pairs.push((key,element));
        }
        self.allocate(super::gson::OBJECT,Data::Map(pairs))
    }

    pub(super) fn encode_fields(&mut self, value: Value, depth: usize) -> Result<Json> {
        let obj = self.object(value)?;
        let (owner, ty) = (obj.owner, Arc::clone(&obj.class));
        let class = self.vm.classes.find(owner, &ty)?
            .ok_or_else(|| Fault::invalid(format!("unsupported data type {ty}")))?;
        if class.file.access_flags.contains(ClassAccessFlags::ENUM) {
            return Ok(self.describe(value, "")?.into());
        }
        let mut result = serde_json::Map::new();
        for field in self.mapped_fields(class,Value::Null)? {
            let input = self.object(value)?.get(&field.key).unwrap_or_else(|| Value::zero(&field.descriptor));
            if input == Value::Null || input == value { continue; }
            let data = match field.descriptor.as_str() {
                "Z" => input.truth().into(),
                "C" => self.describe(input, "C")?.into(),
                _ => self.encode_nested(input, depth,false)?,
            };
            if result.insert(field.property, data).is_some() { return Err(syntax("duplicate field")); }
        }
        Ok(Json::Object(result))
    }

    pub(super) fn gson_number(&mut self,gson:Value,method:&str,data:Json)->Result<Value>{
        let text=match data{
            Json::String(text)=>text,
            Json::Number(number)=>number.to_string(),
            _=>return Err(syntax("expected a number"))
        };
        let policy=self.field(gson,method);
        let default=if method=="setNumberToNumberStrategy"{"LAZILY_PARSED_NUMBER"}else{"DOUBLE"};
        let mode=self.text(policy).unwrap_or(default);
        if mode=="LONG_OR_DOUBLE"&&let Ok(n)=text.parse::<i64>(){return self.boxed("java/lang/Long",Value::Long(n));}
        match mode{
            "BIG_DECIMAL"|"LAZILY_PARSED_NUMBER"=>{
                let value=self.new_object(super::decimal::DECIMAL)?;
                let input=self.string(text)?;
                self.virtual_call(value,"<init>","(Ljava/lang/String;)V",&[input])?;
                Ok(value)
            }
            "DOUBLE"|"LONG_OR_DOUBLE"=>self.boxed("java/lang/Double",Value::Double(text.parse().map_err(|_|syntax("expected a double"))?)),
            _=>Err(syntax("unsupported numeric conversion"))
        }
    }

    pub(super) fn decode_typed(&mut self, gson:Value, data: Json, signature: &str, depth: usize) -> Result<Value> {
        self.decode_adapted(gson,data,signature,depth,None)
    }

    fn annotated_adapter(&mut self,gson:Value,name:&str,key:&str,signature:&str)->Result<Value>{
        let cache=format!("jsonAdapter:{key}");
        let mut adapter=self.field(gson,&cache);
        if adapter==Value::Null{
            adapter=self.construct(name)?;
            if self.is_instance(adapter,"com/google/gson/TypeAdapterFactory")?{
                let ty=self.generic_type(self.owner,signature)?;
                let token=self.new_object(super::gson::TOKEN)?;
                self.token_type(token,ty)?;
                adapter=self.create_gson_adapter(adapter,gson,token)?;
            }
            self.put(gson,&cache,adapter)?;
        }
        Ok(adapter)
    }

    pub(super) fn decode_adapted(&mut self,gson:Value,data:Json,signature:&str,depth:usize,custom:Option<Value>)->Result<Value>{
        if depth > 64 { return Err(syntax("JSON nesting exceeds 64")); }
        self.charge(1)?;
        if data.is_null()&&custom.unwrap_or_default()==Value::Null { return Ok(Value::Null); }
        let sig = signature.trim_start_matches(['+', '-']);
        let name = sig.strip_prefix('L').and_then(|s| s.strip_suffix(';')).unwrap_or(sig);
        let (ty, params) = name.split_once('<').unwrap_or((name, ""));
        let ty=super::PRIMITIVES.iter().find(|p|p.1==ty).map_or(ty,|p|p.0);
        let mut adapter=custom.unwrap_or_else(||{
            let exact=self.field(gson,&format!("adapter:{sig}"));
            if exact!=Value::Null{exact}else{self.field(gson,&format!("adapter:{ty}"))}
        });
        if custom.is_none()&&adapter==Value::Null&&!sig.starts_with('[')&&ty.contains('/')&&let Some(class)=self.vm.classes.find(self.owner,ty)?
            &&let (Some(name),null_safe)=json_adapter(&class,&class.file.attributes)?{
            if null_safe&&data.is_null(){return Ok(Value::Null);}
            let descriptor;
            let target=if sig.ends_with(';'){sig}else{descriptor=format!("L{ty};");&descriptor};
            adapter=self.annotated_adapter(gson,&name,target,target)?;
        }
        if adapter!=Value::Null&&self.is_instance(adapter,super::gson::ADAPTER)?{
            let input=self.json_element(data,depth as u32)?;
            return self.read_adapter(adapter,input);
        }
        if adapter!=Value::Null && self.is_instance(adapter,"com/google/gson/JsonDeserializer")?{
            let input=self.json_element(data,depth as u32)?;
            let target=if params.is_empty(){self.vm.heap.class_object(self.owner,ty)?}else{self.generic_type(self.owner,sig)?};
            let context=self.new_object("com/google/gson/JsonDeserializationContext")?;
            self.put(context,"gson",gson)?;
            self.put(context,"depth",Value::Int(depth as i32))?;
            return self.virtual_call(adapter,"deserialize",
                "(Lcom/google/gson/JsonElement;Ljava/lang/reflect/Type;Lcom/google/gson/JsonDeserializationContext;)Ljava/lang/Object;",
                &[input,target,context]);
        }
        if let Some(item) = sig.strip_prefix('[') {
            let Json::Array(items) = data else { return Err(syntax("expected an array")) };
            let values = items.into_iter().map(|v| self.decode_typed(gson,v, item, depth + 1)).collect::<Result<Vec<_>>>()?;
            let bytes = if item == "B" {
                Data::Bytes(values.into_iter().map(|v| v.int().map(|n| n as u8)).collect::<Result<_>>()?)
            } else { Data::Values(values) };
            return self.allocate(sig, bytes);
        }
        let mut args = type_sequence(params);
        if ty == OBJECT || ty.is_empty() || ty == "*" || ty.starts_with('T') && ty.ends_with(';') {
            return self.gson_untyped(gson,data,depth);
        }
        if matches!(ty,"com/google/gson/JsonElement"|"com/google/gson/JsonArray"|"com/google/gson/JsonObject"|"com/google/gson/JsonPrimitive"){
            let element=self.json_element(data,depth as u32)?;
            if ty!="com/google/gson/JsonElement"&&self.vm.heap.class(element)?!=ty{return Err(syntax("wrong JSON element type"));}
            return Ok(element);
        }
        if ty=="java/lang/Number"{
            return self.gson_number(gson,"setNumberToNumberStrategy",data);
        }
        if let Some(value) = primitive(ty, &data)? {
            return if ty.starts_with("java/lang/") { self.boxed(ty, value) } else { Ok(value) };
        }
        if ty == "java/lang/String" {
            return match data {
                Json::String(s) => self.string(s),
                Json::Number(_) | Json::Bool(_) => self.string(data.to_string()),
                _ => Err(syntax("expected a string")),
            };
        }
        if matches!(ty,super::uri::URL|super::uri::URI){
            let text=data.as_str().ok_or_else(||syntax("expected an address string"))?;
            if text=="null"{return Ok(Value::Null);}
            let input=self.string(text)?;
            let result=self.new_object(ty)?;
            self.uri_api(Member::new(ty,"<init>","(Ljava/lang/String;)V"),result,&[input])?;
            return Ok(result);
        }
        if ty=="java/util/Date"&&self.field(gson,"dateFormat")!=Value::Null{
            let input=data.as_str().ok_or_else(||syntax("expected date string"))?;
            let spec=self.text(self.field(gson,"dateFormat"))?;
            let fields=jiff::fmt::strtime::parse(spec,input).map_err(|_|syntax("invalid date"))?;
            let date=fields.to_zoned().or_else(|_|fields.to_datetime()?.to_zoned(jiff::tz::TimeZone::system())).map_err(|_|syntax("invalid date"))?;
            return self.date_value(ty,date.timestamp().as_millisecond());
        }
        if ty == "java/util/UUID" {
            let id = data.as_str().and_then(calcite_java_core::uuid::uuid_from_string)
                .ok_or_else(|| syntax("expected a UUID"))?;
            return self.uuid(id);
        }
        if ty.starts_with("java/util/") {
            match data {
                input @ (Json::Object(_)|Json::Array(_)) if ty.ends_with("Map") => {
                    let key = args.next().unwrap_or("java/lang/String");
                    let item = args.next().unwrap_or(OBJECT);
                    let class = if ty == "java/util/Map" { "java/util/LinkedHashMap" } else { ty };
                    let result=self.allocate(class,Data::Map(Vec::new()))?;
                    let mut add=|k:Json,v:Json|->Result<()>{
                        let k=self.decode_typed(gson,k,key,depth+1)?;
                        let v=self.decode_typed(gson,v,item,depth+1)?;
                        let len=self.pairs(result)?.len();
                        self.map_put(result,k,v)?;
                        if len==self.pairs(result)?.len(){return Err(syntax("duplicate map key"));}
                        Ok(())
                    };
                    match input{
                        Json::Object(entries)=>for (k,v) in entries{add(k.into(),v)?;},
                        Json::Array(items)=>for entry in items{
                            let Json::Array(pair)=entry else{return Err(syntax("expected map entry"))};
                            let [k,v]=<[Json;2]>::try_from(pair).map_err(|_|syntax("expected two elements in map entry"))?;
                            add(k,v)?;
                        },
                        _=>unreachable!()
                    }
                    return Ok(result);
                }
                Json::Array(items) => {
                    let item = args.next().unwrap_or(OBJECT);
                    let values = items.into_iter().map(|v| self.decode_typed(gson,v, item, depth + 1)).collect::<Result<_>>()?;
                    return if ty.ends_with("Set") { self.set(values) } else { self.list(values) };
                }
                other => return self.decode_data(other, "java/util/LinkedHashMap"),
            }
        }
        if ty == IDENTIFIER {
            return self.named(IDENTIFIER, &decode_identifier(&data)?);
        }
        if ty == RESOURCE_KEY {
            return self.resource_key(&decode_identifier(&data["registryName"])?, &decode_identifier(&data["identifier"])?);
        }
        if crate::api::enum_class(ty){
            let Some(name)=data.as_str()else{return Ok(Value::Null);};
            let desc=format!("(Ljava/lang/String;)L{ty};");
            let value=self.string(name)?;
            return match self.invoke(Member::new(ty,"valueOf",&desc),None,&[value],false){
                Err(e) if e.class=="java/lang/IllegalArgumentException"=>Ok(Value::Null),
                result=>result,
            };
        }
        let Some(class) = self.vm.classes.find(self.owner, ty)? else {
            return Err(syntax(format!("unsupported target class {ty}")));
        };
        if class.file.access_flags.contains(ClassAccessFlags::ENUM) {
            let name = data.as_str().ok_or_else(|| syntax("expected an enum name"))?;
            self.initialize(&class)?;
            let mut constants = Vec::new();
            for field in &class.file.fields {
                if !field.access_flags.contains(FieldAccessFlags::ENUM) { continue; }
                let key = class.utf8(field.name_index)?;
                let Some(&value) = self.vm.classes.runtime[class.slot].statics.get(key) else { continue };
                if value == Value::Null { continue; }
                if self.text(self.field(value, "name"))? == name { return Ok(value); }
                for annotation in class.annotations(&field.attributes) {
                    let (primary, aliases) = serialized_names(&class, annotation)?;
                    if primary == Some(name) || aliases.contains(&name) { return Ok(value); }
                }
                constants.push(value);
            }
            for value in constants {
                let text = self.virtual_call(value, "toString", "()Ljava/lang/String;", &[])?;
                if text != Value::Null && self.text(text)? == name { return Ok(value); }
            }
            return Ok(Value::Null);
        }
        if version_excluded(&class, &class.file.attributes, self.field(gson, "version"))? || self.gson_skip(gson,false,ty,None)?{return Ok(Value::Null);}
        let Json::Object(mut map) = data else { return Err(syntax("expected an object")) };
        let result = if class.method("<init>", "()V").is_some() { self.construct(ty)? }
            else { self.new_object(ty)? };
        for field in self.mapped_fields(class,gson)? {
            if field.excluded(self,gson,false)?{continue;}
            let Some(input) = map.remove(&field.property) else { continue };
            if input.is_null() && field.descriptor.len() == 1 { continue; }
            let mut adapter=Value::Null;
            if let Some(name)=&field.adapter&&(!field.null_safe||!input.is_null()){
                adapter=self.annotated_adapter(gson,name,&field.key,&field.ty)?;
            }
            let mut value = self.decode_adapted(gson,input, &field.ty, depth + 1,(adapter!=Value::Null).then_some(adapter))?;
            if field.descriptor.len()==1{
                if value==Value::Null{continue;}
                value=self.adapt(value,&field.descriptor)?;
            }
            self.put(result, &field.key, value)?;
        }
        Ok(result)
    }
}
