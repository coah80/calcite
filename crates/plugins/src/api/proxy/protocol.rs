use super::{V_SERVER,channels,network::{V_PROTOCOL,V_LINK},players::{INBOUND,V_PLAYER},requests::STATUS};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const SERVER:&str="com/velocitypowered/proxy/VelocityServer";
const REGISTERED:&str="com/velocitypowered/proxy/server/VelocityRegisteredServer";
const PLAYER:&str="com/velocitypowered/proxy/connection/client/ConnectedPlayer";
const BACKEND:&str="com/velocitypowered/proxy/connection/backend/VelocityServerConnection";
const BACKEND_PLAY:&str="com/velocitypowered/proxy/connection/backend/BackendPlaySessionHandler";
const BACKEND_CONFIG:&str="com/velocitypowered/proxy/connection/backend/ConfigSessionHandler";
const SESSION:&str="com/velocitypowered/proxy/connection/MinecraftSessionHandler";
const PHASES:&str="com/velocitypowered/proxy/connection/backend/BackendConnectionPhases";
const PHASE:&str="com/velocitypowered/proxy/connection/backend/BackendConnectionPhase";
const CLIENT_PHASE:&str="com/velocitypowered/proxy/connection/client/ClientConnectionPhase";
pub(super) const STATE:&str="com/velocitypowered/proxy/protocol/StateRegistry";
pub(super) const DIRECTION:&str="com/velocitypowered/proxy/protocol/ProtocolUtils$Direction";
const INTENT:&str="com/velocitypowered/api/network/HandshakeIntent";
pub(super) const BUFFER:&str="com/velocitypowered/natives/util/BufferPreference";
const DECODER:&str="com/velocitypowered/proxy/protocol/netty/MinecraftDecoder";
const LIMITERS:&str="com/velocitypowered/proxy/util/ratelimit/Ratelimiters";
const LIMITER:&str="com/velocitypowered/proxy/util/ratelimit/Ratelimiter";
const ENCODER:&str="com/velocitypowered/proxy/protocol/netty/MinecraftCompressorAndLengthEncoder";
pub(super) const STATUS_REQUEST:&str="com/velocitypowered/proxy/protocol/packet/StatusRequestPacket";
pub(super) const STATUS_RESPONSE:&str="com/velocitypowered/proxy/protocol/packet/StatusResponsePacket";
pub(super) const STATUS_PING:&str="com/velocitypowered/proxy/protocol/packet/StatusPingPacket";
pub(super) const DISCONNECT:&str="com/velocitypowered/proxy/protocol/packet/DisconnectPacket";
pub(super) const TRISTATE:&str="com/velocitypowered/api/permission/Tristate";
pub(super) const LOGIN_STATUS:&str="com/velocitypowered/api/event/connection/DisconnectEvent$LoginStatus";

macro_rules! protocols {
    ($($version:literal => $id:literal),*) => {
        const VERSIONS:&[&str]=&["UNKNOWN","LEGACY",$(concat!("MINECRAFT_",$version)),*];
        pub(super) const IDS:&[i32]=&[-1,-2,$($id),*];
    }
}

protocols!(
    "1_7_2"=>4,"1_7_6"=>5,"1_8"=>47,"1_9"=>107,"1_9_1"=>108,"1_9_2"=>109,"1_9_4"=>110,
    "1_10"=>210,"1_11"=>315,"1_11_1"=>316,"1_12"=>335,"1_12_1"=>338,"1_12_2"=>340,
    "1_13"=>393,"1_13_1"=>401,"1_13_2"=>404,"1_14"=>477,"1_14_1"=>480,"1_14_2"=>485,
    "1_14_3"=>490,"1_14_4"=>498,"1_15"=>573,"1_15_1"=>575,"1_15_2"=>578,"1_16"=>735,
    "1_16_1"=>736,"1_16_2"=>751,"1_16_3"=>753,"1_16_4"=>754,"1_17"=>755,"1_17_1"=>756,
    "1_18"=>757,"1_18_2"=>758,"1_19"=>759,"1_19_1"=>760,"1_19_3"=>761,"1_19_4"=>762,
    "1_20"=>763,"1_20_2"=>764,"1_20_3"=>765,"1_20_5"=>766,"1_21"=>767,"1_21_2"=>768,
    "1_21_4"=>769,"1_21_5"=>770,"1_21_6"=>771,"1_21_7"=>772,"1_21_9"=>773,"1_21_11"=>774,
    "26_1"=>775,"26_2"=>776,"26_3"=>777,"26_4"=>778,"26_4_1"=>779
);

