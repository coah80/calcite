use calcite_data::packets::{configuration,handshake,login,status,play::{clientbound,serverbound}};
use calcite_protocol::Reader;

use super::{CHAT,PACKET,kind};
use super::super::codecs::{STREAM,DECODER,ENCODER};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const PROTOCOLS:&str="net/minecraft/network/protocol/game/GameProtocols";
const CONFIGURATION:&str="net/minecraft/network/protocol/configuration/ConfigurationProtocols";
const LOGIN:&str="net/minecraft/network/protocol/login/LoginProtocols";
const STATUS:&str="net/minecraft/network/protocol/status/StatusProtocols";
const HANDSHAKE:&str="net/minecraft/network/protocol/handshake/HandshakeProtocols";
const TEMPLATE:&str="net/minecraft/network/protocol/SimpleUnboundProtocol";
const MODIFIER:&str="net/minecraft/network/protocol/CodecModifier";
const INFO:&str="net/minecraft/network/ProtocolInfo";
const TYPE:&str="net/minecraft/network/protocol/PacketType";
const FLOW:&str="net/minecraft/network/protocol/PacketFlow";
const STATE:&str="net/minecraft/network/ConnectionProtocol";
pub(in crate::api) const CODEC:&str="net/minecraft/network/codec/IdDispatchCodec";
const ENTRY:&str="net/minecraft/network/codec/IdDispatchCodec$Entry";
const HEALTH:&str="net/minecraft/network/protocol/game/ClientboundSetHealthPacket";
const REMOVE:&str="net/minecraft/network/protocol/game/ClientboundRemoveEntitiesPacket";
const CUSTOM_PAYLOAD:&str="net/minecraft/network/protocol/common/ServerboundCustomPayloadPacket";
const MAPPED_CODEC:&str="net/minecraft/network/codec/StreamCodec$4";
pub(in crate::api) const PAYLOAD_CODEC:&str="net/minecraft/network/protocol/common/custom/CustomPacketPayload$1";

pub(super) fn native(name:&str)->bool{
    matches!(name,PROTOCOLS|CONFIGURATION|LOGIN|STATUS|HANDSHAKE|TEMPLATE|MODIFIER|INFO|TYPE|ENTRY|CODEC|HEALTH)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(CODEC,STREAM|DECODER|ENCODER)|(HEALTH,PACKET))||target==PACKET&&serverbound(name)
}

fn invalid()->Fault{Fault::new("io/netty/handler/codec/DecoderException","invalid or unsupported game packet")}

fn packets(state:&str)->(&'static [&'static str],&'static [(&'static str,&'static str)]){
    match state{
        "CONFIGURATION"=>(&configuration::clientbound::NAMES,&configuration::serverbound::BY_ID),
        "LOGIN"=>(&login::clientbound::NAMES,&login::serverbound::BY_ID),
        "STATUS"=>(&status::clientbound::NAMES,&status::serverbound::BY_ID),
        "HANDSHAKING"=>(&[],&handshake::serverbound::BY_ID),
        _=>(&clientbound::NAMES,&serverbound::BY_ID),
    }
}

fn packet_name(state:&str,client:bool,index:usize)->Option<&'static str>{
    let (outgoing,incoming)=packets(state);
    if client{outgoing.get(index).copied()}
    else{let (key,_)=incoming.get(index)?;Some(key.strip_prefix("minecraft:").unwrap_or(key))}
}

fn serverbound_class(state:&str,index:usize)->Option<String>{
    let (_,name)=packets(state).1.get(index)?;
    ["game","common","ping","cookie","configuration","login","status","handshake"].iter()
        .map(|package|format!("net/minecraft/network/protocol/{package}/{name}"))
        .find(|class|calcite_data::vanilla_class(class).is_some())
}

pub(in crate::api) fn serverbound(class:&str)->bool{
    class.starts_with("net/minecraft/network/protocol/")&&class.rsplit('/').next().is_some_and(|name|name.starts_with("Serverbound")&&name.ends_with("Packet"))
}

fn clientbound_index(class:&str)->Option<i32>{
    let packet=class.strip_prefix("net/minecraft/network/protocol/game/Clientbound")?.strip_suffix("Packet")?;
    let mut name=String::new();
    for c in packet.chars(){
        if c.is_ascii_uppercase()&&!name.is_empty(){name.push('_');}
        name.push(c.to_ascii_lowercase());
    }
    clientbound::NAMES.iter().position(|known|*known==name).map(|index|index as i32)
}

fn flow(client:bool)->&'static str{if client{"CLIENTBOUND"}else{"SERVERBOUND"}}

