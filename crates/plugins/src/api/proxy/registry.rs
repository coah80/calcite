use super::network::V_PROTOCOL;
use super::protocol::{DIRECTION,IDS,STATE};
use super::{channels,protocol};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Handle,Member,Result,Value};
use ristretto_classfile::ReferenceKind;

const PACKETS:&str="com/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry";
const REGISTRY:&str="com/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry$ProtocolRegistry";
const MAPPING:&str="com/velocitypowered/proxy/protocol/StateRegistry$PacketMapping";

pub(super) const RESPAWN:&str="com/velocitypowered/proxy/protocol/packet/RespawnPacket";
pub(super) const PLAYER_LIST:&str="com/velocitypowered/proxy/protocol/packet/LegacyPlayerListItemPacket";
pub(super) const UPSERT_INFO:&str="com/velocitypowered/proxy/protocol/packet/UpsertPlayerInfoPacket";
pub(super) const REMOVE_INFO:&str="com/velocitypowered/proxy/protocol/packet/RemovePlayerInfoPacket";
const PLAY_CLIENTBOUND:&[&str]=&[RESPAWN,PLAYER_LIST,UPSERT_INFO,REMOVE_INFO];

pub(super) fn native(class:&str)->bool{matches!(class,PACKETS|REGISTRY|MAPPING)||PLAY_CLIENTBOUND.contains(&class)}

fn play_id(class:&str,protocol:i32)->Option<i32>{
    use calcite_data::packets::play::clientbound as current;
    Some(match class{
        RESPAWN=>match protocol{
            ..107=>0x07,107..335=>0x33,335=>0x34,336..393=>0x35,393..477=>0x38,477..573=>0x3a,
            573..735=>0x3b,735..751=>0x3a,751..755=>0x39,755..759=>0x3d,759=>0x3b,760=>0x3e,
            761=>0x3d,762..764=>0x41,764=>0x43,765=>0x45,766..768=>0x47,768..770=>0x4c,
            770..773=>0x4b,773..775=>0x50,775..777=>0x52,777=>0x54,_=>current::RESPAWN
        },
        PLAYER_LIST=>match protocol{
            ..107=>0x38,107..338=>0x2d,338..393=>0x2e,393..477=>0x30,477..573=>0x33,573..735=>0x34,
            735..751=>0x33,751..755=>0x32,755..759=>0x36,759=>0x34,760=>0x37,_=>return None
        },
        _=>i32::from(class==UPSERT_INFO)+match protocol{
            ..761=>return None,761=>0x35,762..764=>0x39,764..766=>0x3b,766..768=>0x3d,768..770=>0x3f,
            770..773=>0x3e,773..775=>0x43,775..777=>0x45,777=>0x46,_=>current::PLAYER_INFO_REMOVE
        }
    })
}

fn disconnect_id(state:&str,protocol:i32)->Option<i32>{
    use calcite_data::packets::{configuration,login,play};
    Some(match state{
        "LOGIN"=>login::clientbound::LOGIN_DISCONNECT,
        "CONFIG"=>match protocol{..764=>return None,764|765=>1,_=>configuration::clientbound::DISCONNECT},
        "PLAY"=>match protocol{
            ..107=>0x40,107..393=>0x1a,393..477=>0x1b,477..573=>0x1a,573..735=>0x1b,
            735..751=>0x1a,751..755=>0x19,755..759=>0x1a,759=>0x17,760=>0x19,761=>0x17,
            762..764=>0x1a,764..766=>0x1b,766..770=>0x1d,770..773=>0x1c,773..778=>0x20,
            _=>play::clientbound::DISCONNECT,
        },
        _=>return None,
    })
}

