use serde_json::Value as Json;
use crate::api::registry::game::{IDENTIFIER, RESOURCE_KEY};
use crate::vm::{Data, Execution, Fault, Result, Value};

const DEPTH: usize = 64;
pub(super) const OBJECT:&str="org/json/simple/JSONObject";
pub(super) const ARRAY:&str="org/json/simple/JSONArray";
pub(super) const PARSER:&str="org/json/simple/parser/JSONParser";
pub(super) const JSON_VALUE:&str="org/json/simple/JSONValue";

pub(super) fn simple_base(class:&str)->Option<&'static str>{
    match class{OBJECT=>Some("java/util/HashMap"),ARRAY=>Some("java/util/ArrayList"),_=>None}
}

#[derive(Clone,Copy)]
enum Decode{
    Plain,
    Configuration,
    Gson(Value),
}

impl Execution<'_> {
    pub(super) fn simple_json(&mut self,m:crate::vm::Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match (m.class,m.name){
            (PARSER,"<init>"|"reset")=>{
                let source=args.first().copied().unwrap_or(Value::Null);
                self.put(this,"source",source)?;
                Value::Null
            }
            (PARSER|JSON_VALUE,"parse"|"parseWithException") if args.len()==1=>{
                let source=args[0];
                let bytes=if self.vm.heap.class(source)?=="java/lang/String"{self.text(source)?.as_bytes().to_vec()}else{self.remaining_bytes(source)?};
                match serde_json::from_slice(&bytes){
                    Ok(json)=>self.decode_data(json,OBJECT)?,
                    Err(_) if m.class==JSON_VALUE&&m.name=="parse"=>Value::Null,
                    Err(error)=>return Err(Fault::new("org/json/simple/parser/ParseException",error.to_string())),
                }
            }
            (OBJECT|ARRAY|JSON_VALUE,"toString"|"toJSONString"|"writeJSONString")=>{
                let item=if this==Value::Null{super::arg(args,0)?}else{this};
                let json=self.encode_data(item)?.to_string();
                if m.name=="writeJSONString"{
                    self.stream_write(super::arg(args,usize::from(this==Value::Null))?,json.as_bytes())?;
                    Value::Null
                }else{self.string(json)?}
            }
            _=>if let Some(base)=simple_base(m.class){
                return self.library(crate::vm::Member::new(base,m.name,m.descriptor),this,args);
            }else{return Ok(None)},
        };
        Ok(Some(value))
    }

    pub(super) fn gson_untyped(&mut self,gson:Value,data:Json,depth:usize)->Result<Value>{
        self.decode_nested(data,"java/util/LinkedHashMap",DEPTH.saturating_sub(depth),Decode::Gson(gson))
    }

    pub(crate) fn decode_data(&mut self, data: Json, map_class: &str) -> Result<Value> {
        self.decode_nested(data,map_class,DEPTH,Decode::Plain)
    }

    pub(crate) fn decode_configuration(&mut self,data:Json,map_class:&str)->Result<Value>{
        self.decode_nested(data,map_class,DEPTH,Decode::Configuration)
    }

    fn decode_nested(&mut self, data: Json, map_class: &str, depth: usize,mode:Decode) -> Result<Value> {
        if depth == 0 { return Err(Fault::invalid("data nesting exceeds 64")); }
        self.charge(1)?;
        match data {
            Json::Null => Ok(Value::Null),
            Json::String(s) => self.string(s),
            Json::Bool(b) => self.boxed("java/lang/Boolean", b.into()),
            Json::Number(number) => {
                if let Decode::Gson(gson)=mode{return self.gson_number(gson,"setObjectToNumberStrategy",Json::Number(number));}
                if let Some(n) = number.as_i64() {
                    if map_class==OBJECT{return self.boxed("java/lang/Long",Value::Long(n));}
                    match i32::try_from(n) {
                        Ok(n) => self.boxed("java/lang/Integer", Value::Int(n)),
                        Err(_) => self.boxed("java/lang/Long", Value::Long(n)),
                    }
                } else {
                    self.boxed("java/lang/Double", Value::Double(number.as_f64().unwrap_or_default()))
                }
            }
            Json::Array(items) => {
                let nested=if map_class==OBJECT{OBJECT}else{"java/util/LinkedHashMap"};
                let values = items.into_iter().map(|item| self.decode_nested(item, nested, depth - 1,mode))
                    .collect::<Result<Vec<_>>>()?;
                if map_class==OBJECT{self.allocate(ARRAY,Data::Values(values))}else{self.list(values)}
            }
            Json::Object(map) => {
                let typed=matches!(mode,Decode::Configuration)&&map.get("==").is_some_and(Json::is_string);
                let map_class=if typed {"java/util/LinkedHashMap"}else{map_class};
                let mut pairs = Vec::with_capacity(map.len());
                for (key, item) in map {
                    let key = self.string(key)?;
                    pairs.push((key, self.decode_nested(item, map_class, depth - 1,mode)?));
                }
                let value=self.allocate(map_class, Data::Map(pairs))?;
                if typed { self.deserialize_config(value,None) }else{Ok(value)}
            }
        }
    }

    pub(crate) fn encode_data(&mut self, value: Value) -> Result<Json> {
        self.encode_nested(value, DEPTH,false)
    }

    pub(crate) fn encode_configuration(&mut self,value:Value)->Result<Json>{
        self.encode_nested(value,DEPTH,true)
    }

    pub(super) fn encode_nested(&mut self, value: Value, depth: usize,bukkit:bool) -> Result<Json> {
        if depth == 0 { return Err(Fault::invalid("cyclic or deeply nested data")); }
        self.charge(1)?;
        let data = match value {
            Value::Null => Json::Null,
            Value::Int(n) => n.into(),
            Value::Long(n) => n.into(),
            Value::Float(n) => n.into(),
            Value::Double(n) => n.into(),
            Value::Ref(_) => {
                if bukkit&&let Some(map)=self.serialize_config(value)?{
                    return self.encode_nested(map,depth-1,true);
                }
                let object = self.object(value)?;
                if object.class.as_ref() == "com/google/gson/JsonNull" { return Ok(Json::Null); }
                match &object.data {
                    Data::Id(id) if object.class.as_ref() == "java/util/UUID" => calcite_java_core::uuid::uuid_to_string(*id).into(),
                    Data::Bytes(items) => Json::Array(items.iter().map(|&b| Json::from(b as i8)).collect()),
                    Data::Text(s) if !bukkit && object.class.as_ref() == IDENTIFIER => {
                        let (namespace, path) = s.split_once(':').unwrap_or(("minecraft", s));
                        serde_json::json!({"namespace": namespace, "path": path})
                    }
                    Data::Text(_) if !bukkit && object.class.as_ref() == RESOURCE_KEY => {
                        let registry = self.encode_nested(self.field(value, "registry"), depth - 1, false)?;
                        let id = self.encode_nested(self.field(value, "id"), depth - 1, false)?;
                        serde_json::json!({"registryName": registry, "identifier": id})
                    }
                    Data::Text(s) => {
                        let text = s.clone();
                        self.charge(text.len())?;
                        text.into()
                    }
                    Data::PackedArray(items) => Json::Array(items.values()?.into_iter()
                        .map(|v| self.encode_nested(v, depth - 1,bukkit)).collect::<Result<_>>()?),
                    Data::Values(items) => Json::Array(items.clone().into_iter()
                        .map(|v| self.encode_nested(v, depth - 1,bukkit)).collect::<Result<_>>()?),
                    Data::Map(pairs) => {
                        let mut map = serde_json::Map::new();
                        for (k, v) in pairs.clone() {
                            let key = self.describe(k, "")?;
                            self.charge(key.len())?;
                            map.insert(key, self.encode_nested(v, depth - 1,bukkit)?);
                        }
                        Json::Object(map)
                    }
                    _ if object.class.as_ref() == "java/lang/Boolean" => self.field(value, "value").truth().into(),
                    _ if object.get("value").is_some() => self.encode_nested(self.field(value, "value"), depth - 1,bukkit)?,
                    _ => self.encode_fields(value, depth - 1)?,
                }
            }
        };
        Ok(data)
    }
}
