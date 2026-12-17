use calcite_nbt::{Compound,Tag};

use crate::{EntitySpawn,Location};
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

impl Execution<'_>{
    pub(in crate::api) fn create_world_entity(&mut self,location:Location,kind:&str,data:Compound)->Result<Value>{
        self.charge(8_192)?;
        let uuid=calcite_java_core::uuid::random_uuid().map_err(|e|illegal(e.to_string()))?;
        let id=self.server_mut()?.next_entity_id();
        let spawn=EntitySpawn{id,uuid,kind:kind.to_owned(),location,persistent:true,data};
        if !self.server_mut()?.spawn_entity(spawn){return Err(illegal(format!("could not spawn {kind}")));}
        self.entity_value(uuid)
    }

    pub(super) fn spawn_bukkit_entity(&mut self,world:Value,m:Member<'_>,args:&[Value])->Result<Value>{
        let mut loc=self.location(arg(args,0)?)?;
        if self.level_index(world)?!=loc.world{return Err(illegal("location is in another world"));}
        let value=arg(args,1)?;
        let mut data=Compound::new();
        let kind=match m.name{
            "dropItem"|"dropItemNaturally"=>{
                let stack=self.item_data(value)?.stack().ok_or_else(||illegal("cannot drop an empty item"))?;
                data.insert("Item".into(),stack.encode());
                data.insert("PickupDelay".into(),Tag::Short(10));
                if m.name=="dropItemNaturally"{
                    for x in &mut loc.position{
                        let n=calcite_java_core::uuid::random_uuid().map_err(|e|illegal(e.to_string()))?;
                        *x+=0.25+f64::from(n as u32)*0.5/f64::from(u32::MAX);
                    }
                }
                "minecraft:item".into()
            }
            "spawnEntity"=>self.text(self.field(value,"registryKey"))?.to_owned(),
            _=>self.vm.classes.entities.spawn_type(self.text(value)?).ok_or_else(||illegal("entity type cannot be spawned by class"))?.to_owned(),
        };
        let entity=self.create_world_entity(loc,&kind,data)?;
        for (param,&callback) in m.arguments().zip(args).skip(2){
            if callback!=Value::Null&&matches!(param,"Ljava/util/function/Consumer;"|"Lorg/bukkit/util/Consumer;"){
                if let Err(error)=self.virtual_call(callback,"accept","(Ljava/lang/Object;)V",&[entity]){
                    self.discard_entity(self.id(entity)?)?;
                    return Err(error);
                }
            }
        }
        Ok(entity)
    }

    pub(super) fn dropped_entity(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let id=self.id(this)?;
        match m.name{
            "getExperience"|"setExperience"=>{
                let update=args.first().map(|v|v.int()).transpose()?;
                let Some(amount)=self.server_mut()?.orb_experience(id,update) else{return Ok(None)};
                Ok(Some(if update.is_some(){Value::Null}else{Value::Int(amount)}))
            }
            "getItemStack"|"setItemStack"=>{
                let update=args.first().map(|&value|self.item_data(value).cloned()).transpose()?;
                let Some(item)=self.server_mut()?.dropped_item(id,update.as_ref())else{return Ok(None)};
                Ok(Some(if update.is_some(){Value::Null}else{self.item_value(item)?}))
            }
            _=>Ok(None),
        }
    }
}