fn constants(class:&str)->Option<&'static [&'static str]>{
    Some(match class{
        "com/velocitypowered/api/event/PostOrder"=>&["FIRST","EARLY","NORMAL","LATE","LAST"],
        TRISTATE=>&["TRUE","FALSE","UNDEFINED"],
        LOGIN_STATUS=>&["SUCCESSFUL_LOGIN","CONFLICTING_LOGIN","CANCELLED_BY_USER_BEFORE_COMPLETE","PRE_SERVER_JOIN","CANCELLED_BY_PROXY"],
        STATUS=>&["SUCCESS","ALREADY_CONNECTED","CONNECTION_IN_PROGRESS","CONNECTION_CANCELLED","SERVER_DISCONNECTED"],
        STATE=>&["HANDSHAKE","STATUS","LOGIN","CONFIG","PLAY"],
        "com/velocitypowered/proxy/protocol/VelocityConnectionEvent"=>&["COMPRESSION_ENABLED","COMPRESSION_DISABLED","ENCRYPTION_ENABLED"],
        super::network::FORWARDING=>&["NONE","LEGACY","BUNGEEGUARD","MODERN"],
        DIRECTION=>&["SERVERBOUND","CLIENTBOUND"],
        INTENT=>&["STATUS","LOGIN","TRANSFER"],
        BUFFER=>&["HEAP_PREFERRED","HEAP_REQUIRED","DIRECT_PREFERRED","DIRECT_REQUIRED"],
        V_PROTOCOL=>VERSIONS,
        _=>return None,
    })
}

pub(super) fn native(class:&str)->bool{
    constants(class).is_some()||matches!(class,SERVER|REGISTERED|PLAYER|BACKEND|PHASES|PHASE|CLIENT_PHASE|DECODER|ENCODER|DISCONNECT|STATUS_REQUEST|STATUS_RESPONSE|STATUS_PING|LIMITERS|LIMITER|
        SESSION|BACKEND_PLAY|BACKEND_CONFIG|"com/velocitypowered/proxy/protocol/MinecraftPacket")
}

pub(super) fn interface(class:&str)->&str{
    match class{
        SERVER=>V_SERVER,
        super::VELOCITY_EVENTS=>super::EVENTS,
        REGISTERED=>super::network::V_REGISTERED,
        PLAYER=>V_PLAYER,
        BACKEND=>V_LINK,
        _=>class,
    }
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(V_SERVER,SERVER)|(V_PLAYER,PLAYER)|(PLAYER,V_PLAYER|INBOUND)|(V_LINK,BACKEND)|(super::network::V_REGISTERED,REGISTERED)|
        (BACKEND_PLAY|BACKEND_CONFIG|channels::V_HANDSHAKE_SESSION|channels::V_LOGIN|channels::V_AUTH|channels::V_PLAY,SESSION)|
        (super::codecs::MESSAGE|super::codecs::LOGIN_MESSAGE,"io/netty/buffer/ByteBufHolder"|"io/netty/util/ReferenceCounted")|
        (DISCONNECT|STATUS_REQUEST|STATUS_RESPONSE|STATUS_PING|channels::V_HANDSHAKE|channels::V_HELLO|super::encryption::RESPONSE|super::registry::RESPAWN|super::registry::PLAYER_LIST|super::registry::UPSERT_INFO|super::registry::REMOVE_INFO|super::codecs::MESSAGE|super::codecs::LOGIN_MESSAGE,"com/velocitypowered/proxy/protocol/MinecraftPacket")|
        (DECODER|channels::V_CONNECTION,"io/netty/channel/ChannelInboundHandler"|"io/netty/channel/ChannelHandler"|"io/netty/channel/SimpleChannelInboundHandler")|
        (ENCODER,"io/netty/channel/ChannelOutboundHandler"|"io/netty/channel/ChannelHandler"|"io/netty/handler/codec/MessageToByteEncoder"))
        ||constants(name).is_some()&&matches!(target,"java/lang/Enum"|"java/lang/Comparable")
}

