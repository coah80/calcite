use std::collections::HashMap;

use super::{entities,location::{BLOCK,CHUNK},profiles::OFFLINE,worlds::WORLD};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const VALUE:&str="org/bukkit/metadata/MetadataValue";
const ADAPTER:&str="org/bukkit/metadata/MetadataValueAdapter";
const FIXED:&str="org/bukkit/metadata/FixedMetadataValue";
const LAZY:&str="org/bukkit/metadata/LazyMetadataValue";
pub(super) const STRATEGY:&str="org/bukkit/metadata/LazyMetadataValue$CacheStrategy";

#[derive(Clone,Copy,Eq,PartialEq,Hash)]
enum Holder{
    Entity(u128),
    World(usize),
    Block(usize,[i32;3]),
    Chunk(usize,i32,i32),
}

#[derive(Default)]
pub(super) struct Metadata {
    values:HashMap<(Holder,String),Vec<(usize,Value)>>,
}

impl Metadata{
    pub fn remove(&mut self,owner:usize){
        self.values.retain(|_,values|{
            values.retain(|(id,_)|*id!=owner);
            !values.is_empty()
        });
    }

    pub fn roots(&self,roots:&mut Vec<Value>){
        roots.extend(self.values.values().flatten().map(|(_,value)|*value));
    }
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        "org/bukkit/metadata/Metadatable"=>entities::is_entity(name)||matches!(name,WORLD|BLOCK|CHUNK|OFFLINE),
        VALUE|ADAPTER=>matches!(name,ADAPTER|FIXED|LAZY),
        LAZY=>name==FIXED,
        _=>false,
    }
}

impl Execution<'_>{
    fn metadata_holder(&self,this:Value)->Result<Option<Holder>>{
        Ok(Some(match self.vm.heap.class(this)?{
            WORLD=>Holder::World(self.level_index(this)?),
            BLOCK=>Holder::Block(self.level_index(self.field(this,"world"))?,self.coordinates(this)?.map(|v|v as i32)),
            CHUNK=>Holder::Chunk(self.level_index(self.field(this,"world"))?,self.field(this,"x").int()?,self.field(this,"z").int()?),
            name if self.is_entity_class(name)||name==OFFLINE=>Holder::Entity(self.id(this)?),
            _=>return Ok(None),
        }))
    }

    pub(super) fn metadata_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let Some(holder)=self.metadata_holder(this)? else{return Ok(None)};
        let key=(holder,self.text(arg(args,0)?)?.to_owned());
        let values=self.vm.bindings.metadata.values.get(&key);
        let result=match m.name{
            "hasMetadata"=>values.is_some().into(),
            "getMetadata"=>self.list(values.into_iter().flatten().map(|(_,v)|*v).collect())?,
            "removeMetadata"|"setMetadata"=>{
                let value=arg(args,1)?;
                let plugin=if m.name=="setMetadata"{self.virtual_call(value,"getOwningPlugin","()Lorg/bukkit/plugin/Plugin;",&[])?}else{value};
                if !self.is_plugin(plugin){return Err(Fault::new("java/lang/IllegalArgumentException","metadata needs an owning plugin"));}
                let owner=self.module(plugin);
                let store=&mut self.vm.bindings.metadata.values;
                if m.name=="removeMetadata"{
                    if let Some(values)=store.get_mut(&key){
                        values.retain(|(id,_)|*id!=owner);
                        if values.is_empty(){store.remove(&key);}
                    }
                }else{
                    if key.1.len()>512||store.len()>=65_536&&!store.contains_key(&key){
                        return Err(Fault::invalid("metadata limit exceeded"));
                    }
                    let entries=store.entry(key).or_default();
                    if let Some((_,old))=entries.iter_mut().find(|(id,_)|*id==owner){*old=value;}
                    else{entries.push((owner,value));}
                }
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    fn metadata_item(&mut self,this:Value)->Result<Value>{
        if let Some(cached)=self.object(this)?.get("cached"){return Ok(cached);}
        let callable=self.field(this,"evaluate");
        if callable==Value::Null{return Ok(Value::Null);}
        let value=self.virtual_call(callable,"call","()Ljava/lang/Object;",&[])?;
        if self.text(self.field(this,"strategy")).ok()!=Some("NEVER_CACHE"){self.put(this,"cached",value)?;}
        Ok(value)
    }

    pub(super) fn metadata_value(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let result=match m.name{
            "<init>" if matches!(m.class,FIXED|LAZY|ADAPTER)=>{
                let owner=arg(args,0)?;
                if owner==Null{return Err(Fault::null());}
                self.put(this,"plugin",owner)?;
                if m.class==FIXED{self.put(this,"cached",arg(args,1)?)?;}
                else if m.class==LAZY{
                    if args.len()==3{self.put(this,"strategy",arg(args,1)?)?;}
                    self.put(this,"evaluate",*args.last().ok_or_else(Fault::null)?)?;
                }
                Null
            }
            "getOwningPlugin"=>self.field(this,"plugin"),
            "value"=>self.metadata_item(this)?,
            "invalidate"=>{
                if self.field(this,"evaluate")!=Null&&self.text(self.field(this,"strategy")).ok()!=Some("CACHE_ETERNALLY"){
                    self.object_mut(this)?.fields.retain(|(key,_)|&**key!="cached");
                }
                Null
            }
            "asString"|"asBoolean"|"asByte"|"asShort"|"asInt"|"asLong"|"asFloat"|"asDouble"=>{
                let value=self.virtual_call(this,"value","()Ljava/lang/Object;",&[])?;
                if m.name=="asString"{
                    let text=if value==Null{String::new()}else{self.describe(value,"")?};
                    self.string(text)?
                }else{
                    let raw=self.field(value,"value");
                    let numeric=raw.number().ok().or_else(||self.text(value).ok()?.parse().ok()).unwrap_or_default();
                    match m.name{
                        "asBoolean"=>(value!=Null&&if let Ok(text)=self.text(value){text.eq_ignore_ascii_case("true")}else{raw==Null||numeric!=0.0}).into(),
                        "asByte"=>Int(numeric as i32 as i8 as i32),
                        "asShort"=>Int(numeric as i32 as i16 as i32),
                        "asLong"=>Value::Long(raw.long().unwrap_or(numeric as i64)),
                        "asFloat"=>Value::Float(numeric as f32),
                        "asDouble"=>Value::Double(numeric),
                        _=>Int(numeric as i32),
                    }
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
