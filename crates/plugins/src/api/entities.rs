mod types;
mod spawn;
mod snapshot;
mod merchants;
pub(super) use merchants::OFFER;
pub(super) use display::TRANSFORMATION;
pub(super) use snapshot::{FACTORY,SNAPSHOT};
mod projectile;
mod runtime;
mod variants;
mod display;
mod armor_stand;
pub(crate) use types::EntityTypes;

use super::{PLAYER, worlds::WORLD};
use crate::java::arg;
use crate::vm::{Data, Execution, Member, Result, Value};
use crate::{Entity, Sender};

const ENTITY: &str = "org/bukkit/entity/Entity";
pub(super) const MOB: &str = "org/bukkit/entity/Mob";
pub(super) const ENTITY_TYPE: &str = "org/bukkit/entity/EntityType";
const BRIGHTNESS: &str = "org/bukkit/entity/Display$Brightness";

pub(super) fn is_entity(class: &str) -> bool {
    matches!(class, ENTITY | MOB | PLAYER)
}

impl Execution<'_> {
    fn entity_tags(&self, id: u128) -> Result<calcite_nbt::Compound> {
        self.server()?.entity_snapshot(id).ok_or_else(runtime::unavailable)
    }

    fn edit_entity(&mut self, id: u128, edit: crate::EntityEdit<'_>) -> Result<Value> {
        self.server_mut()?.edit_entity(id, edit).then_some(Value::Null).ok_or_else(runtime::unavailable)
    }

    fn set_entity_tag(&mut self, id: u128, key: &str, tag: calcite_nbt::Tag) -> Result<Value> {
        self.edit_entity(id, crate::EntityEdit::Set(key, tag))
    }

    fn entity_object(&mut self, entity: Entity) -> Result<Value> {
        if entity.kind == "minecraft:player" { return self.sender(Sender::Player(entity.uuid)); }
        if let Some(&value) = self.vm.heap.entities.get(&entity.uuid) { return Ok(value); }
        let class = self.vm.classes.entities.entity_class(entity.kind)
            .unwrap_or(if entity.living { MOB } else { ENTITY });
        let value = self.vm.heap.allocate(self.owner,class,Data::Id(entity.uuid))?;
        self.vm.heap.entities.insert(entity.uuid, value);
        Ok(value)
    }

    pub(super) fn entity_handle(&mut self,this:Value)->Result<Value>{
            if self.vm.heap.class(this)?==PLAYER{return self.native_player(this);}
            let id=self.id(this)?;
            let handle=self.field(this,"handle");
            if handle!=Value::Null{return Ok(handle);}
            let handle=self.allocate(super::packets::entity::ENTITY,Data::Id(id))?;
            if let Some(entity)=self.server()?.entity(id){
                let kind=self.named(super::registry::game::ENTITY_TYPE,entity.kind)?;
                self.put(handle,"entityType",kind)?;
            }
            self.put(handle,"bukkitEntity",this)?;
            self.put(this,"handle",handle)?;
            Ok(handle)
    }

    pub(super) fn entity_value(&mut self, uuid: u128) -> Result<Value> {
        if let Some(entity) = self.server()?.entity(uuid) { self.entity_object(entity) } else { Ok(Value::Null) }
    }

    fn tag_set(&mut self,tags:Vec<String>)->Result<Value>{
        let tags=tags.into_iter().map(|s|self.string(s)).collect::<Result<_>>()?;
        self.set(tags)
    }

    pub(super) fn discard_entity(&mut self,id:u128)->Result<()>{
        if let Some(&object)=self.vm.heap.entities.get(&id)
            &&let Some(entity)=self.server()?.entity(id){
            let tags=self.tag_set(entity.tags)?;
            let name=self.string(entity.name)?;
            let ty=self.registry_entry(ENTITY_TYPE,entity.kind)?;
            if let Some(location)=self.server()?.location(id){
                let location=self.location_object(location,None)?;
                self.put(object,"sessionLocation",location)?;
            }
            self.put(object,"lastTags",tags)?;
            self.put(object,"lastId",Value::Int(entity.id))?;
            self.put(object,"lastName",name)?;
            self.put(object,"lastType",ty)?;
        }
        self.server_mut()?.remove_entity(id);
        Ok(())
    }

    fn entity_list(&mut self, ids: &[u128], include: impl Fn(&Entity) -> bool, filters: &[String], predicate:Value) -> Result<Value> {
        let mut list = Vec::new();
        for &id in ids {
            self.charge(8)?;
            if let Some(entity) = self.server()?.entity(id) && include(&entity) {
                let value = self.entity_object(entity)?;
                if !filters.is_empty() {
                    let mut matches = false;
                    for class in filters { if self.is_instance(value,class)? { matches = true; break; } }
                    if !matches { continue; }
                }
                if predicate!=Value::Null && !self.virtual_call(predicate,"test","(Ljava/lang/Object;)Z",&[value])?.truth(){continue;}
                list.push(value);
            }
        }
        self.list(list)
    }

    fn brightness_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let light = |exec: &Self, value: Value| exec.field(value, "blockLight").int().and_then(|block| Ok((block, exec.field(value, "skyLight").int()?)));
        Ok(Some(match m.name {
            "<init>" => {
                for (&level, (field, kind)) in args.iter().zip([("blockLight", "Block"), ("skyLight", "Sky")]) {
                    if !(0..=15).contains(&level.int()?) {
                        return Err(crate::vm::Fault::new("java/lang/IllegalArgumentException", format!("{kind} brightness out of range: {}", level.int()?)));
                    }
                    self.put(this, field, level)?;
                }
                Value::Null
            }
            "getBlockLight" | "getSkyLight" => self.field(this, if m.name == "getBlockLight" { "blockLight" } else { "skyLight" }),
            "equals" => {
                let other = arg(args, 0)?;
                (self.vm.heap.class(other).ok() == Some(BRIGHTNESS) && light(self, this)? == light(self, other)?).into()
            }
            "hashCode" => {
                let (block, sky) = light(self, this)?;
                Value::Int((7 * 47 + block) * 47 + sky)
            }
            "toString" => {
                let (block, sky) = light(self, this)?;
                self.string(format!("Brightness{{blockLight={block}, skyLight={sky}}}"))?
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn entities(&mut self, m: Member<'_>, this: Value, args: &[Value], server: bool) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if let Some(value) = self.runtime_entity(m,this,args)? { return Ok(Some(value)); }
        if let Some(value) = self.display_entity_api(m, this, args)? { return Ok(Some(value)); }
        if let Some(value) = self.armor_stand_api(m, this, args)? { return Ok(Some(value)); }
        let class = self.vm.heap.class(this).unwrap_or_default();
        if m.class == BRIGHTNESS {
            return self.brightness_api(m, this, args);
        }
        if matches!(m.class,FACTORY|SNAPSHOT) || server && m.name=="getEntityFactory"
            || m.name=="createSnapshot" && self.is_entity_class(class) {
            return self.entity_snapshot_api(m,this,args);
        }
        if projectile::method(m.name) && self.vm.classes.entities.assignable(class, "org/bukkit/entity/Projectile") {
            return self.projectile_api(m, this, args).map(Some);
        }
        if class==WORLD&&matches!(m.name,"spawn"|"spawnEntity"|"dropItem"|"dropItemNaturally"|"spawnArrow"|"spawnFallingBlock"){
            return self.spawn_bukkit_entity(this,m,args).map(Some);
        }
        if matches!(m.name,"getTransformation"|"setTransformation")&&self.is_entity_class(class){
            return self.display_transformation_api(m,this,args).map(Some);
        }
        if matches!(m.name,"getExperience"|"setExperience"|"getItemStack"|"setItemStack")&&self.is_entity_class(class){
            return self.dropped_entity(m,this,args);
        }
        if matches!(m.name, "getEntity") && (server || class == WORLD) {
            let id = self.id(first()?)?;
            if !server && self.server()?.location(id).map(|p| p.world) != Some(self.level_index(this)?) {
                return Ok(Some(Null));
            }
            return self.entity_value(id).map(Some);
        }
        if matches!(class,WORLD|super::location::LOCATION) && matches!(m.name,
            "getNearbyEntities"|"getNearbyPlayers"|"getNearbyLivingEntities") {
            let in_world=class==WORLD;
            let (pos,args)=if in_world {(first()?,&args[1..])}else{(this,args)};
            let (args,predicate)=if m.descriptor.contains("Ljava/util/function/Predicate;") {
                (&args[..args.len()-1],args.last().copied().unwrap_or(Null))
            }else{(args,Null)};
            let (world,area)=if self.vm.heap.class(pos)?==super::bounds::BOX {
                (self.level_index(this)?,self.bounds_of(pos)?)
            }else{
                let loc=self.location(pos)?;
                let world=if in_world{self.level_index(this)?}else{loc.world};
                let x=arg(args,0)?.number()?;
                let y=args.get(1).map_or(Ok(x),|v|v.number())?;
                let z=args.get(2).map_or(Ok(x),|v|v.number())?;
                (world,crate::Aabb::new(loc.position,loc.position).inflate([x,y,z]))
            };
            let ids=self.server()?.nearby_entities(world,&area);
            return self.entity_list(&ids,|e| match m.name {
                "getNearbyPlayers"=>e.kind=="minecraft:player",
                "getNearbyLivingEntities"=>e.living,
                _=>true,
            },&[],predicate).map(Some);
        }
        if class == WORLD && matches!(m.name, "getEntities" | "getLivingEntities" | "getEntitiesByClass" | "getEntitiesByClasses") {
            let ids = self.server()?.entities(self.level_index(this)?);
            let mut filters = Vec::new();
            for &param in args {
                if let Ok(classes) = self.vm.heap.values(param) {
                    for &ty in classes.iter(){ filters.push(self.text(ty)?.to_owned()); }
                } else { filters.push(self.text(param)?.to_owned()); }
            }
            return self.entity_list(&ids, |e| m.name != "getLivingEntities" || e.living, &filters, Null).map(Some);
        }
        if self.is_entity_class(class)&&matches!(m.name,"isTrading"|"getTrader"|"getProfession"|"getVillagerType"|"getVillagerLevel"|"getVillagerExperience"|"getRecipes"){
            return self.merchant_api(m,this);
        }
        if self.is_entity_class(class) {
            match m.name {
                "getTrackedBy" | "getTrackedPlayers" => {
                    let ids = self.server()?.entity_trackers(self.id(this)?);
                    let players = ids.into_iter().map(|id| self.sender(Sender::Player(id))).collect::<Result<_>>()?;
                    return self.set(players).map(Some);
                }
                "isPersistent" | "setPersistent" => {
                    let id = self.id(this)?;
                    let persistent = self.server_mut()?.entity_persistent(id, args.first().map(|v| v.truth()));
                    return Ok(Some(if args.is_empty() { persistent.into() } else { Null }));
                }
                "getFacing" | "getAttachedFace" | "setFacingDirection" => {
                    let id = self.id(this)?;
                    let Some(face) = self.server()?.hanging_face(id) else { return Ok(None) };
                    if m.name == "setFacingDirection" {
                        let Some(direction) = super::worlds::offset(self.text(first()?)?) else { return Ok(Some(false.into())) };
                        let force = args.get(1).is_some_and(|v| v.truth());
                        return Ok(Some(self.server_mut()?.set_hanging_face(id, direction, force).into()));
                    }
                    return self.face(if m.name == "getAttachedFace" { face.map(|v| -v) } else { face }).map(Some);
                }
                "getItem" | "setItem" | "getRotation" | "setRotation" | "setVisible" | "isVisible" | "isFixed" | "setFixed"
                    if self.vm.classes.entities.assignable(class, "org/bukkit/entity/ItemFrame") || class == "org/bukkit/entity/ItemFrame" => {
                    let id = self.id(this)?;
                    return Ok(Some(match m.name {
                        "getItem" => {
                            let item = self.server_mut()?.frame_item(id, None, false).unwrap_or_else(crate::Item::empty);
                            self.item_value(item)?
                        }
                        "setItem" => {
                            let item = if first()? == Null { crate::Item::empty() } else { self.item_data(first()?)?.clone() };
                            self.server_mut()?.frame_item(id, Some(&item), args.get(1).is_none_or(|v| v.truth()));
                            Null
                        }
                        "getRotation" => {
                            let rotation = self.server_mut()?.frame_rotation(id, None).unwrap_or_default();
                            self.enum_at("org/bukkit/Rotation", rotation)?
                        }
                        "setRotation" => {
                            let rotation = self.field(first()?, "ordinal").int()?;
                            self.server_mut()?.frame_rotation(id, Some(rotation));
                            Null
                        }
                        "isFixed" | "setFixed" => {
                            let fixed = self.server_mut()?.frame_fixed(id, args.first().map(|v| v.truth()));
                            if args.is_empty() { fixed.unwrap_or_default().into() } else { Null }
                        }
                        "isVisible" => self.server()?.entity(id).is_some_and(|entity| !entity.invisible).into(),
                        _ => {
                            self.server_mut()?.set_entity_flag(id, crate::EntityFlag::Invisible, !first()?.truth());
                            Null
                        }
                    }));
                }
                _ => ()
            }
        }
        if !self.is_entity_class(class) || !matches!(m.name, "getEntityId" | "getType" | "isDead" | "isValid" | "getUniqueId"
            | "getCustomName" | "isLeashed" | "isSilent" | "getAge"
            | "getHandle" | "remove" | "getName" | "getVehicle" | "isInsideVehicle" | "getPassengers" | "getPassenger" | "isEmpty"
            | "leaveVehicle" | "addPassenger" | "removePassenger" | "eject" | "getScoreboardTags" | "addScoreboardTag" | "removeScoreboardTag"
            | "isGlowing" | "setGlowing" | "isInvisible" | "setInvisible"
            | "getNearbyEntities" | "getBoundingBox"|"getWidth"|"getHeight"|"getVelocity" | "setVelocity" | "getEyeHeight" | "getEyeLocation")
        {
            return Ok(None);
        }
        let id = self.id(this)?;
        if m.name=="getHandle"{return self.entity_handle(this).map(Some);}
        if m.name=="remove"{
            self.discard_entity(id)?;
            return Ok(Some(Null));
        }
        if m.name == "getUniqueId" { return self.uuid(id).map(Some); }
        if class == PLAYER && m.name == "getName" { return Ok(None); }
        let entity = self.server()?.entity(id);
        let Some(entity) = entity else {
            return Ok(match m.name {
                "isValid" | "isInsideVehicle" => Some(false.into()),
                "isDead" => Some(true.into()),
                "getVehicle"|"getPassenger" => Some(Null),
                "getPassengers"=>Some(self.list(Vec::new())?),
                "isEmpty"=>Some(true.into()),
                "getScoreboardTags"=>{
                    let tags=self.field(this,"lastTags");
                    Some(if tags==Null{self.set(Vec::new())?}else{tags})
                }
                "getEntityId"|"getName"|"getType"=>{
                    let key=match m.name{"getEntityId"=>"lastId","getName"=>"lastName",_=>"lastType"};
                    self.object(this)?.get(key)
                }
                _ => None,
            });
        };
        let result = match m.name {
            "getCustomName"|"isLeashed"|"isSilent"|"getAge"=>{
                let Some(data)=self.server()?.entity_snapshot(id) else{return Ok(None)};
                match m.name {
                    "getCustomName"=>match data.get("CustomName") {
                        Some(tag)=>self.string(crate::Message::from_tag(tag).serialize_legacy('§',true,true))?,
                        None=>Null,
                    },
                    "isLeashed"=>data.contains_key("leash").into(),
                    "isSilent"=>data.boolean("Silent").unwrap_or(false).into(),
                    _=>Int(data.int("Age").unwrap_or(0)),
                }
            }
            "isGlowing"=>entity.glowing.into(),
            "isInvisible"=>entity.invisible.into(),
            "setGlowing"|"setInvisible"=>{
                let flag=if m.name=="setGlowing"{crate::EntityFlag::Glowing}else{crate::EntityFlag::Invisible};
                self.server_mut()?.set_entity_flag(id,flag,first()?.truth());
                Null
            }
            "getNearbyEntities" => {
                let world = self.entity_location(this)?.world;
                let area = entity.bounds.inflate(super::bounds::dimensions(args)?);
                let ids = self.server()?.nearby_entities(world,&area);
                self.entity_list(&ids, |e| e.uuid != id, &[],Null)?
            }
            "getBoundingBox"=>self.bounding_box(entity.bounds)?,
            "getWidth"=>Value::Double(entity.bounds.size_along(0)),
            "getHeight"=>Value::Double(entity.bounds.size_along(1)),
            "getType" => self.registry_entry(ENTITY_TYPE, entity.kind)?,
            "getName" => self.string(entity.name)?,
            "getEntityId" => Int(entity.id),
            "isDead" => (!entity.alive).into(),
            "isValid" => true.into(),
            "isInsideVehicle" => entity.vehicle.is_some().into(),
            "isEmpty" => entity.passengers.is_empty().into(),
            "getVehicle" => if let Some(id) = entity.vehicle { self.entity_value(id)? } else { Null },
            "getPassengers" => self.entity_list(&entity.passengers, |_| true, &[],Null)?,
            "getPassenger" => if let Some(&id) = entity.passengers.first() { self.entity_value(id)? } else { Null },
            "leaveVehicle" => self.server_mut()?.ride(id, None).into(),
            "addPassenger" => {
                let passenger = self.id(first()?)?;
                self.server_mut()?.ride(passenger, Some(id)).into()
            }
            "removePassenger" => {
                let passenger = self.id(first()?)?;
                (entity.passengers.contains(&passenger) && self.server_mut()?.ride(passenger, None)).into()
            }
            "eject" => {
                let mut removed = false;
                for passenger in entity.passengers { removed |= self.server_mut()?.ride(passenger, None); }
                removed.into()
            }
            "getScoreboardTags"=>self.tag_set(entity.tags)?,
            "addScoreboardTag"|"removeScoreboardTag"=>{
                let tag=self.text(first()?)?.to_owned();
                self.server_mut()?.change_tag(id,&tag,m.name=="addScoreboardTag").into()
            }
            "getVelocity" => self.vector(entity.velocity)?,
            "setVelocity" => {
                let delta = self.coordinates(first()?)?;
                if !delta.into_iter().all(f64::is_finite) { return Err(super::location::illegal("invalid velocity")); }
                self.server_mut()?.set_velocity(id, delta);
                Null
            }
            "getEyeHeight" => Value::Double(entity.eye_height),
            "getEyeLocation" => {
                let Some(mut loc) = self.server()?.location(id) else { return Ok(Some(Null)) };
                loc.position[1] += entity.eye_height;
                self.location_object(loc, None)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
