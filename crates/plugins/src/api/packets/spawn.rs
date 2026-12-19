use calcite_nbt::{Compound,Tag};

use crate::api::{inventory::NMS_PLAYER,registry::game::ENTITY_TYPE,worlds::LEVEL};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{EntitySpawn,Location};

use super::entity::{ENTITY,LIVING};

pub(in crate::api) const ARMOR_STAND:&str="net/minecraft/world/entity/decoration/ArmorStand";
pub(in crate::api) const CLOUD:&str="net/minecraft/world/entity/AreaEffectCloud";
pub(in crate::api) const SHULKER:&str="net/minecraft/world/entity/monster/Shulker";
pub(in crate::api) const MARKER:&str="net/minecraft/world/entity/Marker";
pub(in crate::api) const BASE_LEVEL:&str="net/minecraft/world/level/Level";
pub(in crate::api) const STORE:&str="net/minecraft/world/level/entity/PersistentEntitySectionManager";
pub(in crate::api) const GETTER:&str="net/minecraft/world/level/entity/LevelEntityGetter";
const STAND_TYPE:&str="minecraft:armor_stand";
const STATIC_FLAGS:&[(&str,&str)]=&[
    ("setSmall","Small"),("setShowArms","ShowArms"),("setNoBasePlate","NoBasePlate"),("setMarker","Marker"),
    ("setPermanentlyInvulnerable","Invulnerable"),("setInvulnerable","Invulnerable"),("setNoAi","NoAI")
];
const FLAGS:&[(&str,&str)]=&[
    ("setNoGravity","NoGravity"),("setInvisible","Invisible"),("setSilent","Silent"),
    ("setGlowingTag","Glowing"),("setCustomNameVisible","CustomNameVisible"),
];

pub(super) fn native(class:&str)->bool{
    matches!(class,ARMOR_STAND|SHULKER|CLOUD|MARKER|BASE_LEVEL|STORE|GETTER)
}

