use calcite_nbt::Compound;

use crate::java::arg;
use crate::Message;
use crate::vm::{Execution, Member, Result, Value};

const MANAGER:&str="io/papermc/paper/datapack/DatapackManager";
const PACK:&str="io/papermc/paper/datapack/Datapack";
const SOURCE:&str="io/papermc/paper/datapack/DatapackSource";
pub(super) const COMPATIBILITY:&str="io/papermc/paper/datapack/Datapack$Compatibility";
pub(super) const COMPATIBILITIES:[&str;4]=["TOO_OLD","TOO_NEW","UNKNOWN","COMPATIBLE"];

pub(super) fn native(class:&str)->bool{
    matches!(class,MANAGER|PACK|SOURCE)
}

impl Execution<'_>{
    fn data_pack_entry(&self,id:&str)->Result<Option<Compound>>{
        Ok(self.server()?.data_packs().into_iter().find(|pack|pack.string("id")==Some(id)))
    }

    fn data_pack_values(&mut self,enabled_only:bool)->Result<Value>{
        let mut values=Vec::new();
        for pack in self.server()?.data_packs(){
            if enabled_only&&pack.boolean("enabled")!=Some(true){continue;}
            let id=pack.string("id").unwrap_or_default();
            values.push(self.named(PACK,id)?);
        }
        let list=self.list(values)?;
        self.put(list,"immutable",true.into())?;
        Ok(list)
    }

    pub(super) fn datapack_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (_,"getDatapackManager") if !native(m.class)=>self.named(MANAGER,"server")?,
            (MANAGER,"refreshPacks")=>{self.server_mut()?.refresh_data_packs();Value::Null}
            (MANAGER,"getPacks"|"getEnabledPacks")=>self.data_pack_values(m.name=="getEnabledPacks")?,
            (MANAGER,"getPack")=>{
                let id=self.text(first()?)?.to_owned();
                if self.data_pack_entry(&id)?.is_some(){self.named(PACK,&id)?}else{Value::Null}
            }
            (PACK,"getName")=>self.string(self.text(this)?.to_owned())?,
            (PACK,"isRequired")=>(self.text(this)?=="vanilla").into(),
            (PACK,"setEnabled")=>{
                let id=self.text(this)?.to_owned();
                self.server_mut()?.set_data_pack_enabled(&id,first()?.truth());
                Value::Null
            }
            (PACK,_)=>{
                let id=self.text(this)?.to_owned();
                let Some(pack)=self.data_pack_entry(&id)? else{return Ok(None)};
                match m.name{
                    "isEnabled"=>(pack.boolean("enabled")==Some(true)).into(),
                    "getTitle"|"getDescription"=>{
                        let key=if m.name=="getTitle"{"title"}else{"description"};
                        let message=pack.get(key).map(Message::from_tag).unwrap_or_default();
                        self.component(message)?
                    }
                    "getCompatibility"=>self.enum_value(COMPATIBILITY,if pack.boolean("compatible")==Some(true){"COMPATIBLE"}else{"UNKNOWN"})?,
                    "getSource"=>self.named(SOURCE,pack.string("source").unwrap_or("world"))?,
                    "getRequiredFeatures"=>{
                        let mut flags=Vec::new();
                        for name in pack.list("features").unwrap_or_default(){
                            if let calcite_nbt::Tag::String(name)=name{flags.push(self.named(super::features::FLAG,name)?);}
                        }
                        self.set(flags)?
                    }
                    _=>return Ok(None),
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
