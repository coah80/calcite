use crate::api::{PLAYER, inventory::{HUMAN,NMS_PLAYER}, registry::game::ENTITY_TYPE};
use crate::Sender;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(in crate::api) const MODE:&str="net/minecraft/server/level/ServerPlayerGameMode";
pub(in crate::api) const GAME_TYPE:&str="net/minecraft/world/level/GameType";
pub(in crate::api) const ENTITY:&str="net/minecraft/world/entity/Entity";
pub(in crate::api) const LIVING:&str="net/minecraft/world/entity/LivingEntity";
pub(in crate::api) const AVATAR:&str="net/minecraft/world/entity/Avatar";
const CLIENT:&str="net/minecraft/server/level/ClientInformation";
const OPTIONULL:&str="net/minecraft/Optionull";

pub(super) fn native(class:&str)->bool {
    matches!(class,MODE|GAME_TYPE|NMS_PLAYER|AVATAR|HUMAN|ENTITY|LIVING|CLIENT|OPTIONULL)
}

impl Execution<'_> {
    pub(super) fn entity_network_id(&self,entity:Value)->Result<i32> {
        if let Value::Int(id)=entity{return Ok(id);}
        let field=self.field(entity,"networkId");
        if field!=Value::Null{return field.int();}
        self.server()?.entity(self.id(entity)?).map(|v|v.id).ok_or_else(||Fault::invalid("missing entity"))
    }

    fn entity_pos(&self,entity:Value)->Result<[f64;3]>{
        if self.field(entity,"networkId")!=Value::Null {return self.coordinates(entity);}
        if let Some(location)=self.server()?.location(self.id(entity)?){return Ok(location.position);}
        let saved=self.field(entity,"sessionLocation");
        if saved!=Value::Null{return self.coordinates(saved);}
        Err(Fault::invalid("missing position"))
    }


    pub(super) fn native_rotation(&self,entity:Value)->Result<[f32;2]>{
        if self.field(entity,"networkId")!=Value::Null{
            return Ok(["yRot","xRot"].map(|key|self.field(entity,key).float().unwrap_or_default()));
        }
        if let Some(location)=self.server()?.location(self.id(entity)?){return Ok(location.rotation);}
        let saved=self.field(entity,"sessionLocation");
        if saved!=Value::Null{return Ok(["yaw","pitch"].map(|key|self.field(saved,key).float().unwrap_or_default()));}
        Err(Fault::invalid("missing entity position"))
    }

    fn relocate_native(&mut self,entity:Value,pos:[f64;3],rotation:[f32;2])->Result<()>{
        if !pos.into_iter().all(f64::is_finite)||!rotation.into_iter().all(f32::is_finite){return Err(Fault::invalid("invalid position or rotation"));}
        if self.field(entity,"networkId")!=Value::Null{
            self.set_coordinates(entity,pos)?;
            self.put(entity,"yRot",Value::Float(rotation[0]))?;
            return self.put(entity,"xRot",Value::Float(rotation[1]));
        }
        let id=self.id(entity)?;
        let mut location=self.server()?.location(id).ok_or_else(||Fault::invalid("missing entity position"))?;
        location.position=pos;
        location.rotation=rotation;
        if self.teleport_bukkit_entity(id,location,&[])?{Ok(())}else{Err(Fault::invalid("move failed"))}
    }

    pub(super) fn entity_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let value=match (m.class,m.name) {
            (OPTIONULL,"map"|"mapOrDefault")=>{
                let input=first()?;
                if input==Null{args.get(2).copied().unwrap_or_default()}else{
                    self.virtual_call(arg(args,1)?,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[input])?
                }
            }
            (NMS_PLAYER,"clientInformation") if self.field(this,"clientInformation")!=Null=>self.field(this,"clientInformation"),
            (CLIENT,"createDefault")|(NMS_PLAYER,"clientInformation")=>{
                let (language,options)=if m.class==NMS_PLAYER{
                    let id=self.id(this)?;
                    let state=self.server()?.state(id).ok_or_else(||Fault::invalid("player not online"))?;
                    (self.server()?.language(id).unwrap_or("en_us").to_owned(),state.options)
                }else{("en_us".to_owned(),crate::ClientOptions::default())};
                let value=self.new_object(CLIENT)?;
                let language=self.string(language)?;
                self.put(value,"language",language)?;
                for (key,n) in [("viewDistance",i32::from(options.view_distance)),("modelCustomisation",i32::from(options.model_customisation)),
                    ("chatColors",i32::from(options.chat_colors)),("textFilteringEnabled",i32::from(options.text_filtering)),("allowsListing",i32::from(options.allows_listing))] {
                    self.put(value,key,Int(n))?;
                }
                for (key,class,n) in [("mainHand","net/minecraft/world/entity/HumanoidArm",options.main_hand),
                    ("chatVisibility","net/minecraft/world/entity/player/ChatVisiblity",options.chat_visibility),
                    ("particleStatus","net/minecraft/server/level/ParticleStatus",options.particle_status)]{
                    let flag=self.enum_at(class,n)?;
                    self.put(value,key,flag)?;
                }
                value
            }
            (CLIENT,"language"|"viewDistance"|"modelCustomisation"|"chatColors"|"textFilteringEnabled"|"allowsListing"|"chatVisibility"|"mainHand"|"particleStatus")=>self.field(this,m.name),
            (NMS_PLAYER,"<init>")=>{
                let level=arg(args,1)?;
                self.level_index(level)?;
                let profile=arg(args,2)?;
                let uuid=self.id(self.field(profile,"id"))?;
                let id=self.server_mut()?.next_entity_id();
                self.object_mut(this)?.data=Data::Id(uuid);
                self.put(this,"gameProfile",profile)?;
                self.put(this,"clientInformation",arg(args,3)?)?;
                self.put(this,"level",level)?;
                self.put(this,"networkId",Int(id))?;
                self.set_coordinates(this,[0.;3])?;
                Null
            }
            (MODE,"getGameModeForPlayer"|"getPreviousGameModeForPlayer")=>{
                let entity=self.field(this,"player");
                let previous=m.name=="getPreviousGameModeForPlayer";
                let mode=if self.field(entity,"networkId")!=Null{(!previous).then_some("survival")}
                    else{self.server()?.game_mode(self.id(entity)?,previous)};
                if let Some(mode)=mode{self.enum_value(GAME_TYPE,&mode.to_ascii_uppercase())?}else{Null}
            }
            (GAME_TYPE,"getId"|"id")=>self.field(this,"ordinal"),
            (GAME_TYPE,"getName"|"getSerializedName")=>self.string(self.text(this)?.to_ascii_lowercase())?,
            (NMS_PLAYER|HUMAN,"getName")=>{
                let name=self.server()?.player_name(self.id(this)?).ok_or_else(Fault::null)?;
                self.allocate(super::data::COMPONENT,Data::Rich(Box::new(crate::Message::literal(&name))))?
            }
            (NMS_PLAYER|HUMAN,"getGameProfile")=>self.game_profile(this)?,
            (NMS_PLAYER,"getTabListDisplayName")=>self.field(this,"listName"),
            (NMS_PLAYER,"getChatSession") if self.field(this,"networkId")!=Null=>Null,
            (NMS_PLAYER|HUMAN|AVATAR|LIVING|ENTITY,method)=>match method {
                "gameEvent"=>{
                    let event=self.text(self.field(first()?,"value"))?.to_owned();
                    let source=args.get(1).copied().unwrap_or(this);
                    let source=if source==Null{None}else{Some(self.id(source)?)};
                    let position=self.entity_pos(this)?;
                    let world=if self.field(this,"networkId")!=Null{
                        self.level_index(self.field(this,"level"))?
                    }else{self.server()?.location(self.id(this)?).ok_or_else(||Fault::invalid("entity outside world"))?.world};
                    if !self.server_mut()?.post_game_event(world,position,source,&event){
                        return Err(Fault::invalid("invalid game event"));
                    }
                    Null
                }
                "getEntityData"=>self.synced_data(this)?,
                "getHealth"|"getMaxHealth"|"setHealth"|"getAbsorptionAmount"|"setAbsorptionAmount" if self.field(this,"networkId")==Null=>{
                    return self.entity_combat_api(m,this,args);
                }
                "isInWater"|"isInLava"|"isSwimming"|"isFallFlying"|"onGround"|"isSprinting"|"isShiftKeyDown"|
                "setSwimming"|"setSprinting"|"setShiftKeyDown"|"isSleeping"
                    if self.field(this,"networkId")==Null&&self.server()?.state(self.id(this)?).is_some()=>{
                    let method=match method{
                        "isFallFlying"=>"isGliding",
                        "onGround"=>"isOnGround",
                        "isShiftKeyDown"=>"isSneaking",
                        "setShiftKeyDown"=>"setSneaking",
                        name=>name,
                    };
                    let player=self.sender(Sender::Player(self.id(this)?))?;
                    return self.player_state(Member::new(PLAYER,method,m.descriptor),player,args);
                }
                "setCustomName"|"setCustomNameVisible"|"setSilent"|"setNoGravity"|"setGlowingTag"|"setInvisible"|"setShiftKeyDown"|"setSprinting"|"setSwimming"|"setPose" if self.field(this,"networkId")!=Null=>{
                    self.set_entity_property(this,method,first()?)?;
                    self.put(this,method,first()?)?;
                    Null
                }
                "hasGlowingTag"|"isInvisible" if self.field(this,"networkId")!=Null=>{
                    self.field(this,if method=="hasGlowingTag"{"setGlowingTag"}else{"setInvisible"}).truth().into()
                }
                "hasGlowingTag"|"isInvisible"|"setInvisible"|"setGlowingTag"=>{
                    let object=self.entity_value(self.id(this)?)?;
                    let name=match method{"hasGlowingTag"=>"isGlowing","setGlowingTag"=>"setGlowing",name=>name};
                    return self.entities(Member::new("org/bukkit/entity/Entity",name,m.descriptor),object,args,false);
                }
                "getItemBySlot"=>{
                    let slot=first()?;
                    if self.field(this,"networkId")!=Null{
                        let item=self.field(this,self.text(slot)?);
                        if item==Null{self.empty_native_stack()?}else{item}
                    }else{
                        let id=self.id(this)?;
                        let hand=self.server()?.selected_slot(id);
                        let item=crate::api::inventory::slot_index(self.text(slot)?,hand).and_then(|slot|self.server().ok()?.item(id,slot));
                        if let Some(item)=item{self.native_stack(item)?}else{self.empty_native_stack()?}
                    }
                }
                "setItemSlot" if self.field(this,"networkId")!=Null=>{
                    let key=self.text(first()?)?.to_owned();
                    self.put(this,&key,arg(args,1)?)?;
                    Null
                }
                "getId"=>Int(self.entity_network_id(this)?),
                "getXRot"|"getYRot"=>Value::Float(self.native_rotation(this)?[usize::from(method=="getXRot")]),
                "setRot"|"setXRot"|"setYRot"=>{
                    let mut rotation=self.native_rotation(this)?;
                    if method=="setRot"{rotation=[first()?.float()?,arg(args,1)?.float()?];}
                    else{rotation[usize::from(method=="setXRot")]=first()?.float()?;}
                    self.relocate_native(this,self.entity_pos(this)?,rotation)?;
                    Null
                }
                "setYHeadRot"|"setYBodyRot" if self.field(this,"networkId")!=Null=>{
                    let rotation=first()?.float()?;
                    if !rotation.is_finite(){return Err(Fault::invalid("non-finite rotation"));}
                    self.put(this,&method[3..],Value::Float(rotation))?;
                    Null
                }
                "getYHeadRot"|"getYBodyRot"=>{
                    let value=self.field(this,&method[3..]);
                    if value==Null {Value::Float(self.native_rotation(this)?[0])}else{value}
                }
                "getUUID"=>self.uuid(self.id(this)?)?,
                "getStringUUID"=>{
                    let uuid=self.uuid(self.id(this)?)?;
                    self.virtual_call(uuid,"toString","()Ljava/lang/String;",&[])?
                }
                "getScoreboardName"=>{
                    let profile=self.game_profile(this)?;
                    self.field(profile,"name")
                }
                "level"|"serverLevel"=>{
                    let current=self.field(this,"level");
                    if current!=Null {current}else{
                        let world=self.server()?.location(self.id(this)?).ok_or_else(||Fault::invalid("missing level"))?.world;
                        self.native_level(world)?
                    }
                }
                "getX"|"getY"|"getZ" if args.is_empty()=>Value::Double(self.entity_pos(this)?[(method.as_bytes()[3]-b'X') as usize]),
                "setPos"|"setPosRaw"|"setPosition"|"absSnapTo"|"snapTo"|"moveTo"=>{
                    let pos=if args.len()==1{self.coordinates(first()?)?}
                        else{[first()?.double()?,arg(args,1)?.double()?,arg(args,2)?.double()?]};
                    let rotation=if args.len()==5{[args[3].float()?,args[4].float()?]}else{self.native_rotation(this)?};
                    self.relocate_native(this,pos,rotation)?;
                    Null
                }
                "getScale"=>{
                    let mut scale=1.0;
                    if self.field(this,"networkId")==Null{
                        if let Some(entity)=self.server()?.entity(self.id(this)?){scale=entity.scale;}
                    }else if let Ok(entries)=self.vm.heap.values(self.field(this,"attributes")){
                        for &entry in entries.iter(){
                            let key=self.field(self.field(entry,"attribute"),"value");
                            if self.text(key)?=="minecraft:scale"{scale=self.field(entry,"base").double()? as f32;}
                        }
                    }
                    Value::Float(scale)
                }
                "position"|"getDeltaMovement"=>{
                    let xyz=if method=="position"{self.entity_pos(this)?}
                        else if self.field(this,"networkId")==Null{self.server()?.entity(self.id(this)?).map_or([0.;3],|e|e.velocity)}
                        else if self.field(this,"motion")!=Null{return Ok(Some(self.field(this,"motion")));}
                        else{[0.;3]};
                    let vector=self.new_object(super::VEC)?;
                    self.set_coordinates(vector,xyz)?;
                    vector
                }
                "setDeltaMovement"=>{
                    let delta=if args.len()==3{[first()?.double()?,args[1].double()?,args[2].double()?]}else{self.coordinates(first()?)?};
                    if !delta.into_iter().all(f64::is_finite){return Err(Fault::invalid("invalid velocity"));}
                    if self.field(this,"networkId")==Null{
                        let id=self.id(this)?;
                        self.server_mut()?.set_velocity(id,delta);
                    }else{
                        let vector=self.new_object(super::VEC)?;
                        self.set_coordinates(vector,delta)?;
                        self.put(this,"motion",vector)?;
                    }
                    Null
                }
                "getType"|"getEncodeId"=>{
                    let kind=self.field(this,"entityType");
                    let key=if kind!=Null{self.text(kind)?}
                        else{self.server()?.entity(self.id(this)?).map_or("minecraft:player",|entity|entity.kind)};
                    if m.name=="getEncodeId"{if key=="minecraft:player"{Null}else{self.string(key.to_owned())?}}
                    else if kind!=Null{kind}else{self.named(ENTITY_TYPE,&key.to_owned())?}
                }
                "getBukkitEntity"=>{
                    let id=self.id(this)?;
                    let cached=self.field(this,"bukkitEntity");
                    if cached!=Null {cached}else if self.field(this,"networkId")==Null{self.sender(Sender::Player(id))?}else{
                            let player=self.allocate(PLAYER,Data::Id(id))?;
                            self.put(player,"handle",this)?;
                            self.put(this,"bukkitEntity",player)?;
                            player
                    }
                }
                _=>return Ok(None)
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
