use serde_json::Value as Json;
use crate::vm::{Data, Execution, Fault, Result, Value};

const DEPTH: usize = 64;

#[derive(Clone,Copy)]
enum Decode{
    Plain,
    Configuration,
    Gson(Value),
}

impl Execution<'_> {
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
                    match i32::try_from(n) {
                        Ok(n) => self.boxed("java/lang/Integer", Value::Int(n)),
                        Err(_) => self.boxed("java/lang/Long", Value::Long(n)),
                    }
                } else {
                    self.boxed("java/lang/Double", Value::Double(number.as_f64().unwrap_or_default()))
                }
            }
            Json::Array(items) => {
                let values = items.into_iter().map(|item| self.decode_nested(item, "java/util/LinkedHashMap", depth - 1,mode))
                    .collect::<Result<Vec<_>>>()?;
                self.list(values)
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
                    Data::Text(s) => {
                        let text = s.clone();
                        self.charge(text.len())?;
                        text.into()
                    }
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