fn type_name(client:bool,field:&str)->String{
    ["PLAY","CONFIGURATION","LOGIN","STATUS","HANDSHAKING"].into_iter().flat_map(|state|{
        let (outgoing,incoming)=packets(state);
        let names:Vec<&str>=if client{outgoing.to_vec()}else{incoming.iter().map(|(key,_)|key.strip_prefix("minecraft:").unwrap_or(key)).collect()};
        names
    }).find(|name|name.replace('/',"_").eq_ignore_ascii_case(field)).map_or_else(||field.to_ascii_lowercase(),str::to_owned)
}

impl Execution<'_>{
    fn game_packet_type(&mut self,client:bool,name:&str)->Result<Value>{
        let key=format!("{}:minecraft:{name}",flow(client));
        let value=self.named(TYPE,&key)?;
        if self.field(value,"id")==Value::Null{
            let id=self.key_class(name,super::super::keys::IDENTIFIER)?;
            let direction=self.enum_value(FLOW,flow(client))?;
            self.put(value,"id",id)?;
            self.put(value,"flow",direction)?;
        }
        Ok(value)
    }

    pub(super) fn protocol_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        let state=match m.class{
            PROTOCOLS=>"PLAY",CONFIGURATION=>"CONFIGURATION",LOGIN=>"LOGIN",STATUS=>"STATUS",HANDSHAKE=>"HANDSHAKING",_=>"",
        };
        if !state.is_empty(){
            let direction=m.name.trim_end_matches("_TEMPLATE");
            if matches!(direction,"SERVERBOUND"|"CLIENTBOUND")&&!(state=="HANDSHAKING"&&direction=="CLIENTBOUND"){
                let kind=if m.name==direction{INFO}else{TEMPLATE};
                let value=self.named(kind,&format!("{state}:{direction}"))?;
                let phase=self.enum_value(STATE,state)?;
                let flow=self.enum_value(FLOW,direction)?;
                self.put(value,"state",phase)?;
                self.put(value,"flow",flow)?;
                return Ok(Some(value));
            }
        }
        if m.class==PROTOCOLS&&m.name=="HAS_INFINITE_MATERIALS"{return self.named(MODIFIER,m.name).map(Some);}
        if m.class=="net/minecraft/network/protocol/handshake/HandshakePacketTypes"&&m.name=="CLIENT_INTENTION"{
            return self.game_packet_type(false,"intention").map(Some);
        }
        if m.class.starts_with("net/minecraft/network/protocol/")&&m.class.ends_with("PacketTypes")
            &&m.descriptor=="Lnet/minecraft/network/protocol/PacketType;"
            &&let Some((direction,key))=m.name.split_once('_')&&matches!(direction,"CLIENTBOUND"|"SERVERBOUND"){
            let client=direction=="CLIENTBOUND";
            return self.game_packet_type(client,&type_name(client,key)).map(Some);
        }
        if m.class==CUSTOM_PAYLOAD&&m.name=="STREAM_CODEC"{
            let codec=self.named(MAPPED_CODEC,m.class)?;
            let outer=format!("{MAPPED_CODEC}.this$0");
            if self.field(codec,&outer)==Value::Null{
                let payloads=self.named(PAYLOAD_CODEC,m.class)?;
                let types=self.allocate("java/util/HashMap",Data::Map(Vec::new()))?;
                self.put(payloads,&format!("{PAYLOAD_CODEC}.val$idToType"),types)?;
                self.put(codec,&outer,payloads)?;
            }
            return Ok(Some(codec));
        }
        if m.name=="STREAM_CODEC"&&let Some(index)=clientbound_index(m.class){
            let serializer=self.named(STREAM,m.class)?;
            self.put(serializer,"packetIndex",Value::Int(index))?;
            self.put(serializer,"outgoing",true.into())?;
            return Ok(Some(serializer));
        }
        Ok(None)
    }

    fn protocol_codec(&mut self,info:Value)->Result<Value>{
        let codec=self.named(CODEC,&self.text(info)?.to_owned())?;
        let state=self.field(info,"state");
        let phase=self.text(state)?.to_owned();
        let client=self.text(self.field(info,"flow"))?=="CLIENTBOUND";
        if self.field(codec,"toId")!=Value::Null{return Ok(codec);}
        self.put(codec,"state",state)?;
        self.put(codec,"outgoing",client.into())?;
        let (outgoing,incoming)=packets(&phase);
        let count=if client{outgoing.len()}else{incoming.len()};
        let mut entries=Vec::with_capacity(count);
        let mut ids=Vec::with_capacity(count);
        for index in 0..count{
            let name=packet_name(&phase,client,index).ok_or_else(invalid)?;
            let ty=self.game_packet_type(client,name)?;
            let ordinal=Value::Int(index as i32);
            ids.push((ty,self.boxed("java/lang/Integer",ordinal)?));
            let serializer=self.allocate(STREAM,Data::Empty)?;
            self.put(serializer,"packetIndex",ordinal)?;
            self.put(serializer,"state",state)?;
            self.put(serializer,"outgoing",client.into())?;
            let entry=self.new_object(ENTRY)?;
            self.put(entry,"type",ty)?;
            self.put(entry,"serializer",serializer)?;
            entries.push(entry);
        }
        let map=self.allocate("it/unimi/dsi/fastutil/objects/Object2IntOpenHashMap",Data::Map(ids))?;
        let entries=self.list(entries)?;
        self.put(codec,"toId",map)?;
        self.put(codec,"byId",entries)?;
        Ok(codec)
    }

    fn encode_game_packet(&mut self,packet:Value)->Result<Vec<u8>>{
        let class=self.vm.heap.class(packet)?;
        if class==CHAT{
            let args=self.vm.heap.values(packet)?;
            let overlay=arg(&args,1)?.truth();
            let message=self.message(arg(&args,0)?)?;
            return Ok(calcite_protocol::play::system_chat(&crate::message_tag(&message),overlay));
        }
        if class==HEALTH{
            let args=self.vm.heap.values(packet)?;
            return Ok(calcite_protocol::play::set_health(arg(&args,0)?.float()?,arg(&args,1)?.int()?,arg(&args,2)?.float()?));
        }
        let values=self.entity_packet(packet)?;
        self.server()?.encode_entity_packet(values).ok_or_else(||Fault::new("io/netty/handler/codec/EncoderException","could not encode packet"))
    }

    pub(in crate::api) fn serverbound_packet(&mut self,bytes:Vec<u8>)->Result<Value>{
        self.incoming_packet("PLAY",bytes)
    }

    fn incoming_packet(&mut self,phase:&str,bytes:Vec<u8>)->Result<Value>{
        let index=Reader::new(&bytes).varint().map_err(|_|invalid())?;
        let class=usize::try_from(index).ok().and_then(|i|serverbound_class(phase,i)).ok_or_else(invalid)?;
        let packet=self.allocate(&class,Data::Bytes(bytes))?;
        let state=self.enum_value(STATE,phase)?;
        self.put(packet,"state",state)?;
        Ok(packet)
    }

    pub(in crate::api) fn serverbound_bytes(&self,packet:Value)->Result<Option<Vec<u8>>>{
        if !serverbound(self.vm.heap.class(packet)?){return Ok(None);}
        match &self.object(packet)?.data{Data::Bytes(bytes)=>Ok(Some(bytes.clone())),_=>Ok(None)}
    }

    fn serverbound_index(&self,packet:Value)->Result<i32>{
        let bytes=self.serverbound_bytes(packet)?.ok_or_else(invalid)?;
        Reader::new(&bytes).varint().map_err(|_|invalid())
    }

    fn decode_game_packet(&mut self,buffer:Value,index:Option<i32>)->Result<Value>{
        let id=if let Some(index)=index{index}else{self.read_packet(buffer,|r|r.varint().map_err(|_|invalid()))?};
        let (class,args)=match id{
            clientbound::SYSTEM_CHAT=>{
                let (tag,overlay)=self.read_packet(buffer,|r|{
                    let (tag,n)=calcite_nbt::read_any_prefix(r.upcoming(),&mut calcite_nbt::Accounter::new(2<<20)).map_err(|_|invalid())?;
                    r.bytes(n).map_err(|_|invalid())?;
                    Ok((tag.ok_or_else(invalid)?,r.bool().map_err(|_|invalid())?))
                })?;
                let message=self.allocate(super::data::COMPONENT,Data::Rich(Box::new(crate::Message::from_tag(&tag))))?;
                (CHAT.to_owned(),vec![message,overlay.into()])
            }
            clientbound::REMOVE_ENTITIES=>{
                let ids=self.read_packet(buffer,|r|{
                    let n=r.length(65536).map_err(|_|invalid())?;
                    (0..n).map(|_|r.varint().map(Value::Int).map_err(|_|invalid())).collect::<Result<_>>()
                })?;
                (REMOVE.to_owned(),vec![self.allocate("[I",Data::Values(ids))?])
            }
            clientbound::ROTATE_HEAD=>{
                let values=self.read_packet(buffer,|r|Ok(vec![Value::Int(r.varint().map_err(|_|invalid())?),Value::Int(i32::from(r.i8().map_err(|_|invalid())?))]))?;
                (super::PREFIX.to_owned()+super::HEAD,values)
            }
            clientbound::SET_PASSENGERS=>{
                let (vehicle,passengers)=self.read_packet(buffer,|r|{
                    let vehicle=r.varint().map_err(|_|invalid())?;
                    let n=r.length(65536).map_err(|_|invalid())?;
                    let passengers=(0..n).map(|_|r.varint().map(Value::Int).map_err(|_|invalid())).collect::<Result<Vec<_>>>()?;
                    Ok((vehicle,passengers))
                })?;
                let passengers=self.allocate("[I",Data::Values(passengers))?;
                (super::PREFIX.to_owned()+super::PASSENGERS,vec![Value::Int(vehicle),passengers])
            }
            clientbound::SET_HEALTH=>{
                let values=self.read_packet(buffer,|r|Ok(vec![Value::Float(r.f32().map_err(|_|invalid())?),Value::Int(r.varint().map_err(|_|invalid())?),Value::Float(r.f32().map_err(|_|invalid())?)]))?;
                (HEALTH.to_owned(),values)
            }
            _=>return Err(invalid())
        };
        self.allocate(&class,Data::Values(args))
    }

    pub(in crate::api) fn protocol_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (TEMPLATE,"bind")=>{
                let info=self.allocate(INFO,Data::Text(self.text(this)?.to_owned()))?;
                self.put(info,"state",self.field(this,"state"))?;
                self.put(info,"flow",self.field(this,"flow"))?;
                self.put(info,"decorator",first()?)?;
                info
            }
            (MODIFIER,"apply")=>first()?,
            (INFO,"id")=>self.field(this,"state"),
            (INFO,"flow")=>self.field(this,"flow"),
            (INFO,"codec")=>self.protocol_codec(this)?,
            (TYPE,"id"|"flow")|(ENTRY,"serializer"|"type")=>self.field(this,m.name),
            (TYPE,"toString")=>self.string(self.text(this)?.to_owned())?,
            (HEALTH,"<init>")=>{self.object_mut(this)?.data=Data::Values(args.to_vec());Value::Null}
            (HEALTH,"health"|"getHealth"|"food"|"getFood"|"saturation"|"getSaturation")=>{
                let index=match m.name{"health"|"getHealth"=>0,"food"|"getFood"=>1,_=>2};
                arg(&self.vm.heap.values(this)?,index)?
            }
            (CODEC|STREAM|ENCODER|DECODER,"encode"|"decode")=>{
                let index=self.field(this,"packetIndex").int().ok();
                let outgoing=self.field(this,"outgoing").truth();
                let phase=self.text(self.field(this,"state")).unwrap_or("PLAY").to_owned();
                if !outgoing{
                    if m.name=="decode"{
                        let mut bytes=Vec::new();
                        if let Some(index)=index{calcite_protocol::write_varint(&mut bytes,index);}
                        bytes.extend(self.read_packet(first()?,|r|{
                            let rest=r.upcoming().to_vec();
                            r.bytes(rest.len()).map_err(|_|invalid())?;
                            Ok(rest)
                        })?);
                        return self.incoming_packet(&phase,bytes).map(Some);
                    }
                    let packet=arg(args,1)?;
                    if self.text(self.field(packet,"state")).unwrap_or("PLAY")!=phase{return Err(invalid());}
                    let bytes=self.serverbound_bytes(packet)?.ok_or_else(invalid)?;
                    let mut input=Reader::new(&bytes);
                    if let Some(expected)=index&&input.varint().map_err(|_|invalid())?!=expected{return Err(invalid());}
                    self.write_packet_bytes(first()?,input.upcoming())?;
                    return Ok(Some(Value::Null));
                }
                if phase!="PLAY"{return Err(invalid());}
                if m.name=="decode"{self.decode_game_packet(first()?,index)?}else{
                    let bytes=self.encode_game_packet(arg(args,1)?)?;
                    let mut input=Reader::new(&bytes);
                    if let Some(expected)=index&&input.varint().map_err(|_|invalid())?!=expected{return Err(invalid());}
                    self.write_packet_bytes(first()?,input.upcoming())?;
                    Value::Null
                }
            }
            (_,"type") if self.serverbound_bytes(this).is_ok_and(|bytes|bytes.is_some())=>{
                let index=self.serverbound_index(this)?;
                self.game_packet_type(false,packet_name(self.text(self.field(this,"state")).unwrap_or("PLAY"),false,index as usize).ok_or_else(invalid)?)?
            }
            (_,"type") if self.vm.heap.class(this).is_ok_and(|c|matches!(c,HEALTH|CHAT)||kind(c).is_some())=>{
                let bytes=self.encode_game_packet(this)?;
                let index=Reader::new(&bytes).varint().map_err(|_|invalid())?;
                self.game_packet_type(true,packet_name("PLAY",true,index as usize).ok_or_else(invalid)?)?
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