impl Execution<'_>{
    pub(super) fn velocity_constant(&mut self,class:&str,name:&str)->Result<Value>{
        let index=constants(class).and_then(|names|names.iter().position(|&s|s==name))
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException",format!("no constant {class}.{name}")))?;
        if class==V_PROTOCOL{
            let mirror=self.vm.heap.class_object(self.owner,class)?;
            let cached=self.field(mirror,name);
            if cached!=Value::Null{return Ok(cached);}
            let label=name.trim_start_matches("MINECRAFT_").replace('_',".");
            let value=self.named(class,&label)?;
            let symbol=self.string(name)?;
            let version=self.string(label)?;
            self.put(value,"versionName",version)?;
            self.put(value,"symbol",symbol)?;
            self.put(value,"ordinal",Value::Int(index as i32))?;
            self.put(mirror,name,value)?;
            return Ok(value);
        }
        let value=self.named(class,name)?;
        self.set_enum_identity(value,name,index)?;
        if class==STATE&&self.field(value,"clientbound")==Value::Null{
            for side in ["clientbound","serverbound"]{
                let direction=self.velocity_constant(DIRECTION,&side.to_ascii_uppercase())?;
                let packets=self.packet_registry(value,direction)?;
                self.put(value,side,packets)?;
            }
        }
        Ok(value)
    }

    pub(super) fn player_protocol(&mut self,player:Value)->Result<Value>{
        let connection=self.field(player,"connection");
        if connection!=Value::Null{return self.virtual_call(connection,"getProtocolVersion","()Lcom/velocitypowered/api/network/ProtocolVersion;",&[]);}
        let network=self.network_connection(self.id(player)?)?;
        let version=self.field(self.field(network,"inbound"),"protocolVersion");
        if version==Value::Null{self.velocity_version(self.vm.environment.protocol)}else{Ok(version)}
    }

    pub(super) fn velocity_version(&mut self,id:i32)->Result<Value>{
        self.velocity_constant(V_PROTOCOL,VERSIONS[IDS.iter().position(|&v|v==id).unwrap_or(0)])
    }

    pub(in crate::api) fn proxy_field(&mut self,field:Member<'_>)->Result<Option<Value>>{
        if field.class==super::encryption::BUNGEE_UTIL&&field.name=="keys"{
            let server=self.named(super::B_SERVER,"Calcite")?;
            return self.proxy_server_key_pair(server).map(Some);
        }
        if crate::sponge::visible(self,field.class){return crate::sponge::field(self,field);}
        if let Some(value)=self.proxy_codec_field(field)?{return Ok(Some(value));}
        let value=match (field.class,field.name){
            (V_PROTOCOL,"MAXIMUM_VERSION")=>self.velocity_version(self.vm.environment.protocol)?,
            (V_PROTOCOL,"MINIMUM_VERSION")=>self.velocity_version(4)?,
            (V_PROTOCOL,"SUPPORTED_VERSIONS")=>{
                let class=self.vm.heap.class_object(self.owner,V_PROTOCOL)?;
                let cached=self.field(class,field.name);
                if cached!=Value::Null{return Ok(Some(cached));}
                let mut versions=Vec::new();
                for &id in &IDS[2..]{
                    if id<=self.vm.environment.protocol{versions.push(self.velocity_version(id)?);}
                }
                let values=self.set(versions)?;
                self.put(values,"immutable",true.into())?;
                self.put(class,field.name,values)?;
                values
            }
            (PHASES,"UNKNOWN"|"VANILLA")=>self.named(PHASE,field.name)?,
            (class,name) if constants(class).is_some_and(|names|names.contains(&name))=>self.velocity_constant(class,name)?,
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    fn decode_velocity_frame(&mut self,decoder:Value,input:Value)->Result<Value>{
        if !self.is_instance(input,"io/netty/buffer/ByteBuf")?{return Ok(input);}
        if self.text(self.field(decoder,"direction")).ok()==Some("CLIENTBOUND"){return Ok(input);}
        let bytes=self.packet_contents(input)?;
        match self.text(self.field(decoder,"state")).unwrap_or("HANDSHAKE"){
            "HANDSHAKE"=>{
                use calcite_protocol::handshake::{Intention,Intent};
                let frame=Intention::decode(bytes).map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","invalid handshake"))?;
                let packet=self.new_object(channels::V_HANDSHAKE)?;
                let host=self.string(frame.host)?;
                let version=self.velocity_version(frame.protocol_version)?;
                self.put(packet,&format!("{}.serverAddress",channels::V_HANDSHAKE),host)?;
                self.put(packet,"protocolVersion",version)?;
                self.put(packet,"port",Value::Int(i32::from(frame.port)))?;
                self.put(packet,"next",Value::Int(match frame.intent{Intent::Status=>1,Intent::Login=>2,Intent::Transfer=>3}))?;
                Ok(packet)
            }
            "STATUS"=>{
                use calcite_protocol::status::Serverbound;
                match Serverbound::decode(bytes).map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","invalid status packet"))?{
                    Serverbound::StatusRequest=>self.new_object(STATUS_REQUEST),
                    Serverbound::PingRequest(time)=>{
                        let packet=self.new_object(STATUS_PING)?;
                        self.put(packet,"time",Value::Long(time))?;
                        Ok(packet)
                    }
                }
            }
            "LOGIN"=>{
                use calcite_protocol::login::Serverbound;
                let Ok(Serverbound::Hello{name,profile_id})=Serverbound::decode(bytes)else{return Ok(input)};
                let packet=self.new_object(channels::V_HELLO)?;
                let username=self.string(name)?;
                let id=self.uuid(profile_id)?;
                self.put(packet,"username",username)?;
                self.put(packet,"profileId",id)?;
                Ok(packet)
            }
            _=>Ok(input)
        }
    }

    pub(super) fn velocity_protocol(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        if m.class==PLAYER&&m.name=="<init>"&&args.len()==8{
            for (field,&value) in ["server","profile","connection","host","rawHost","online","intent","identifiedKey"].iter().zip(args){
                self.put(this,field,value)?;
            }
            return Ok(Some(Null));
        }
        if matches!(m.class,PLAYER|V_PLAYER|INBOUND)&&self.vm.heap.class(this).ok()==Some(PLAYER){
            let profile=self.field(this,"profile");
            let connection=self.field(this,"connection");
            let value=match m.name{
                "getConnection"=>connection,
                "getGameProfile"=>profile,
                "getUniqueId"=>self.field(profile,"id"),
                "getUsername"=>self.field(profile,"name"),
                "getGameProfileProperties"=>self.field(profile,"properties"),
                "getVirtualHost"=>self.boxed("java/util/Optional",self.field(this,"host"))?,
                "getRawVirtualHost"=>self.boxed("java/util/Optional",self.field(this,"rawHost"))?,
                "getHandshakeIntent"=>self.field(this,"intent"),
                "getIdentifiedKey"=>self.field(this,"identifiedKey"),
                "isOnlineMode"=>self.field(this,"online"),
                "isActive"=>(!self.virtual_call(connection,"isClosed","()Z",&[])?.truth()).into(),
                "getRemoteAddress"|"getProtocolVersion"=>self.virtual_call(connection,m.name,m.descriptor,args)?,
                "disconnect"|"disconnect0"=>{
                    let version=self.player_protocol(this)?;
                    let state=self.virtual_call(connection,"getState","()Lcom/velocitypowered/proxy/protocol/StateRegistry;",&[])?;
                    let packet=self.invoke(Member::new(DISCONNECT,"create","(Lnet/kyori/adventure/text/Component;Lcom/velocitypowered/api/network/ProtocolVersion;Lcom/velocitypowered/proxy/protocol/StateRegistry;)Lcom/velocitypowered/proxy/protocol/packet/DisconnectPacket;"),None,&[first()?,version,state],true)?;
                    self.virtual_call(connection,"closeWith","(Ljava/lang/Object;)V",&[packet])?
                }
                _=>return Ok(None),
            };
            return Ok(Some(value));
        }
        if let Some(names)=constants(m.class){
            match m.name{
                "values"=>{
                    let values=names.iter().map(|key|self.velocity_constant(m.class,key)).collect::<Result<_>>()?;
                    return self.allocate(m.result(),Data::Values(values)).map(Some);
                }
                "valueOf"=>return self.velocity_constant(m.class,&self.text(first()?)?.to_owned()).map(Some),
                "name" if m.class==V_PROTOCOL=>return Ok(Some(self.field(this,"symbol"))),
                "name"|"ordinal"=>return Ok(Some(self.field(this,m.name))),
                "compareTo"|"lessThan"|"greaterThan"|"noGreaterThan"|"noLessThan"=>{
                    let diff=self.field(this,"ordinal").int()?-self.field(first()?,"ordinal").int()?;
                    return Ok(Some(match m.name{
                        "lessThan"=>(diff<0).into(),"greaterThan"=>(diff>0).into(),
                        "noGreaterThan"=>(diff<=0).into(),"noLessThan"=>(diff>=0).into(),_=>Int(diff)
                    }));
                }
                _=>{}
            }
        }
        let value=match (m.class,m.name){
            (TRISTATE,"asBoolean")=>(self.text(this)?=="TRUE").into(),
            (channels::V_HANDSHAKE,"getIntent")=>{
                let intent=match self.field(this,"next").int()?{
                    1=>"STATUS",2=>"LOGIN",3=>"TRANSFER",
                    _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid handshake intent")),
                };
                self.velocity_constant(INTENT,intent)?
            }
            (V_PROTOCOL,"getProtocolVersion")=>self.velocity_version(first()?.int()?)?,
            (V_PROTOCOL,"getProtocol")=>Int(*IDS.get(self.field(this,"ordinal").int()? as usize).ok_or_else(||Fault::invalid("bad protocol"))?),
            (V_PROTOCOL,"isUnknown"|"isLegacy")=>(self.text(this)?==if m.name=="isUnknown"{"UNKNOWN"}else{"LEGACY"}).into(),
            (V_PROTOCOL,"isSupported")=>{
                let id=match args.first().copied().unwrap_or(this){Int(id)=>id,version=>self.virtual_call(version,"getProtocol","()I",&[])?.int()?};
                (id<=self.vm.environment.protocol&&IDS[2..].contains(&id)).into()
            }
            (V_PROTOCOL,"getVersionIntroducedIn"|"getMostRecentSupportedVersion"|"toString")=>self.field(this,"versionName"),
            (V_PLAYER|PLAYER,"getProtocolVersion")=>self.player_protocol(this)?,
            (INBOUND|channels::V_HANDSHAKE|channels::V_CONNECTION,"getProtocolVersion")=>{
                let delegate=self.field(this,"delegate");
                let version=self.field(if delegate==Null{this}else{delegate},"protocolVersion");
                if version==Null{self.velocity_version(self.vm.environment.protocol)?}else{version}
            }
            (V_PLAYER|PLAYER|BACKEND,"getConnection")=>{
                let network=self.network_connection(self.id(this)?)?;
                let mut connection=self.field(network,"velocity");
                if connection==Null{connection=self.proxy_pipeline_handler(self.field(network,"channel"),network,true)?.1;}
                if self.field(connection,"state")==Null||matches!(self.vm.heap.class(self.field(connection,"session")).ok(),Some(channels::V_LOGIN|channels::V_AUTH)){
                    if m.class!=BACKEND{
                        let session=self.new_object(channels::V_PLAY)?;
                        let server=self.named(V_SERVER,super::network::LOCAL)?;
                        self.virtual_call(session,"<init>","(Lcom/velocitypowered/proxy/VelocityServer;Lcom/velocitypowered/proxy/connection/client/ConnectedPlayer;)V",&[server,this])?;
                        self.put(connection,"session",session)?;
                    }
                    let play=self.velocity_constant(STATE,"PLAY")?;
                    self.put(connection,"state",play)?;
                }
                connection
            }
            (PLAYER,"getConnectedServer")=>self.proxy_link(this,V_LINK)?,
            (BACKEND,"isActive")=>(!self.field(this,"disconnected").truth()&&self.server()?.player_name(self.id(this)?).is_some()).into(),
            (BACKEND,"disconnect")=>{
                self.put(this,"disconnected",true.into())?;
                self.put(self.field(this,"player"),V_LINK,Null)?;
                Null
            }
            (PLAYER,"setPhase")|(BACKEND,"setConnectionPhase")=>{self.put(this,"phase",first()?)?;Null}
            (PLAYER|BACKEND,"getPhase")=>{
                let phase=self.field(this,"phase");
                if phase!=Null{phase}else if m.class==PLAYER{self.named(CLIENT_PHASE,"VANILLA")?}else{self.named(PHASE,"UNKNOWN")?}
            }
            (CLIENT_PHASE|PHASE,"consideredComplete")=>(self.text(this)?=="VANILLA").into(),
            (DISCONNECT|STATUS_REQUEST|STATUS_RESPONSE|STATUS_PING,"<init>")=>{
                if let Some(&value)=args.first(){
                    let key=match m.class{STATUS_PING=>"time",DISCONNECT=>"state",_=>"status"};
                    self.put(this,key,value)?;
                }
                Null
            }
            (STATUS_PING,"getTime")=>self.field(this,"time"),
            (STATUS_RESPONSE,"getStatus")=>self.field(this,"status"),
            (DISCONNECT,"create")=>{
                let packet=self.new_object(DISCONNECT)?;
                for (key,&value) in ["reason","version","state"].iter().zip(args){self.put(packet,key,value)?;}
                packet
            }
            (DISCONNECT|STATUS_REQUEST|STATUS_RESPONSE|STATUS_PING|"com/velocitypowered/proxy/protocol/MinecraftPacket","encode")=>{
                let mut bytes=Vec::new();
                match self.vm.heap.class(this)?{
                    STATUS_REQUEST=>{},
                    STATUS_PING=>bytes.extend(self.field(this,"time").long()?.to_be_bytes()),
                    STATUS_RESPONSE=>calcite_protocol::write_utf(&mut bytes,self.text(self.field(this,"status"))?,32767).map_err(|_|Fault::invalid("oversized status response"))?,
                    DISCONNECT=>{
                        let reason=self.message(self.field(this,"reason"))?;
                        let version=self.field(this,"version");
                        let login=self.text(self.field(this,"state"))?=="LOGIN";
                        if !login&&self.virtual_call(version,"getProtocol","()I",&[])?.int()? >= 765{
                            if !calcite_nbt::write_any_reporting(Some(&crate::message_tag(&reason)),&mut bytes).is_empty(){
                                return Err(Fault::invalid("oversized disconnect reason"));
                            }
                        }else{
                            calcite_protocol::write_utf(&mut bytes,&reason.json(),262144).map_err(|_|Fault::invalid("oversized disconnect reason"))?;
                        }
                    }
                    _=>return Ok(None)
                }
                self.write_packet_bytes(first()?,&bytes)?;
                Null
            }
            (DISCONNECT,"getReason")=>self.field(this,"reason"),
            (LIMITERS,"createWithMilliseconds")=>{
                let limiter=self.new_object(LIMITER)?;
                let builder=self.new_object("com/google/common/cache/CacheBuilder")?;
                let unit=self.enum_value("java/util/concurrent/TimeUnit","MILLISECONDS")?;
                self.virtual_call(builder,"expireAfterWrite","(JLjava/util/concurrent/TimeUnit;)Lcom/google/common/cache/CacheBuilder;",&[first()?,unit])?;
                let cache=self.virtual_call(builder,"build","()Lcom/google/common/cache/Cache;",&[])?;
                self.put(limiter,"cache",cache)?;
                limiter
            }
            (LIMITER,"attempt")=>{
                let cache=self.field(this,"cache");
                let previous=self.virtual_call(cache,"getIfPresent","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?;
                if previous==Null{
                    self.virtual_call(cache,"put","(Ljava/lang/Object;Ljava/lang/Object;)V",&[first()?,first()?])?;
                }
                (previous==Null).into()
            }
            (DECODER,"<init>"|"setState")=>{
                let state=if m.name=="<init>"{
                    if let Some(&direction)=args.first(){self.put(this,"direction",direction)?;}
                    self.velocity_constant(STATE,"HANDSHAKE")?
                }else{first()?};
                self.put(this,"state",state)?;
                Null
            }
            (DECODER,"channelRead")=>{
                let input=arg(args,1)?;
                let packet=self.decode_velocity_frame(this,input)?;
                if packet!=input{self.release_packet(input)?;}
                self.virtual_call(first()?,"fireChannelRead","(Ljava/lang/Object;)Lio/netty/channel/ChannelHandlerContext;",&[packet])?;
                Null
            }
            (ENCODER,"<init>"|"setThreshold")=>{
                self.put(this,"threshold",first()?)?;
                if let Some(&compressor)=args.get(1){self.put(this,"compressor",compressor)?;}
                Null
            }
            (ENCODER,"acceptOutboundMessage")=>self.is_instance(first()?,"io/netty/buffer/ByteBuf")?.into(),
            (ENCODER,"allocateBuffer")=>{
                let kind=if arg(args,2)?.truth(){"directBuffer"}else{"buffer"};
                let length=self.packet_contents(arg(args,1)?)?.len().saturating_add(10);
                self.invoke(Member::new("io/netty/buffer/Unpooled",kind,"(I)Lio/netty/buffer/ByteBuf;"),None,&[Int(length as i32)],true)?
            }
            (ENCODER,"encode")=>{
                let threshold=self.field(this,"threshold").int()?;
                let bytes=self.packet_contents(arg(args,1)?)?;
                let mut compressed=Vec::new();
                let body=if threshold<0{bytes}else{
                    calcite_protocol::Compressor::default().encode(bytes,threshold as usize,&mut compressed)
                        .map_err(|e|Fault::new("io/netty/handler/codec/EncoderException",e.java_message()))?;
                    &compressed
                };
                let framed=calcite_protocol::frame(body).map_err(|_|Fault::invalid("oversized Velocity frame"))?;
                self.charge(framed.len())?;
                self.write_packet_bytes(arg(args,2)?,&framed)?;
                Null
            }
            (ENCODER,"handlerRemoved")=>{
                let compressor=self.field(this,"compressor");
                if compressor!=Null{self.virtual_call(compressor,"close","()V",&[])?;self.put(this,"compressor",Null)?;}
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
