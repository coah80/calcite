use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use super::super::registry::{blocks::BLOCK,game::ITEM};

pub(super) const MAGIC:&str="org/bukkit/craftbukkit/util/CraftMagicNumbers";

impl Execution<'_>{
    pub(in crate::api) fn material_key(&self,material:Value)->Result<String>{
        Ok(self.text(self.field(material,"registryKey"))?.to_owned())
    }

    pub(super) fn magic_numbers(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let first=arg(args,0)?;
        if first==Value::Null{return Ok(Some(Value::Null));}
        Ok(Some(match m.name{
            "getMaterial" if matches!(self.vm.heap.class(first)?,ITEM|BLOCK)=>{
                let key=self.text(first)?.to_owned();
                self.material(&key)?
            }
            "getItem"=>{
                let key=self.material_key(first)?;
                if (self.vm.environment.entry_id)("minecraft:item",&key).is_none(){return Ok(Some(Value::Null));}
                self.named(ITEM,&key)?
            }
            "getBlock"=>{
                let key=self.material_key(first)?;
                if calcite_data::Block::from_name(&key).is_none(){return Ok(Some(Value::Null));}
                self.named(BLOCK,&key)?
            }
            _=>return Ok(None),
        }))
    }
}
