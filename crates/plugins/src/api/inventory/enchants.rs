use calcite_nbt::{Compound,Tag};
use crate::api::enchantments::ENCHANTMENT;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::material_id;

pub(super) const VALUE:&str="io/papermc/paper/datacomponent/item/ItemEnchantments";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/ItemEnchantments$Builder";

pub(super) fn component(key:&str)->bool{matches!(key,"minecraft:enchantments"|"minecraft:stored_enchantments")}

impl Execution<'_>{
    pub(super) fn enchantment_levels_map(&mut self,entries:&Compound)->Result<Value>{
        let mut values=Vec::with_capacity(entries.len());
        for (name,_) in entries.iter(){
            let key=self.registry_entry(ENCHANTMENT,&material_id(name))?;
            let level=self.boxed("java/lang/Integer",Value::Int(entries.int(name).unwrap_or_default()))?;
            values.push((key,level));
        }
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(values))?;
        self.put(map,"immutable",true.into())?;
        Ok(map)
    }

    pub(super) fn enchantments_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(entries)=tag else{return Err(Fault::new("java/lang/IllegalArgumentException","invalid enchantments"))};
        let map=self.enchantment_levels_map(entries)?;
        let pairs=self.pairs(map)?.to_vec();
        self.allocate(VALUE,Data::Map(pairs))
    }

    pub(super) fn enchantments_tag(&mut self,object:Value)->Result<Tag>{
        let mut entries=Compound::new();
        for (enchantment,level) in self.pairs(object)?.to_vec(){
            let key=self.text(self.field(enchantment,"registryKey"))?.to_owned();
            entries.insert(key,Tag::Int(self.adapt(level,"I")?.int()?));
        }
        Ok(Tag::Compound(entries))
    }

    fn add_enchantment(&mut self,builder:Value,enchantment:Value,level:Value)->Result<()>{
        if enchantment==Value::Null{return Err(Fault::null());}
        let level=self.adapt(level,"I")?.int()?;
        if !(1..=255).contains(&level){return Err(Fault::new("java/lang/IllegalArgumentException","level must be between 1 and 255"));}
        let level=self.boxed("java/lang/Integer",Value::Int(level))?;
        let key=self.field(enchantment,"registryKey");
        let mut entries=self.pairs(builder)?.to_vec();
        entries.retain(|&(existing,_)|self.field(existing,"registryKey")!=key&&existing!=enchantment);
        entries.push((enchantment,level));
        self.object_mut(builder)?.data=Data::Map(entries);
        Ok(())
    }

    pub(super) fn enchantments_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        Ok(Some(match m.name{
            "itemEnchantments" if args.is_empty()=>self.allocate(BUILDER,Data::Map(Vec::new()))?,
            "itemEnchantments"=>{
                let builder=self.allocate(BUILDER,Data::Map(Vec::new()))?;
                for (enchantment,level) in self.map_items(first()?)?{self.add_enchantment(builder,enchantment,level)?;}
                self.copy_object(builder,VALUE)?
            }
            "add"=>{self.add_enchantment(this,first()?,arg(args,1)?)?;this}
            "addAll"=>{
                for (enchantment,level) in self.map_items(first()?)?{self.add_enchantment(this,enchantment,level)?;}
                this
            }
            "build"=>self.copy_object(this,VALUE)?,
            "enchantments"=>{
                let map=self.allocate("java/util/LinkedHashMap",Data::Map(self.pairs(this)?.to_vec()))?;
                self.put(map,"immutable",true.into())?;
                map
            }
            _=>return Ok(None),
        }))
    }
}
