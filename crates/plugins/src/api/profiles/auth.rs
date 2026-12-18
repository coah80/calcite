use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::ProfileProperty;

pub(in crate::api) const GAME_PROFILE: &str = "com/mojang/authlib/GameProfile";
pub(in crate::api) const PROPERTY_MAP: &str = "com/mojang/authlib/properties/PropertyMap";
pub(in crate::api) const PROPERTY: &str = "com/mojang/authlib/properties/Property";

pub(in crate::api) fn native(class:&str) -> bool {
    matches!(class, GAME_PROFILE | PROPERTY_MAP | PROPERTY)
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
        let map=self.field(profile,"properties");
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

    pub(in crate::api) fn make_game_profile(&mut self,id:u128,name:String,properties:Vec<ProfileProperty>)->Result<Value>{
        let values=self.allocate(PROPERTY_MAP,Data::Map(Vec::new()))?;
        for property in properties {
            let item=self.property_value(PROPERTY,property)?;
            self.multi_add(values,self.field(item,"name"),item)?;
        }
        self.freeze_multi(values)?;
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