fn invalid(message:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",message)}

impl Execution<'_>{
    fn velocity_packet_supplier(&mut self,class:&str,state:Option<Value>)->Result<Value>{
        let descriptor=if state.is_some(){"(Lcom/velocitypowered/proxy/protocol/StateRegistry;)V"}else{"()V"};
        let target=Handle{
            method:Some(("get".into(),"()Ljava/lang/Object;".into())),
            kind:ReferenceKind::NewInvokeSpecial,
            class:class.into(),name:"<init>".into(),descriptor:descriptor.into(),
        };
        self.allocate("java/util/function/Supplier",Data::Lambda(target.into(),state.into_iter().collect()))
    }

    pub(super) fn packet_registry(&mut self,state:Value,direction:Value)->Result<Value>{
        let packets=self.new_object(PACKETS)?;
        self.put(packets,"direction",direction)?;
        self.put(packets,"registry",state)?;
        self.put(packets,"fallback",(self.text(state)?!="PLAY").into())?;
        let types:&[&str]=match (self.text(state)?,self.text(direction)?){
            ("HANDSHAKE","SERVERBOUND")=>&[channels::V_HANDSHAKE],
            ("STATUS","SERVERBOUND")=>&[protocol::STATUS_REQUEST,protocol::STATUS_PING],
            ("STATUS","CLIENTBOUND")=>&[protocol::STATUS_RESPONSE,protocol::STATUS_PING],
            ("LOGIN","SERVERBOUND")=>&[channels::V_HELLO,super::encryption::RESPONSE],
            _=>&[]
        };
        let disconnect=if self.text(direction)?=="CLIENTBOUND"&&matches!(self.text(state)?,"PLAY"|"CONFIG"|"LOGIN"){
            let class=self.vm.heap.class_object(self.owner,protocol::DISCONNECT)?;
            let supplier=self.velocity_packet_supplier(protocol::DISCONNECT,Some(state))?;
            Some((class,supplier))
        }else{None};
        let mut play=Vec::new();
        if self.text(state)?=="PLAY"&&self.text(direction)?=="CLIENTBOUND"{
            for &name in PLAY_CLIENTBOUND{play.push((name,self.vm.heap.class_object(self.owner,name)?));}
        }
        let mut ids=Vec::with_capacity(types.len());
        let mut suppliers=Vec::with_capacity(types.len());
        for (id,&class) in types.iter().enumerate(){
            let id=Value::Int(id as i32);
            ids.push((self.vm.heap.class_object(self.owner,class)?,id));
            let key=self.boxed("java/lang/Integer",id)?;
            suppliers.push((key,self.velocity_packet_supplier(class,None)?));
        }
        let mut versions=Vec::with_capacity(IDS.len()-2);
        for &id in &IDS[2..]{
            let version=self.velocity_version(id)?;
            let registry=self.new_object(REGISTRY)?;
            self.put(registry,"version",version)?;
            let by_type=self.new_object("it/unimi/dsi/fastutil/objects/Object2IntOpenHashMap")?;
            self.virtual_call(by_type,"<init>","()V",&[])?;
            self.virtual_call(by_type,"defaultReturnValue","(I)V",&[Value::Int(i32::MIN)])?;
            for &(class,id) in &ids{
                self.virtual_call(by_type,"put","(Ljava/lang/Object;I)I",&[class,id])?;
            }
            for &(name,class) in &play{
                let Some(packet)=play_id(name,id)else{continue};
                self.virtual_call(by_type,"put","(Ljava/lang/Object;I)I",&[class,Value::Int(packet)])?;
            }
            let mut by_id=suppliers.clone();
            if let Some((class,supplier))=disconnect&&let Some(packet)=disconnect_id(self.text(state)?,id){
                let packet=Value::Int(packet);
                self.virtual_call(by_type,"put","(Ljava/lang/Object;I)I",&[class,packet])?;
                by_id.push((self.boxed("java/lang/Integer",packet)?,supplier));
            }
            self.put(registry,"packetClassToId",by_type)?;
            let by_id=self.allocate("io/netty/util/collection/IntObjectHashMap",Data::Map(by_id))?;
            self.put(registry,"packetIdToSupplier",by_id)?;
            versions.push((version,registry));
        }
        let versions=self.allocate("java/util/EnumMap",Data::Map(versions))?;
        self.put(versions,"immutable",true.into())?;
        self.put(packets,"versions",versions)?;
        Ok(packets)
    }

    fn protocol_registry(&mut self,packets:Value,version:Value)->Result<Value>{
        if self.vm.heap.class(version)?!=V_PROTOCOL{return Err(invalid("invalid protocol version"));}
        let versions=self.field(packets,"versions");
        let get="(Ljava/lang/Object;)Ljava/lang/Object;";
        let mut registry=self.virtual_call(versions,"get",get,&[version])?;
        if registry==Value::Null&&self.field(packets,"fallback").truth(){
            let minimum=self.velocity_version(IDS[2])?;
            registry=self.virtual_call(versions,"get",get,&[minimum])?;
        }
        if registry==Value::Null{return Err(invalid("unknown protocol version"));}
        Ok(registry)
    }

    fn register_packets(&mut self,packets:Value,class:Value,supplier:Value,array:Value)->Result<()>{
        let mappings=self.vm.heap.values(array)?.into_owned();
        if mappings.is_empty(){return Err(invalid("missing packet mappings"));}
        let mut end=IDS.len();
        for &mapping in mappings.iter().rev(){
            let from=self.field(self.field(mapping,"protocolVersion"),"ordinal").int()? as usize;
            let last=self.field(mapping,"lastValidProtocolVersion");
            if last!=Value::Null{
                if end!=IDS.len(){return Err(invalid("mapping after last valid protocol"));}
                let ordinal=self.field(last,"ordinal").int()? as usize;
                if ordinal>=IDS.len(){return Err(invalid("invalid last protocol"));}
                end=ordinal+1;
            }
            if from<2||from>=end{return Err(invalid("invalid packet mapping range"));}
            let id=self.field(mapping,"id");
            let encode_only=self.field(mapping,"encodeOnly").truth();
            for &protocol in &IDS[from..end]{
                let version=self.velocity_version(protocol)?;
                let registry=self.protocol_registry(packets,version)?;
                let ids=self.field(registry,"packetClassToId");
                let suppliers=self.field(registry,"packetIdToSupplier");
                if self.virtual_call(suppliers,"containsKey","(I)Z",&[id])?.truth()
                    ||self.virtual_call(ids,"containsKey","(Ljava/lang/Object;)Z",&[class])?.truth(){
                    return Err(invalid("duplicate packet mapping"));
                }
                if !encode_only{self.virtual_call(suppliers,"put","(ILjava/lang/Object;)Ljava/lang/Object;",&[id,supplier])?;}
                self.virtual_call(ids,"put","(Ljava/lang/Object;I)I",&[class,id])?;
            }
            end=from;
        }
        Ok(())
    }

    pub(super) fn velocity_registry(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (RESPAWN|PLAYER_LIST|UPSERT_INFO|REMOVE_INFO,"<init>") if args.is_empty()=>Null,
            (RESPAWN,"decode")=>{
                let data=self.read_packet(first()?,|reader|Ok(reader.rest().to_vec()))?;
                let bytes=self.allocate("[B",Data::Bytes(data))?;
                self.put(this,"payload",bytes)?;
                self.put(this,"version",arg(args,2)?)?;
                Null
            }
            (RESPAWN,"encode")=>{
                let data=self.field(this,"payload");
                if data==Null||self.field(this,"version")!=arg(args,2)?{return Err(invalid("missing respawn payload for protocol"));}
                self.virtual_call(first()?,"writeBytes","([B)Lio/netty/buffer/ByteBuf;",&[data])?;
                Null
            }
            (STATE,"getProtocolRegistry")=>{
                let direction=first()?;
                if self.vm.heap.class(direction)?!=DIRECTION{return Err(invalid("invalid packet direction"));}
                let side=if self.text(direction)?=="SERVERBOUND"{"serverbound"}else{"clientbound"};
                self.protocol_registry(self.field(this,side),arg(args,1)?)?
            }
            (PACKETS,"getProtocolRegistry")=>self.protocol_registry(this,first()?)?,
            (STATE,"map")|(MAPPING,"<init>")=>{
                let mapping=if m.class==STATE{self.new_object(MAPPING)?}else{this};
                self.put(mapping,"id",first()?)?;
                self.put(mapping,"protocolVersion",arg(args,1)?)?;
                let (last,encode_only)=match args{
                    [_,_] =>(Null,false.into()),
                    [_,_,flag] =>(Null,*flag),
                    [_,_,last,flag]=>(*last,*flag),
                    _=>return Err(Fault::missing(&m))
                };
                self.put(mapping,"lastValidProtocolVersion",last)?;
                self.put(mapping,"encodeOnly",encode_only)?;
                if m.class==STATE{mapping}else{Null}
            }
            (PACKETS,"register")=>{
                self.register_packets(this,first()?,arg(args,1)?,arg(args,2)?)?;
                Null
            }
            (REGISTRY,"createPacket")=>{
                let supplier=self.virtual_call(self.field(this,"packetIdToSupplier"),"get","(I)Ljava/lang/Object;",&[first()?])?;
                if supplier==Null{Null}else{self.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?}
            }
            (REGISTRY,"getPacketId"|"containsPacket")=>{
                let packet=self.object(first()?)?;
                let (owner,name)=(packet.owner,packet.class.clone());
                let class=self.vm.heap.class_object(owner,&name)?;
                let ids=self.field(this,"packetClassToId");
                if m.name=="containsPacket"{self.virtual_call(ids,"containsKey","(Ljava/lang/Object;)Z",&[class])?}else{
                    let id=self.virtual_call(ids,"getInt","(Ljava/lang/Object;)I",&[class])?;
                    if id==Value::Int(i32::MIN){return Err(invalid("unregistered packet"));}
                    id
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