impl Execution<'_>{
    pub(in crate::api) fn level_store(&mut self,level:Value)->Result<Value>{
        let store=self.field(level,"entityManager");
        if store!=Value::Null{return Ok(store);}
        let store=self.new_object(STORE)?;
        self.put(store,"level",level)?;
        self.put(level,"entityManager",store)?;
        Ok(store)
    }

    fn pending_passengers(&self,entity:Value)->Result<Vec<Value>>{
        let field=self.field(entity,"pendingPassengers");
        if field==Value::Null{return Ok(Vec::new());}
        Ok(self.vm.heap.values(field)?.to_vec())
    }

    pub(in crate::api) fn native_passengers(&mut self,entity:Value)->Result<Vec<Value>>{
        let field=self.field(entity,"passengers");
        if field!=Value::Null{return self.iterable_items(field);}
        let mut result=Vec::new();
        if self.field(entity,"networkId")==Value::Null&&let Some(live)=self.server()?.entity(self.id(entity)?){
            for id in live.passengers{
                let object=self.entity_value(id)?;
                if object!=Value::Null{result.push(self.entity_handle(object)?);}
            }
        }
        result.extend(self.pending_passengers(entity)?);
        Ok(result)
    }

    pub(in crate::api) fn passenger_list(&mut self,entity:Value)->Result<Value>{
        let items=self.native_passengers(entity)?;
        let list=self.allocate("com/google/common/collect/ImmutableList",Data::Values(items))?;
        self.put(list,"immutable",true.into())?;
        Ok(list)
    }

    pub(in crate::api) fn native_vehicle(&mut self,entity:Value)->Result<Value>{
        let pending=self.field(entity,"pendingVehicle");
        if pending!=Value::Null{return Ok(pending);}
        if let Some(vehicle)=self.object(entity)?.get("vehicle"){return Ok(vehicle);}
        if self.field(entity,"networkId")==Value::Null&&let Some(id)=self.server()?.entity(self.id(entity)?).and_then(|v|v.vehicle){
            let object=self.entity_value(id)?;
            if object!=Value::Null{return self.entity_handle(object);}
        }
        Ok(Value::Null)
    }

    fn root_vehicle(&mut self,mut entity:Value)->Result<Value>{
        for _ in 0..256{
            let parent=self.native_vehicle(entity)?;
            if parent==Value::Null{return Ok(entity);}
            entity=parent;
        }
        Err(Fault::invalid("cyclic or deeply nested vehicle chain"))
    }

    fn unlink_pending(&mut self,rider:Value)->Result<bool>{
        let vehicle=self.field(rider,"pendingVehicle");
        if vehicle==Value::Null{return Ok(false);}
        let mut passengers=self.pending_passengers(vehicle)?;
        passengers.retain(|&p|p!=rider);
        let list=if passengers.is_empty(){Value::Null}else{self.list(passengers)?};
        self.put(vehicle,"pendingPassengers",list)?;
        self.put(rider,"pendingVehicle",Value::Null)?;
        Ok(true)
    }

    fn clear_pending_rides(&mut self,entity:Value)->Result<()>{
        self.unlink_pending(entity)?;
        for passenger in self.pending_passengers(entity)?{
            self.put(passenger,"pendingVehicle",Value::Null)?;
        }
        self.put(entity,"pendingPassengers",Value::Null)
    }

    fn mount_native(&mut self,rider:Value,vehicle:Value)->Result<bool>{
        if self.field(vehicle,"discarded").truth()||self.field(rider,"discarded").truth()||
            self.native_vehicle(rider)?!=Value::Null||self.root_vehicle(vehicle)?==rider{return Ok(false);}
        if self.field(vehicle,"networkId")!=Value::Null||self.field(rider,"networkId")!=Value::Null{
            let mut pending=self.pending_passengers(vehicle)?;
            pending.push(rider);
            let list=self.list(pending)?;
            self.put(vehicle,"pendingPassengers",list)?;
            self.put(rider,"pendingVehicle",vehicle)?;
            return Ok(true);
        }
        let id=self.id(rider)?;
        let target=self.id(vehicle)?;
        Ok(self.server_mut()?.ride(id,Some(target)))
    }

    fn resolve_rides(&mut self,entity:Value)->Result<bool>{
        let mut riders=self.pending_passengers(entity)?;
        if self.field(entity,"pendingVehicle")!=Value::Null{riders.push(entity);}
        for rider in riders{
            let vehicle=self.field(rider,"pendingVehicle");
            if self.field(rider,"networkId")!=Value::Null||self.field(vehicle,"networkId")!=Value::Null{continue;}
            self.unlink_pending(rider)?;
            if !self.mount_native(rider,vehicle)?{return Ok(false);}
        }
        Ok(true)
    }

    fn prepare_entity(&mut self,object:Value,ty:Value,level:Value,position:[f64;3])->Result<()>{
        if level!=Value::Null{self.level_index(level)?;}
        let uuid=calcite_java_core::uuid::random_uuid().map_err(|e|Fault::invalid(e.to_string()))?;
        let id=self.server_mut()?.next_entity_id();
        self.object_mut(object)?.data=Data::Id(uuid);
        self.put(object,"networkId",Value::Int(id))?;
        self.put(object,"entityType",ty)?;
        self.put(object,"level",level)?;
        self.put(object,"persist",true.into())?;
        self.set_coordinates(object,position)
    }

    fn entity_tag(&self,handle:Value)->Result<Compound>{
        let mut tag=Compound::new();
        if let Value::Int(duration)=self.field(handle,"duration"){tag.insert("Duration".into(),Tag::Int(duration));}
        if let Value::Float(radius)=self.field(handle,"radius"){tag.insert("Radius".into(),Tag::Float(radius));}
        let motion=self.field(handle,"motion");
        if motion!=Value::Null{
            tag.insert("Motion".into(),Tag::List(self.coordinates(motion)?.map(Tag::Double).to_vec()));
        }
        for (field,key) in [("setAttachFace","AttachFace"),("setRawPeekAmount","Peek")]{
            if let Value::Int(value)=self.field(handle,field){
                tag.insert(key.into(),Tag::Byte(value as i8));
            }
        }
        for &(method,key) in STATIC_FLAGS.iter().chain(FLAGS){
            let value=self.field(handle,method);
            if value!=Value::Null{tag.insert(key.into(),Tag::Byte(i8::from(value.truth())));}
        }
        if let Ok(tags)=self.vm.heap.values(self.field(handle,"tags")){
            let tags=tags.iter().map(|&v|self.text(v).map(|s|Tag::String(s.to_owned()))).collect::<Result<_>>()?;
            tag.insert("Tags".into(),Tag::List(tags));
        }
        if let Ok(instances)=self.vm.heap.values(self.field(handle,"attributes")){
            let mut attributes=Vec::new();
            for &instance in instances.iter(){
                let key=self.field(self.field(instance,"attribute"),"value");
                let mut attribute=Compound::new();
                attribute.insert("id".into(),Tag::String(self.text(key)?.to_owned()));
                attribute.insert("base".into(),Tag::Double(self.field(instance,"base").double()?));
                attributes.push(Tag::Compound(attribute));
            }
            tag.insert("attributes".into(),Tag::List(attributes));
        }
        Ok(tag)
    }

    fn attach_entity(&mut self,level:Value,handle:Value)->Result<bool>{
        let uuid=self.id(handle)?;
        let world=self.level_index(level)?;
        if self.field(handle,"networkId")==Value::Null||self.field(handle,"discarded").truth()||
            self.level_index(self.field(handle,"level"))?!=world{return Ok(false);}
        let spawn=EntitySpawn{
            uuid,
            id:self.entity_network_id(handle)?,
            kind:self.text(self.field(handle,"entityType"))?.to_owned(),
            location:Location{world,position:self.coordinates(handle)?,rotation:self.native_rotation(handle)?},
            persistent:self.field(handle,"persist").truth(),
            data:self.entity_tag(handle)?,
        };
        if !self.server_mut()?.spawn_entity(spawn){return Ok(false);}
        self.put(handle,"networkId",Value::Null)?;
        self.put(handle,"attached",true.into())?;
        let bukkit=self.entity_value(uuid)?;
        self.put(bukkit,"handle",handle)?;
        self.put(handle,"bukkitEntity",bukkit)?;
        if !self.resolve_rides(handle)?{
            self.clear_pending_rides(handle)?;
            self.discard_entity(uuid)?;
            self.put(handle,"discarded",true.into())?;
            return Ok(false);
        }
        Ok(true)
    }


    pub(super) fn spawn_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (SHULKER,"setAttachFace"|"setRawPeekAmount") if self.field(this,"networkId")!=Null=>{
                let value=if m.name=="setAttachFace"{self.field(first()?,"ordinal")}else{first()?};
                self.put(this,m.name,value)?;
                Null
            }
            (CLOUD,"setRadius"|"setDuration") if self.field(this,"networkId")!=Null=>{
                let field=if m.name=="setRadius"{"radius"}else{"duration"};
                self.put(this,field,first()?)?;
                Null
            }
            (ARMOR_STAND|CLOUD,"<init>") if args.len()==4=>{
                let ty=self.named(ENTITY_TYPE,if m.class==CLOUD{"minecraft:area_effect_cloud"}else{STAND_TYPE})?;
                self.prepare_entity(this,ty,first()?,[args[1].double()?,args[2].double()?,args[3].double()?])?;
                Null
            }
            (ARMOR_STAND|SHULKER|CLOUD|MARKER,"<init>")=>{
                self.prepare_entity(this,first()?,arg(args,1)?,[0.;3])?;
                Null
            }
            (LEVEL|BASE_LEVEL,"getEntities")=>self.level_store(this)?,
            (LEVEL|BASE_LEVEL,"addFreshEntity"|"addEntity"|"addWithUUID")=>self.attach_entity(this,first()?)?.into(),
            (STORE|GETTER,"addNewEntity")=>self.attach_entity(self.field(this,"level"),first()?)?.into(),
            (ENTITY|LIVING|NMS_PLAYER|ARMOR_STAND|SHULKER|CLOUD|MARKER,method)=>match method{
                "startRiding"=>self.mount_native(this,first()?)?.into(),
                "getFirstPassenger"=>self.native_passengers(this)?.first().copied().unwrap_or(Null),
                "hasPassenger" if m.descriptor.starts_with("(Lnet/minecraft/world/entity/Entity;")=>self.native_passengers(this)?.contains(&first()?).into(),
                "getRootVehicle"=>self.root_vehicle(this)?,
                "isPassengerOfSameVehicle"=>(self.root_vehicle(this)?==self.root_vehicle(first()?)?).into(),
                "getPassengers"=>self.passenger_list(this)?,
                "getVehicle"=>self.native_vehicle(this)?,
                "isPassenger"=>(self.native_vehicle(this)?!=Null).into(),
                "isVehicle"=>(!self.native_passengers(this)?.is_empty()).into(),
                "stopRiding"|"removeVehicle"=>{
                    if !self.unlink_pending(this)?&&self.field(this,"networkId")==Null{
                        let id=self.id(this)?;
                        self.server_mut()?.ride(id,None);
                    }
                    Null
                }
                "discard"|"remove"=>{
                    self.clear_pending_rides(this)?;
                    if self.field(this,"networkId")==Null{
                        let id=self.id(this)?;
                        self.discard_entity(id)?;
                    }
                    self.put(this,"discarded",true.into())?;
                    Null
                }
                "isRemoved"=>self.field(this,"discarded").truth().into(),
                "isAlive"=>if self.field(this,"networkId")!=Null{(!self.field(this,"discarded").truth()).into()}
                    else{self.server()?.entity(self.id(this)?).is_some_and(|e|e.alive).into()},
                "getBukkitEntity" if self.field(this,"bukkitEntity")!=Null=>self.field(this,"bukkitEntity"),
                "addTag"|"removeTag" if self.field(this,"networkId")!=Null=>{
                    let mut tags=self.field(this,"tags");
                    if tags==Null{
                        tags=self.set(Vec::new())?;
                        self.put(this,"tags",tags)?;
                    }
                    if method=="addTag"{
                        (self.vm.heap.values(tags)?.len()<1024&&self.add_element(tags,first()?,true)?).into()
                    }else{self.virtual_call(tags,"remove","(Ljava/lang/Object;)Z",&[first()?])?}
                }
                "addTag"|"removeTag"=>{
                    let id=self.id(this)?;
                    let tag=self.text(first()?)?.to_owned();
                    self.server_mut()?.change_tag(id,&tag,method=="addTag").into()
                }
                _ if self.field(this,"networkId")!=Null&&STATIC_FLAGS.iter().any(|&(key,_)|key==method)=>{
                    self.put(this,method,first()?)?;
                    Null
                }
                _=>return Ok(None)
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
