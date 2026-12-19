use calcite_nbt::{Compound,Tag};

use super::{MAP,config_error};
use crate::Item;
use crate::vm::{Data,Execution,Result,Value};

impl Execution<'_>{
    pub(super) fn stack_map(&mut self,value:Value)->Result<Value>{
        let stack=self.item_data(value)?.clone();
        let map=self.allocate(MAP,Data::Map(Vec::new()))?;
        let id=self.string(&stack.kind)?;
        self.map_property(map,"id",id)?;
        for (key,n) in [("DataVersion",self.vm.environment.data_version),("schema_version",1),("count",stack.amount)]{
            let number=self.boxed("java/lang/Integer",Value::Int(n))?;
            self.map_property(map,key,number)?;
        }
        if !stack.encoded.is_empty(){
            let data=self.allocate(MAP,Data::Map(Vec::new()))?;
            for (key,tag) in stack.components()?.iter(){
                let value=self.string(tag.to_string())?;
                self.map_property(data,key,value)?;
            }
            self.map_property(map,"components",data)?;
        }
        Ok(map)
    }

    pub(super) fn stack_from_map(&mut self,map:Value)->Result<Value>{
        let number=|key,default|{
            let value=self.section_value(map,key);
            if value==Value::Null{Ok(default)}
            else{self.field(value,"value").int().map_err(|_|config_error(format!("invalid item {key}")))}
        };
        if number("DataVersion",0)?>self.vm.environment.data_version{return Err(config_error("item is from a newer game version"));}
        if number("schema_version",1)?!=1{return Err(config_error("unknown item schema version"));}
        let id=self.section_value(map,"id");
        let legacy=id==Value::Null;
        let id=if legacy{self.section_value(map,"type")}else{id};
        let mut data=Compound::new();
        let kind=self.text(id).map_err(|_|config_error("missing item type"))?;
        data.insert("id".into(),Tag::String(if legacy{crate::items::material_id(kind)}else{kind.to_owned()}));
        let count=number(if legacy{"amount"}else{"count"},if kind=="minecraft:air"{0}else{1})?;
        data.insert("count".into(),Tag::Int(count));
        let components=self.section_value(map,"components");
        if components!=Value::Null{
            let mut fields=Compound::new();
            for (key,value) in self.pairs(components)?{
                let raw=self.text(*value)?;
                let field=calcite_snbt::parse_snbt(raw).map_err(|error|config_error(format!("invalid item component: {error}")))?;
                fields.insert(self.text(*key)?.to_owned(),field);
            }
            data.insert("components".into(),Tag::Compound(fields));
        }
        let item=Item::from_nbt(&data)?;
        if (self.vm.environment.entry_id)("minecraft:item",&item.kind).is_none(){return Err(config_error("unknown item type"));}
        let stack=self.item_value(item)?;
        let meta=self.section_value(map,"meta");
        if meta!=Value::Null {
            let applied=self.virtual_call(stack,"setItemMeta","(Lorg/bukkit/inventory/meta/ItemMeta;)Z",&[meta])?;
            if !applied.truth(){return Err(config_error("item metadata does not match type"));}
        }
        Ok(stack)
    }
}
