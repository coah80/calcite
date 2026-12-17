use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(in crate::api) const PROFILE:&str="com/destroystokyo/paper/profile/PlayerProfile";
pub(in crate::api) const API_PROFILE:&str="org/bukkit/profile/PlayerProfile";
pub(in crate::api) const PROPERTY:&str="com/destroystokyo/paper/profile/ProfileProperty";

impl Execution<'_>{
    pub(super) fn profile_property(&self,profile:Value,name:&str)->Result<Option<usize>>{
        let set=self.field(profile,"properties");
        Ok(self.vm.heap.values(set)?.iter().position(|&item|self.text(self.field(item,"name")).ok()==Some(name)))
    }

    pub(super) fn set_property(&mut self,profile:Value,property:Value)->Result<()>{
        let set=self.field(profile,"properties");
        let name=self.text(self.field(property,"name"))?;
        if let Some(index)=self.profile_property(profile,name)?{
            self.vm.heap.values_mut(set)?[index]=property;
        }else{
            self.vm.heap.append_element(set,property)?;
        }
        Ok(())
    }

    pub(super) fn complete_identity(&mut self,profile:Value,lookup:bool,online:bool)->Result<bool>{
        let mut uuid=self.field(profile,"uuid");
        let mut name=self.field(profile,"name");
        if name!=Value::Null&&(uuid==Value::Null||lookup){
            let text=self.text(name)?.to_owned();
            if let Some(id)=self.server_mut()?.profile_id(&text,online){
                uuid=self.uuid(id)?;
                self.put(profile,"uuid",uuid)?;
            }
        }
        if uuid!=Value::Null{
            let id=self.id(uuid)?;
            if name==Value::Null&&let Some(text)=self.server_mut()?.profile_name(id){
                name=self.string(text)?;
                self.put(profile,"name",name)?;
            }
            for property in self.server_mut()?.profile_properties(id){
                if self.profile_property(profile,&property.name)?.is_some(){continue;}
                let item=self.property_value(PROPERTY,property)?;
                self.set_property(profile,item)?;
            }
        }
        Ok(uuid!=Value::Null&&name!=Value::Null)
    }

    pub(in crate::api) fn new_profile(&mut self,uuid:Value,name:Value)->Result<Value>{
        let profile=self.new_object(PROFILE)?;
        let set=self.set(Vec::new())?;
        self.put(profile,"properties",set)?;
        self.put(profile,"uuid",uuid)?;
        self.put(profile,"name",name)?;
        Ok(profile)
    }

    fn profile_copy(&mut self,profile:Value)->Result<Value>{
        let clone=self.copy_object(profile,PROFILE)?;
        let properties=self.set(self.vm.heap.values(self.field(profile,"properties"))?.to_vec())?;
        self.put(clone,"properties",properties)?;
        Ok(clone)
    }

    pub(super) fn profile_identity(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let property=self.vm.heap.class(this).ok()==Some(PROPERTY);
        let value=match m.name{
            "createProfile"|"createProfileExact"|"createPlayerProfile"|"getPlayerProfile"=>{
                let (uuid,name)=if m.name=="getPlayerProfile"{
                    let id=self.id(this)?;
                    let name=self.server_mut()?.profile_name(id).map(|s|self.string(s)).transpose()?.unwrap_or_default();
                    (self.uuid(id)?,name)
                }else if args.len()==2{(first()?,arg(args,1)?)}else if m.descriptor.starts_with("(Ljava/lang/String;"){
                    (Null,first()?)
                }else{(first()?,Null)};
                if uuid==Null&&(name==Null||self.text(name)?.trim().is_empty()){
                    return Err(Fault::new("java/lang/IllegalArgumentException","player name or unique id required"));
                }
                let profile=self.new_profile(uuid,name)?;
                if m.name!="createProfileExact"{self.complete_identity(profile,false,true)?;}
                profile
            }
            "<init>" if property=>{
                self.put(this,"name",first()?)?;
                self.put(this,"value",arg(args,1)?)?;
                self.put(this,"signature",args.get(2).copied().unwrap_or_default())?;
                Null
            }
            "getValue" if property=>self.field(this,"value"),
            "getSignature" if property=>self.field(this,"signature"),
            "isSigned" if property=>(self.field(this,"signature")!=Null).into(),
            "getUniqueId"|"getId"=>self.field(this,"uuid"),
            "getName"=>self.field(this,"name"),
            "setName"|"setId"=>{
                let key=if m.name=="setName"{"name"}else{"uuid"};
                let old=self.field(this,key);
                self.put(this,key,first()?)?;
                old
            }
            "isComplete"=>(self.field(this,"name")!=Null&&self.field(this,"uuid")!=Null).into(),
            "completeFromCache"|"complete"=>{
                let cached=m.name=="completeFromCache";
                let lookup=cached&&args.len()==2&&first()?.truth();
                let online=if cached&&args.len()==1{first()?.truth()}else{args.get(1).map_or(self.server()?.online_mode(),|v|v.truth())};
                let require_textures=!cached&&args.first().is_none_or(|v|v.truth());
                (self.complete_identity(this,lookup,online)?&&(!require_textures||self.profile_property(this,"textures")?.is_some())).into()
            }
            "clone"=>self.profile_copy(this)?,
            "update"=>{
                let clone=self.profile_copy(this)?;
                self.complete_identity(clone,false,self.server()?.online_mode())?;
                self.completed_future(clone)?
            }
            "getProperties"=>self.field(this,"properties"),
            "getTextures"=>self.player_textures(this)?,
            "setTextures"=>{self.copy_textures(this,first()?)?;Null}
            "hasTextures"=>self.profile_property(this,"textures")?.is_some().into(),
            "hasProperty"=>self.profile_property(this,self.text(first()?)?)?.is_some().into(),
            "setProperty"=>{self.set_property(this,first()?)?;Null}
            "setProperties"=>{
                for item in self.iterable_items(first()?)?{self.set_property(this,item)?;}
                Null
            }
            "removeProperty"=>{
                let key=first()?;
                let name=if self.vm.heap.class(key)?==PROPERTY{self.field(key,"name")}else{key};
                if let Some(i)=self.profile_property(this,self.text(name)?)?{
                    self.vm.heap.values_mut(self.field(this,"properties"))?.remove(i);
                    true.into()
                }else{false.into()}
            }
            "clearProperties"=>{self.vm.heap.values_mut(self.field(this,"properties"))?.clear();Null}
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
