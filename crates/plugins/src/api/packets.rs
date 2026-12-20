mod equipment;
pub(super) mod protocol;
mod info;
pub(in crate::api) mod position;
pub(in crate::api) mod spawn;
pub(super) mod channel;
const PAYLOAD:&str="net/minecraft/network/protocol/common/ClientboundCustomPayloadPacket";
const DISCARDED:&str="net/minecraft/network/protocol/common/custom/DiscardedPayload";
const CHAT:&str="net/minecraft/network/protocol/game/ClientboundSystemChatPacket";
mod synced;
mod maps;
pub(super) use synced::SYNC;
mod data;
mod component;
mod team;
mod scores;
const TAB_LIST: &str = "ClientboundTabListPacket";
mod delta;
pub(super) mod entity;

use crate::EntityPacket;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const VEC: &str = "net/minecraft/world/phys/Vec3";
pub(in crate::api) const CONNECTION: &str = "net/minecraft/server/network/ServerGamePacketListenerImpl";
const POSITION:&str="net/minecraft/world/entity/PositionMoveRotation";
const TELEPORT:&str="ClientboundTeleportEntityPacket";
const MOTION:&str="ClientboundSetEntityMotionPacket";
const PACKET: &str = "net/minecraft/network/protocol/Packet";
const BLOCK_UPDATE:&str="ClientboundBlockUpdatePacket";
const BUNDLE: &str = "ClientboundBundlePacket";
const ADD: &str = "ClientboundAddEntityPacket";
const REMOVE: &str = "ClientboundRemoveEntitiesPacket";
const METADATA: &str = "ClientboundSetEntityDataPacket";
const SWING:&str="ClientboundSwingAnimationPacket";
const ANIMATION:&str="net/minecraft/world/item/component/SwingAnimation";
const HEAD:&str="ClientboundRotateHeadPacket";
const EQUIPMENT:&str="ClientboundSetEquipmentPacket";
const ATTRIBUTES:&str="ClientboundUpdateAttributesPacket";
const DELTA:&str="net/minecraft/network/protocol/game/VecDelta";
const POS_ROT:&str="ClientboundMoveEntityPacket$PosRot";
const PASSENGERS:&str="ClientboundSetPassengersPacket";
const ROTATE: &str = "ClientboundMoveEntityPacket$Rot";
const INFO_ENTRY:&str="net/minecraft/network/protocol/game/ClientboundPlayerInfoUpdatePacket$Entry";
const INFO:&str="ClientboundPlayerInfoUpdatePacket";
const REMOVE_INFO: &str = "ClientboundPlayerInfoRemovePacket";
const PREFIX: &str = "net/minecraft/network/protocol/game/";

fn kind(name: &str) -> Option<&str> {
    match name.strip_prefix(PREFIX)? {
        packet @ (TAB_LIST | scores::SET | scores::DISPLAY | scores::SCORE | scores::RESET | POS_ROT | PASSENGERS | BLOCK_UPDATE | SWING | HEAD | EQUIPMENT | ATTRIBUTES | team::PACKET | BUNDLE | ADD | REMOVE | METADATA | maps::PACKET | ROTATE | INFO | REMOVE_INFO | TELEPORT | MOTION) => Some(packet),
        _ => None,
    }
}

pub(super) fn native(class: &str) -> bool {
    protocol::native(class)||component::native(class)||position::native(class)||spawn::native(class)||channel::native(class)||matches!(class,CHAT|PAYLOAD|DISCARDED)||equipment::native(class)||synced::native(class)||maps::native(class)||scores::native(class)||team::native(class)||entity::native(class)||delta::native(class)||matches!(class,DELTA|ANIMATION|VEC|PACKET|POSITION|INFO_ENTRY) || kind(class).is_some() || data::native(class)
}

pub(super) fn assignable(name:&str, target:&str) -> bool {
    scores::assignable(name,target)||protocol::assignable(name,target)||component::assignable(name,target)||position::assignable(name,target)||channel::assignable(name,target)||delta::assignable(name,target)||target == PACKET && (matches!(name,CHAT|PAYLOAD)||kind(name).is_some()) || data::assignable(name,target)
}

