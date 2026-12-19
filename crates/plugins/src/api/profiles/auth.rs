use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::ProfileProperty;

pub(in crate::api) const GAME_PROFILE: &str = "com/mojang/authlib/GameProfile";
pub(in crate::api) const PROPERTY_MAP: &str = "com/mojang/authlib/properties/PropertyMap";
pub(in crate::api) const PROPERTY: &str = "com/mojang/authlib/properties/Property";
const SERIALIZER: &str = "com/mojang/authlib/properties/PropertyMap$Serializer";

pub(in crate::api) fn native(class:&str) -> bool {
    matches!(class, GAME_PROFILE | PROPERTY_MAP | PROPERTY | SERIALIZER)
}

pub(in crate::api) fn assignable(name:&str,target:&str)->bool{
    name==SERIALIZER&&matches!(target,"com/google/gson/JsonSerializer"|"com/google/gson/JsonDeserializer")
}

impl Execution<'_> {
    pub(crate) fn auth_equals(&self,a:Value,b:Value)->Option<bool>{
        let class=self.vm.heap.class(a).ok()?;
        if !matches!(class,GAME_PROFILE|PROPERTY){return None;}
        if self.vm.heap.class(b).ok()!=Some(class){return Some(false);}
        let field=|object,name|self.text(self.field(object,name)).ok();
        Some(field(a,"name")==field(b,"name")&&if class==GAME_PROFILE{
            self.id(self.field(a,"id")).ok()==self.id(self.field(b,"id")).ok()&&self.profile_values(a).ok()==self.profile_values(b).ok()
        }else{field(a,"value")==field(b,"value")&&field(a,"signature")==field(b,"signature")})
    }

    pub(super) fn property_value(&mut self, class:&str, property:ProfileProperty) -> Result<Value> {
        let item=self.new_object(class)?;
        let key=self.string(property.name)?;
        let value=self.string(property.value)?;
        let signature=property.signature.map(|s|self.string(s)).transpose()?.unwrap_or_default();
        self.put(item,"name",key)?;
        self.put(item,"value",value)?;
        self.put(item,"signature",signature)?;
        Ok(item)
    }

    pub(in crate::api) fn profile_values(&self, profile:Value)->Result<Vec<ProfileProperty>> {
        self.property_map_values(self.field(profile,"properties"))
    }

    fn property_map_values(&self, map:Value)->Result<Vec<ProfileProperty>> {
        if map==Value::Null {return Ok(Vec::new());}
        let items=if self.vm.heap.class(map)?==PROPERTY_MAP{
            self.multi_pairs(map)?.into_iter().map(|(_,item)|item).collect()
        }else{self.vm.heap.values(map)?.to_vec()};
        items.into_iter().map(|item|{
            let signature=self.field(item,"signature");
            Ok(ProfileProperty{
                name:self.text(self.field(item,"name"))?.to_owned(),
                value:self.text(self.field(item,"value"))?.to_owned(),
                signature:if signature==Value::Null {None} else {Some(self.text(signature)?.to_owned())},
            })
        }).collect()
    }

    pub(in crate::api) fn game_profile(&mut self, player:Value)->Result<Value>{
        let profile=self.field(player,"gameProfile");
        if profile!=Value::Null {return Ok(profile);}
        let id=self.id(player)?;
        let name=self.server_mut()?.profile_name(id).ok_or_else(||Fault::invalid("profile unavailable"))?;
        let properties=self.server_mut()?.profile_properties(id);
        let profile=self.make_game_profile(id,name,properties)?;
        self.put(player,"gameProfile",profile)?;
        Ok(profile)
    }

    fn serialize_property_map(&mut self,map:Value)->Result<Value>{
        let entries=self.property_map_values(map)?.into_iter().map(|property|{
            let mut entry=serde_json::Map::new();
            entry.insert("name".into(),property.name.into());
            entry.insert("value".into(),property.value.into());
            if let Some(signature)=property.signature{entry.insert("signature".into(),signature.into());}
            serde_json::Value::Object(entry)
        }).collect();
        self.json_element(serde_json::Value::Array(entries),0)
    }

    fn deserialize_property_map(&mut self,json:Value)->Result<Value>{
        let text=|value:&serde_json::Value|value.as_str().map(str::to_owned);
        let mut properties=Vec::new();
        match self.encode_data(json)?{
            serde_json::Value::Object(map)=>for (name,values) in map{
                for value in values.as_array().into_iter().flatten(){
                    let value=text(value).ok_or_else(||Fault::new("com/google/gson/JsonParseException","property value is not a string"))?;
                    properties.push(ProfileProperty{name:name.clone(),value,signature:None});
                }
            },
            serde_json::Value::Array(entries)=>for entry in entries{
                let (Some(name),Some(value))=(entry.get("name").and_then(text),entry.get("value").and_then(text)) else{
                    return Err(Fault::new("com/google/gson/JsonParseException","property needs a name and value"));
                };
                properties.push(ProfileProperty{name,value,signature:entry.get("signature").and_then(text)});
            },
            _=>{}
        }
        self.property_map(properties)
    }

    fn property_map(&mut self,properties:Vec<ProfileProperty>)->Result<Value>{
        let values=self.allocate(PROPERTY_MAP,Data::Map(Vec::new()))?;
        for property in properties{
            let item=self.property_value(PROPERTY,property)?;
            self.multi_add(values,self.field(item,"name"),item)?;
        }
        self.freeze_multi(values)?;
        Ok(values)
    }

    pub(in crate::api) fn make_game_profile(&mut self,id:u128,name:String,properties:Vec<ProfileProperty>)->Result<Value>{
        let values=self.property_map(properties)?;
        let profile=self.new_object(GAME_PROFILE)?;
        let name=self.string(name)?;
        let uuid=self.uuid(id)?;
        self.put(profile,"id",uuid)?;
        self.put(profile,"name",name)?;
        self.put(profile,"properties",values)?;
        Ok(profile)
    }

    pub(in crate::api) fn auth_profile(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Null;
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name) {
            (GAME_PROFILE,"<init>")=>{
                let properties=if let Some(&map)=args.get(2){map}else{
                    let map=self.allocate(PROPERTY_MAP,Data::Map(Vec::new()))?;
                    self.freeze_multi(map)?;
                    map
                };
                self.put(this,"id",first()?)?;
                self.put(this,"name",arg(args,1)?)?;
                self.put(this,"properties",properties)?;
                Null
            }
            (PROPERTY_MAP,"<init>")=>{
                self.object_mut(this)?.data=Data::Map(Vec::new());
                if !args.is_empty(){
                    for (key,item) in self.multi_pairs(first()?)? {self.multi_add(this,key,item)?;}
                }
                self.freeze_multi(this)?;
                Null
            }
            (SERIALIZER,"<init>")=>Null,
            (SERIALIZER,"serialize")=>self.serialize_property_map(first()?)?,
            (SERIALIZER,"deserialize")=>self.deserialize_property_map(first()?)?,
            (PROPERTY_MAP,_)=>return self.guava_multimap(m,this,args,"ImmutableMultimap",false),
            (PROPERTY,"<init>")=>{
                self.put(this,"name",first()?)?;
                self.put(this,"value",arg(args,1)?)?;
                self.put(this,"signature",args.get(2).copied().unwrap_or_default())?;
                Null
            }
            (GAME_PROFILE|PROPERTY,"getName"|"name")=>self.field(this,"name"),
            (GAME_PROFILE,"getProperties"|"properties")=>self.field(this,"properties"),
            (GAME_PROFILE,"getId"|"id")=>self.field(this,"id"),
            (PROPERTY,"getValue"|"value")=>self.field(this,"value"),
            (PROPERTY,"getSignature"|"signature")=>self.field(this,"signature"),
            (PROPERTY,"hasSignature")=>(self.field(this,"signature")!=Null).into(),
            _=>return Ok(None),
        }))
    }
}
