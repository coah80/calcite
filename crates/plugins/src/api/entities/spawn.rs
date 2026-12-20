use calcite_nbt::{Compound,Tag};

use crate::{EntitySpawn,Location};
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

impl Execution<'_>{
    pub(in crate::api) fn create_world_entity(&mut self,location:Location,kind:&str,data:Compound)->Result<Value>{
        self.spawn_configured(location,kind,data,"CUSTOM",None)
    }

    fn spawn_configured(&mut self,location:Location,kind:&str,data:Compound,reason:&str,consumer:Option<Value>)->Result<Value>{
        self.charge(8_192)?;
        let uuid=calcite_java_core::uuid::random_uuid().map_err(|e|illegal(e.to_string()))?;
        let id=self.server_mut()?.next_entity_id();
        let spawn=EntitySpawn{id,uuid,kind:kind.to_owned(),location,persistent:true,data};
        let (entity, _) = self.attach_spawn(spawn,reason,consumer)?.ok_or_else(||illegal(format!("could not spawn {kind}")))?;
        Ok(entity)
    }

    pub(in crate::api) fn attach_spawn(&mut self,spawn:EntitySpawn,reason:&str,consumer:Option<Value>)->Result<Option<(Value,bool)>>{
        let (level,id,uuid)=(spawn.location.world,spawn.id,spawn.uuid);
        if !self.server_mut()?.stage_entity(spawn){return Ok(None);}
        let result = self.configure_spawn(uuid,reason,consumer);
        let accept = result.as_ref().is_ok_and(|(_,cancelled)| !cancelled);
        let attached = self.server_mut()?.finish_spawn(level,id,uuid,accept);
        Ok(Some((result?.0,attached)))
    }

    fn configure_spawn(&mut self,uuid:u128,reason:&str,consumer:Option<Value>)->Result<(Value,bool)>{
        let entity = self.entity_value(uuid)?;
        if let Some(callback)=consumer { self.virtual_call(callback,"accept","(Ljava/lang/Object;)V",&[entity])?; }
        let class = if self.server()?.entity(uuid).is_some_and(|e| e.living) {
            Some(crate::world_events::SPAWN)
        } else if self.server()?.projectile(uuid).is_some() {
            Some(crate::world_events::LAUNCH)
        } else { None };
        if let Some(class) = class.filter(|class| self.vm.listens(class)) {
            let event = self.new_object(class)?;
            let cancelled = self.spawn_event(event, uuid, (class == crate::world_events::SPAWN).then_some(reason))?;
            return Ok((entity,cancelled));
        }
        Ok((entity,false))
    }

    pub(super) fn spawn_bukkit_entity(&mut self,world:Value,m:Member<'_>,args:&[Value])->Result<Value>{
        let mut loc=self.location(arg(args,0)?)?;
        if self.level_index(world)?!=loc.world{return Err(illegal("location is in another world"));}
        let value=arg(args,1)?;
        let mut data=Compound::new();
        let kind=match m.name{
            "spawnFallingBlock"=>{
                let id=self.state_id(value)?;
                let state=self.server()?.falling_block_state(id).ok_or_else(||illegal("invalid falling block"))?;
                data.insert("BlockState".into(),state);
                "minecraft:falling_block".into()
            }
            "spawnArrow"=>{
                let direction=self.coordinates(value)?;
                let speed=arg(args,2)?.float()?;
                let spread=arg(args,3)?.float()?;
                if !direction.iter().all(|v|v.is_finite()) || !speed.is_finite() || !spread.is_finite(){
                    return Err(illegal("invalid arrow trajectory"));
                }
                let kind=match args.get(4).map(|&v|self.text(v)).transpose()? {
                    Some("org/bukkit/entity/SpectralArrow")=>"minecraft:spectral_arrow",
                    None|Some("org/bukkit/entity/Arrow"|"org/bukkit/entity/TippedArrow"|"org/bukkit/entity/AbstractArrow")=>"minecraft:arrow",
                    _=>return Err(illegal("not an arrow class")),
                };
                let arrow=self.create_world_entity(loc,kind,data)?;
                let uuid=self.id(arrow)?;
                if !self.server_mut()?.shoot_arrow(uuid,direction,speed,spread){
                    self.discard_entity(uuid)?;
                    return Err(illegal("could not launch arrow"));
                }
                return Ok(arrow);
            }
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
        let mut reason=None;
        let mut consumer=None;
        for (param,&value) in m.arguments().zip(args).skip(2){
            if value==Value::Null { continue; }
            match param {
                "Ljava/util/function/Consumer;"|"Lorg/bukkit/util/Consumer;"=>consumer=Some(value),
                "Lorg/bukkit/event/entity/CreatureSpawnEvent$SpawnReason;"=>reason=Some(self.text(value)?.to_owned()),
                _=>{}
            }
        }
        self.spawn_configured(loc,&kind,data,reason.as_deref().unwrap_or("CUSTOM"),consumer)
    }

    pub(super) fn launch_projectile(&mut self, this: Value, m: Member<'_>, args: &[Value]) -> Result<Value> {
        let class = self.text(arg(args, 0)?)?;
        let kind = self.vm.classes.entities.projectile_type(class).ok_or_else(|| illegal("unknown projectile class"))?;
        let velocity = match args.get(1) {
            Some(value) if *value != Value::Null && m.arguments().nth(1) == Some("Lorg/bukkit/util/Vector;") => {
                let delta = self.coordinates(*value)?;
                if !delta.into_iter().all(f64::is_finite) { return Err(illegal("projectile velocity must be finite")); }
                Some(delta)
            }
            _ => None,
        };
        self.charge(8192)?;
        let shooter = self.id(this)?;
        let id = self.server_mut()?.launch_projectile(shooter, kind, velocity).ok_or_else(|| illegal(format!("cannot launch {kind}")))?;
        let entity = self.entity_value(id)?;
        self.spawn_callbacks(entity, m, args)
    }

    fn spawn_callbacks(&mut self, entity: Value, m: Member<'_>, args: &[Value]) -> Result<Value> {
        for (param,&callback) in m.arguments().zip(args).skip(1){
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