impl Execution<'_> {
    fn packet_text(&self,value:Value)->Result<&str>{
        let text=self.text(value)?;
        if text.encode_utf16().count()>32767{return Err(Fault::invalid("packet string too long"));}
        Ok(text)
    }

    pub(super) fn packet_field(&mut self, m:Member<'_>)->Result<Option<Value>> {
        if let Some(value)=self.transport_field(m)?{return Ok(Some(value));}
        if let Some(value)=self.protocol_field(m)?{return Ok(Some(value));}
        if m.class==scores::CRITERIA && m.name=="DUMMY" {return self.named(m.class,"dummy").map(Some);}
        if m.class==scores::BLANK && m.name=="INSTANCE" {return self.named(m.class,"INSTANCE").map(Some);}
        if m.class==DELTA&&m.name=="ZERO"{return self.named(DELTA,"ZERO").map(Some);}
        if m.class==position::BLOCK&&m.name=="ZERO"{
            let zero=self.named(position::BLOCK,"ZERO")?;
            self.set_coordinates(zero,[0.;3])?;
            return Ok(Some(zero));
        }
        if m.class==ANIMATION && m.name=="DEFAULT" {return self.named(ANIMATION,"DEFAULT").map(Some);}
        if m.class==VEC&&matches!(m.name,"STREAM_CODEC"|"LP_STREAM_CODEC"){
            let marker=if m.name=="STREAM_CODEC"{delta::VEC_STREAM}else{delta::LP_STREAM};
            return self.allocate(super::codecs::STREAM,Data::Text(marker.into())).map(Some);
        }
        if m.class==VEC && m.name=="ZERO" {
            let object=self.named(VEC,"(0.0, 0.0, 0.0)")?;
            self.set_coordinates(object,[0.;3])?;
            return Ok(Some(object));
        }
        if m.class==component::PLAIN&&m.name=="EMPTY"{return self.allocate(component::PLAIN,Data::Text(String::new())).map(Some);}
        if m.class==component::STYLE&&m.name=="EMPTY"{return self.native_text_style(Default::default()).map(Some);}
        self.accessor_field(m)
    }

    pub(super) fn packet_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Null;
        let first=||arg(args,0);
        if maps::native(m.class) || kind(m.class)==Some(maps::PACKET) && m.name!="<init>" {
            return self.map_packet_api(m,this,args);
        }
        if let Some(value)=self.protocol_api(m,this,args)?{return Ok(Some(value));}
        if component::native(m.class)&&let Some(value)=self.native_chat_api(m,this,args)?{return Ok(Some(value));}
        if position::native(m.class){return self.native_position_method(m,this,args);}
        if delta::native(m.class){return self.native_delta_method(m,this,args);}
        if let Some(value)=self.spawn_api(m,this,args)?{return Ok(Some(value));}
        if matches!(m.class,spawn::ARMOR_STAND|spawn::SHULKER|spawn::CLOUD|spawn::MARKER){
            let parent=if matches!(m.class,spawn::CLOUD|spawn::MARKER){entity::ENTITY}else{entity::LIVING};
            return self.entity_method(Member::new(parent,m.name,m.descriptor),this,args);
        }
        if channel::native(m.class)&&let Some(value)=self.channel_api(m,this,args)?{return Ok(Some(value));}
        if equipment::native(m.class) && let Some(value)=self.equipment_method(m,this,args)?{return Ok(Some(value));}
        if synced::native(m.class) && let Some(value)=self.synced_method(m,this,args)? {return Ok(Some(value));}
        if let Some(value)=self.score_method(m,this,args)? {return Ok(Some(value));}
        if (team::native(m.class)||kind(m.class)==Some(team::PACKET)) && let Some(value)=self.team_method(m,this,args)?{return Ok(Some(value));}
        if entity::native(m.class) && let Some(value)=self.entity_method(m,this,args)? {return Ok(Some(value));}
        let result = match (m.class,m.name) {
            (ANIMATION,"<init>")=>{
                self.put(this,"type",first()?)?;
                self.put(this,"duration",arg(args,1)?)?;
                Null
            }
            (ty,"<init>") if kind(ty)==Some(INFO)=>{
                let entries=self.info_entries(arg(args,1)?)?;
                self.object_mut(this)?.data=Data::Values(vec![first()?,entries]);
                Null
            }
            (ty,"entries"|"actions") if kind(ty)==Some(INFO)=>arg(&self.vm.heap.values(this)?,usize::from(m.name=="entries"))?,
            (INFO_ENTRY,"<init>") if args.len()==1=>{
                self.populate_info(this,first()?)?;
                Null
            }
            (INFO_ENTRY,"<init>")=>{
                for (i,name) in ["profileId","profile","listed","latency","gameMode","displayName","showHat","listOrder","chatSession"].into_iter().enumerate(){
                    self.put(this,name,arg(args,i)?)?;
                }
                Null
            }
            (INFO_ENTRY, name) if self.object(this)?.get(name).is_some()=>self.field(this,name),
            (POSITION,"of") if args.len()==1=>{
                let source=first()?;
                let state=self.new_object(POSITION)?;
                for (name,method,desc) in [("position","position","()Lnet/minecraft/world/phys/Vec3;"),("deltaMovement","getDeltaMovement","()Lnet/minecraft/world/phys/Vec3;"),("yRot","getYRot","()F"),("xRot","getXRot","()F")]{
                    let value=self.virtual_call(source,method,desc,&[])?;
                    self.put(state,name,value)?;
                }
                state
            }
            (POSITION,"<init>")=>{
                for (i,key) in ["position","deltaMovement","yRot","xRot"].into_iter().enumerate(){
                    self.put(this,key,arg(args,i)?)?;
                }
                Null
            }
            (POSITION,"position"|"deltaMovement"|"yRot"|"xRot")=>self.field(this,m.name),
            (VEC,"<init>") => {
                let xyz=[first()?.double()?,arg(args,1)?.double()?,arg(args,2)?.double()?];
                self.set_coordinates(this,xyz)?;
                Null
            }
            (VEC,"x"|"y"|"z"|"getX"|"getY"|"getZ") => self.field(this,&m.name.trim_start_matches("get").to_ascii_lowercase()),
            (ty,"header"|"footer") if kind(ty)==Some(TAB_LIST)=>arg(&self.vm.heap.values(this)?,usize::from(m.name=="footer"))?,
            (CHAT,"content"|"overlay")=>arg(&self.vm.heap.values(this)?,usize::from(m.name=="overlay"))?,
            (ty,"id"|"packedItems") if kind(ty)==Some(METADATA)=>arg(&self.vm.heap.values(this)?,usize::from(m.name=="packedItems"))?,
            (ty,"subPackets") if kind(ty)==Some(BUNDLE)=>arg(&self.vm.heap.values(this)?,0)?,
            (ty,"teleport") if kind(ty)==Some(TELEPORT)=>self.allocate(ty,Data::Values(args.to_vec()))?,
            (PAYLOAD,"payload")=>arg(&self.vm.heap.values(this)?,0)?,
            (DISCARDED,"id"|"data")=>arg(&self.vm.heap.values(this)?,usize::from(m.name=="data"))?,
            (ty,"<init>") if matches!(ty,CHAT|PAYLOAD|DISCARDED)||kind(ty).is_some() => {
                self.object_mut(this)?.data=Data::Values(args.to_vec());
                Null
            }
            (CONNECTION,"disconnect") if m.descriptor=="(Lnet/minecraft/network/chat/Component;)V"=>{
                let reason=self.message(first()?)?;
                self.request_kick(self.id(this)?,&reason,"PLUGIN")?;
                Null
            }
            (CONNECTION,"resetPosition")=>{
                let id=self.id(this)?;
                self.server_mut()?.update_player(id,crate::PlayerUpdate::ResetPosition);
                Null
            }
            (CONNECTION,"internalTeleport")=>{
                let id=self.id(this)?;
                let change=self.movement_change(first()?,arg(args,1)?)?;
                self.server_mut()?.update_player(id,crate::PlayerUpdate::Teleport(change));
                Null
            }
            (_,"send"|"sendPacket") if self.vm.heap.class(this).ok()==Some(CONNECTION) => {
                let viewer=self.id(this)?;
                let packet=first()?;
                let class=self.vm.heap.class(packet)?;
                if class==PAYLOAD{
                    let payload=arg(&self.vm.heap.values(packet)?,0)?;
                    if self.vm.heap.class(payload)?!=DISCARDED{return Ok(None);}
                    let values=self.vm.heap.values(payload)?;
                    let channel=self.text(arg(&values,0)?)?.to_owned();
                    let bytes=self.bytes(arg(&values,1)?)?.to_vec();
                    drop(values);
                    if bytes.len()>super::messaging::MAX_PAYLOAD || !super::messaging::valid_channel(&channel){
                        return Err(Fault::invalid("invalid custom payload"));
                    }
                    if self.route_plugin_message(viewer,&channel,&bytes,false)?{
                        self.server_mut()?.plugin_message(viewer,&channel,&bytes);
                    }
                    return Ok(Some(Null));
                }
                if class==CHAT{
                    let args=self.vm.heap.values(packet)?;
                    let overlay=arg(&args,1)?.truth();
                    let message=self.message(arg(&args,0)?)?;
                    self.deliver_rich(crate::Sender::Player(viewer),&message,overlay)?;
                    return Ok(Some(Null));
                }
                if kind(class).is_none(){return Ok(None);}
                let packet=self.outbound_packet(viewer,packet)?;
                if packet==Null{return Ok(Some(Null));}
                let Some(name)=kind(self.vm.heap.class(packet)?) else{return Err(Fault::invalid("unsupported packet replacement"))};
                let bundle=name==BUNDLE;
                let values=if bundle {
                    let items=arg(&self.vm.heap.values(packet)?,0)?;
                    self.iterable_items(items)?
                } else {vec![packet]};
                if values.len()>4096 {return Err(Fault::invalid("too many bundled packets"));}
                self.charge(128+values.len()*32)?;
                let packets = values.into_iter().map(|p| self.entity_packet(p).map_err(|mut fault|{
                    if let Ok(name)=self.vm.heap.class(p){fault.trace.insert(0,format!("{name}.write"));}
                    fault
                })).collect::<Result<_>>()?;
                if !self.server_mut()?.entity_packets(viewer,packets,bundle) && self.server()?.player_name(viewer).is_some() {
                    return Err(Fault::invalid("invalid entity packet"));
                }
                Null
            }
            _=>return self.entity_data_api(m,this,args),
        };
        Ok(Some(result))
    }

    fn movement_change(&mut self,state:Value,flags:Value)->Result<crate::PositionMoveRotation>{
                let pos=self.coordinates(self.field(state,"position"))?;
                let delta=self.coordinates(self.field(state,"deltaMovement"))?;
                let rotation=[self.field(state,"yRot").float()?,self.field(state,"xRot").float()?];
                if !pos.into_iter().chain(delta).all(f64::is_finite)||!rotation.into_iter().all(f32::is_finite){
                    return Err(Fault::invalid("non-finite teleport position"));
                }
                let mut relative=0;
                for flag in self.iterable_items(flags)?{
                    let index=self.field(flag,"ordinal").int()?;
                    if !(0..9).contains(&index){return Err(Fault::invalid("invalid relative flag"));}
                    relative|=1<<index;
                }
        Ok(crate::PositionMoveRotation{position:pos,motion:delta,rotation,relatives:relative})
    }

    fn entity_packet(&mut self,packet:Value)->Result<EntityPacket> {
        let name=self.vm.heap.class(packet)?.to_owned();
        let values=self.vm.heap.values(packet)?.to_vec();
        let at=|i|arg(&values,i);
        Ok(match kind(&name) {
            Some(BLOCK_UPDATE)=>EntityPacket::Block(self.position_from(&[at(0)?])?,self.state_id(at(1)?)?),
            Some(SWING)=>{
                let event=at(2)?;
                let animation=if self.text(event).ok()==Some("DEFAULT"){None}else{
                    Some((self.field(self.field(event,"type"),"ordinal").int()?,self.field(event,"duration").int()?))
                };
                EntityPacket::Swing(self.entity_network_id(at(0)?)?,self.field(at(1)?,"ordinal").int()?,animation)
            }
            Some(HEAD)=>EntityPacket::Head(self.entity_network_id(at(0)?)?,at(1)?.int()? as i8),
            Some(PASSENGERS) if matches!(at(0)?,Value::Int(_))=>{
                let passengers=self.vm.heap.values(at(1)?)?.iter().map(|v|v.int()).collect::<Result<_>>()?;
                EntityPacket::Passengers(at(0)?.int()?,passengers)
            }
            Some(EQUIPMENT)=>self.equipment_packet(at(0)?.int()?,at(1)?)?,
            Some(ATTRIBUTES)=>self.attribute_packet(at(0)?.int()?,at(1)?)?,
            Some(TAB_LIST)=>EntityPacket::TabList(self.message(at(0)?)?,self.message(at(1)?)?),
            Some(kind @ (scores::SET|scores::DISPLAY|scores::SCORE|scores::RESET))=>self.score_packet(kind,&values)?,
            Some(team::PACKET)=>self.team_packet(&values)?,
            Some(ADD) => {
                let position=[at(2)?.double()?,at(3)?.double()?,at(4)?.double()?];
                let motion=self.coordinates(at(9)?)?;
                let rotation=[at(6)?.float()?,at(5)?.float()?,at(10)?.double()? as f32];
                if !position.into_iter().chain(motion).all(f64::is_finite) || !rotation.into_iter().all(f32::is_finite) {
                    return Err(Fault::invalid("non-finite spawn position"));
                }
                EntityPacket::Add { id:at(0)?.int()?,uuid:self.id(at(1)?)?,position,motion,rotation,
                    kind:self.text(at(7)?)?.to_owned(), data:at(8)?.int()? }
            }
            Some(REMOVE) => EntityPacket::Remove(self.iterable_items(at(0)?)?.into_iter().map(Value::int).collect::<Result<_>>()?),
            Some(INFO) => self.player_info_packet(at(0)?,at(1)?)?,
            Some(PASSENGERS)=>{
                let vehicle=at(0)?;
                let passengers=self.native_passengers(vehicle)?.into_iter().map(|v|self.entity_network_id(v)).collect::<Result<_>>()?;
                EntityPacket::Passengers(self.entity_network_id(vehicle)?,passengers)
            }
            Some(POS_ROT)=>{
                let delta=match self.linear_delta(at(1)?)?{
                    Some(delta)=>delta,
                    None if self.text(at(1)?)?=="ZERO"=>[0;3],
                    None=>return Err(Fault::invalid("unsupported movement delta")),
                };
                EntityPacket::MoveRotate(at(0)?.int()?,delta,[at(2)?.int()? as i8,at(3)?.int()? as i8],at(4)?.truth())
            }
            Some(REMOVE_INFO) => {
                let ids=self.iterable_items(at(0)?)?.into_iter().map(|v|self.id(v)).collect::<Result<_>>()?;
                EntityPacket::PlayerRemove(ids)
            }
            Some(TELEPORT)=>{
                let state=at(1)?;
                EntityPacket::Teleport(at(0)?.int()?,self.movement_change(state,at(2)?)?,at(3)?.truth())
            }
            Some(MOTION)=>EntityPacket::Motion(at(0)?.int()?,self.coordinates(at(1)?)?),
            Some(ROTATE)=>EntityPacket::Rotate(at(0)?.int()?,at(1)?.int()? as i8,at(2)?.int()? as i8,at(3)?.truth()),
            Some(maps::PACKET) => self.map_packet(&values)?,
            Some(METADATA) => EntityPacket::Data(at(0)?.int()?,self.metadata_values(at(1)?)?),
            _=>return Err(Fault::invalid(format!("unsupported entity packet {name}"))),
        })
    }
}
