use calcite_nbt::{Compound,Tag};

use super::PROPERTY;
use crate::ProfileProperty;
use crate::api::inventory::set_tag;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const PROFILE:&str="minecraft:profile";
const SOUND:&str="minecraft:note_block_sound";

impl Execution<'_>{
    fn stored_profile(&mut self,tag:&Tag)->Result<Value>{
        let (name,uuid,properties)=match tag{
            Tag::String(name)=>(Some(name.as_str()),None,None),
            Tag::Compound(fields)=>(
                fields.string("name"),
                fields.get("id").and_then(|tag|calcite_codec::uuid(tag).into_result().ok()),
                fields.list("properties"),
            ),
            _=>return Err(Fault::invalid("malformed item profile")),
        };
        let name=name.map(|s|self.string(s)).transpose()?.unwrap_or_default();
        let id=uuid.map(|id|self.uuid(id)).transpose()?.unwrap_or_default();
        let profile=self.new_profile(id,name)?;
        if let Some(properties)=properties{
            for tag in properties{
                let Tag::Compound(fields)=tag else{continue};
                if let (Some(name),Some(value))=(fields.string("name"),fields.string("value")){
                    let property=self.property_value(PROPERTY,ProfileProperty{
                        name:name.into(),
                        value:value.into(),
                        signature:fields.string("signature").map(str::to_owned),
                    })?;
                    let set=self.field(profile,"properties");
                    self.vm.heap.append_element(set,property)?;
                }
            }
        }
        Ok(profile)
    }

    fn profile_tag(&self,profile:Value)->Result<Tag>{
        let mut data=Compound::new();
        let id=self.field(profile,if self.vm.heap.class(profile)?==super::auth::GAME_PROFILE{"id"}else{"uuid"});
        let name=self.field(profile,"name");
        if id!=Value::Null{data.insert("id".into(),Tag::from_uuid(self.id(id)?));}
        if name!=Value::Null{data.insert("name".into(),Tag::String(self.text(name)?.to_owned()));}
        let properties=self.profile_values(profile)?;
        if properties.len()>16{return Err(Fault::invalid("too many item profile properties"));}
        if !properties.is_empty(){
            let properties=properties.into_iter().map(|property|{
                let mut entry=Compound::new();
                entry.insert("name".into(),Tag::String(property.name));
                entry.insert("value".into(),Tag::String(property.value));
                if let Some(signature)=property.signature{entry.insert("signature".into(),Tag::String(signature));}
                Tag::Compound(entry)
            }).collect();
            data.insert("properties".into(),Tag::List(properties));
        }
        Ok(Tag::Compound(data))
    }

    pub(in crate::api) fn skull_meta(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Option<Value>>{
        use Value::Null;
        let value=match m.name{
            "hasOwner"=>data.contains_key(PROFILE).into(),
            "getNoteBlockSound"=>data.string(SOUND).map(|name|self.key(name)).transpose()?.unwrap_or_default(),
            "setNoteBlockSound"=>{
                let sound=arg(args,0)?;
                let tag=if sound==Null{None}else{Some(Tag::String(self.text(sound)?.to_owned()))};
                set_tag(data,SOUND,tag);
                self.set_item_data(this,data)?;
                Null
            }
            "getPlayerProfile"|"getOwnerProfile"|"getOwner"|"getOwningPlayer"=>{
                let Some(tag)=data.get(PROFILE) else{return Ok(Some(Null))};
                let profile=self.stored_profile(tag)?;
                let name=self.field(profile,"name");
                match m.name{
                    "getOwner"=>name,
                    "getOwningPlayer"=>{
                        let id=self.field(profile,"uuid");
                        let name=self.text(name).ok().map(str::to_owned);
                        let id=if id!=Null{Some(self.id(id)?)}else if let Some(name)=name.as_deref(){
                            self.server_mut()?.profile_id(name,false)
                        }else{None};
                        if let Some(id)=id{self.offline_profile(id,name)?}else{Null}
                    }
                    _=>profile,
                }
            }
            "setOwnerProfile"|"setPlayerProfile"|"setOwningPlayer"|"setOwner"=>{
                let owner=arg(args,0)?;
                let tag=if owner==Null{None}else{
                    let profile=match m.name{
                        "setOwner"=>{
                            if self.text(owner)?.encode_utf16().count()>16{return Ok(Some(false.into()));}
                            let profile=self.new_profile(Null,owner)?;
                            self.complete_identity(profile,false,true)?;
                            profile
                        }
                        "setOwningPlayer"=>{
                            let id=self.uuid(self.id(owner)?)?;
                            let profile=self.new_profile(id,self.field(owner,"profileName"))?;
                            self.complete_identity(profile,false,true)?;
                            profile
                        }
                        _=>owner,
                    };
                    Some(self.profile_tag(profile)?)
                };
                set_tag(data,PROFILE,tag);
                self.set_item_data(this,data)?;
                if m.result()=="Z"{true.into()}else{Null}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
