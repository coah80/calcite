use calcite_java_core::{mutf8,uuid::uuid_to_string};
use calcite_nbt::json_to_tag;
use super::network::LOCAL;
use crate::api::messaging::{logical,valid_channel};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,Sender};

pub(super) fn channel(tag:&str)->Result<String>{
    let name=logical(tag);
    if valid_channel(name){return Ok(name.to_owned());}
    if !name.is_empty()&&name.len()<=20&&name.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'|'|b'_'|b'-'|b'.')){
        return Ok(match name{
            "MC|Brand"=>"minecraft:brand".into(),
            "FML|HS"=>"fml:handshake".into(),
            "REGISTER"=>"minecraft:register".into(),
            "UNREGISTER"=>"minecraft:unregister".into(),
            _=>format!("legacy:{}",name.to_ascii_lowercase().replace('|',"_"))
        });
    }
    Err(Fault::new("java/lang/IllegalArgumentException",tag))
}

fn read_utf(input:&mut &[u8])->Result<String>{
    mutf8::read_prefixed(input).map_err(|err|Fault::new("java/io/IOException",err.to_string()))
}

fn write_utf(bytes:&mut Vec<u8>,text:&str)->Result<()>{
    let mut errors=Vec::new();
    mutf8::write(text,bytes,&mut errors);
    if let Some(err)=errors.first(){return Err(Fault::new("java/io/UTFDataFormatException",err.exception()));}
    Ok(())
}

impl Execution<'_>{
    pub(super) fn bungee_channel(&mut self,tag:Value,register:bool)->Result<()>{
        let name=channel(self.text(tag)?)?;
        let loader=self.loader_object(self.owner)?;
        let mut tags=self.field(loader,"bungeeChannels");
        if tags==Value::Null{
            if !register{return Ok(());}
            tags=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
            self.put(loader,"bungeeChannels",tags)?;
        }
        if register{
            let key=self.string(name.clone())?;
            self.map_put(tags,tag,key)?;
            self.vm.bindings.messaging.proxy.insert((self.owner,name));
        }else{
            let removed=self.virtual_call(tags,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[tag])?;
            if removed!=Value::Null&&!self.pairs(tags)?.iter().any(|&(_,key)|self.text(key).ok()==Some(&name)){
                self.vm.bindings.messaging.proxy.remove(&(self.owner,name));
            }
        }
        Ok(())
    }

    pub(super) fn bungee_channels(&mut self)->Result<Value>{
        let mut tags=std::collections::BTreeMap::new();
        for (id,plugin) in self.vm.plugins.iter().enumerate(){
            if !plugin.loaded||plugin.info.platform!=crate::Platform::Waterfall{continue;}
            let map=self.field(self.vm.classes.loaders[id].instance,"bungeeChannels");
            if map!=Value::Null{
                for &(tag,_) in self.pairs(map)?{tags.insert(self.text(tag)?,tag);}
            }
        }
        self.set(tags.into_values().collect())
    }

    fn local_player(&mut self,name:&str)->Result<Option<u128>>{
        let id=self.server_mut()?.profile_id(name,true);
        Ok(id.filter(|&id|self.server.as_deref().is_some_and(|s|s.player_name(id).is_some())))
    }

    pub(in crate::api) fn local_bungee(&mut self,player:u128,mut input:&[u8])->Result<()>{
        let action=read_utf(&mut input)?;
        let mut reply=Vec::new();
        write_utf(&mut reply,&action)?;
        let mut recipient=player;
        match action.as_str(){
            "GetServer"|"GetServers"=>write_utf(&mut reply,LOCAL)?,
            "PlayerCount"|"PlayerList"=>{
                let server=read_utf(&mut input)?;
                if !server.eq_ignore_ascii_case("ALL")&&!server.eq_ignore_ascii_case(LOCAL){return Ok(());}
                write_utf(&mut reply,&server)?;
                let players=self.server()?.online();
                if action=="PlayerCount"{reply.extend_from_slice(&(players.len() as i32).to_be_bytes());}
                else{
                    let server=self.server()?;
                    let names=players.into_iter().filter_map(|id|server.player_name(id)).collect::<Vec<_>>();
                    write_utf(&mut reply,&names.join(", "))?;
                }
            }
            "UUID"|"UUIDOther"|"IP"|"IPOther"|"GetPlayerServer"=>{
                let id=if action.ends_with("Other")||action=="GetPlayerServer"{
                    let name=read_utf(&mut input)?;
                    let Some(id)=self.local_player(&name)? else{return Ok(())};
                    write_utf(&mut reply,&name)?;
                    id
                }else{player};
                if action=="GetPlayerServer"{write_utf(&mut reply,LOCAL)?;}
                else if action.starts_with("UUID"){write_utf(&mut reply,&uuid_to_string(id))?;}
                else{
                    let Some(address)=self.server()?.client_address(id)else{return Ok(())};
                    write_utf(&mut reply,&address.ip().to_string())?;
                    reply.extend_from_slice(&i32::from(address.port()).to_be_bytes());
                }
            }
            "ServerIP"|"ServerIp"=>{
                let name=read_utf(&mut input)?;
                if !name.eq_ignore_ascii_case(LOCAL){return Ok(());}
                let settings=self.server()?.settings();
                write_utf(&mut reply,LOCAL)?;
                write_utf(&mut reply,if settings.host.is_empty(){"0.0.0.0"}else{settings.host})?;
                reply.extend_from_slice(&(settings.port as u16).to_be_bytes());
            }
            "Message"|"MessageRaw"|"KickPlayer"|"KickPlayerRaw"=>{
                let name=read_utf(&mut input)?;
                let text=read_utf(&mut input)?;
                let message=if action.ends_with("Raw"){
                    let json=serde_json::from_str(&text).map_err(|e|Fault::new("com/google/gson/JsonParseException",e.to_string()))?;
                    Message::from_tag(&json_to_tag(&json))
                }else{Message::legacy(&text,'§')};
                if action.starts_with("Kick"){
                    if let Some(id)=self.local_player(&name)?{self.request_kick(id,&message,"PLUGIN")?;}
                }else{
                    let targets=if name=="ALL"{self.server()?.online()}else{self.local_player(&name)?.into_iter().collect()};
                    for id in targets{self.server_mut()?.send_rich(Sender::Player(id),&message,false);}
                }
                return Ok(())
            }
            "ForwardToPlayer"|"Forward"=>{
                let destination=read_utf(&mut input)?;
                if action=="ForwardToPlayer"{
                    let Some(id)=self.local_player(&destination)?else{return Ok(())};
                    recipient=id;
                }else if !destination.eq_ignore_ascii_case(LOCAL){return Ok(());}
                let subchannel=read_utf(&mut input)?;
                let Some((size,payload))=input.split_first_chunk::<2>()else{return Ok(())};
                let Some(payload)=payload.get(..usize::from(u16::from_be_bytes(*size)))else{return Ok(())};
                reply.clear();
                write_utf(&mut reply,&subchannel)?;
                reply.extend_from_slice(size);
                reply.extend_from_slice(payload);
            }
            _=>return Ok(())
        }
        let source=self.sender(Sender::Player(recipient))?;
        let bytes=self.allocate("[B",Data::Bytes(reply))?;
        self.deliver_backend("BungeeCord",source,bytes)
    }
}

pub(super) const SCHEDULER:&str="net/md_5/bungee/scheduler/BungeeScheduler";

pub(super) fn interface(class:&str)->&str{
    match class{
        super::network::B_PROXY=>super::B_SERVER,
        SCHEDULER=>super::scheduler::B_SCHEDULER,
        _=>class,
    }
}

pub(super) const BOSS_BAR:&str="net/md_5/bungee/protocol/packet/BossBar";

impl Execution<'_>{
    pub(super) fn bungee_component(&mut self,m:Member<'_>,builder:Value,input:Value)->Result<Value>{
        let mut current=self.field(builder,"current");
        if m.name=="append"{
            let style=self.message(if current==Value::Null{builder}else{current})?.appearance();
            let previous=self.message(builder)?;
            let prefix=self.component(previous)?;
            self.put(builder,"prefix",prefix)?;
            let mut next=Message::default();
            next.append(&self.message(input)?,&style);
            current=self.component(next)?;
            self.put(builder,"current",current)?;
        }else{
            let name=format!("set{}{}",m.name[..1].to_ascii_uppercase(),&m.name[1..]);
            let (descriptor,value)=if m.name=="color"{("(Lnet/md_5/bungee/api/ChatColor;)V",input)}
                else{("(Ljava/lang/Boolean;)V",self.boxed("java/lang/Boolean",input)?)};
            let target=if current==Value::Null{builder}else{current};
            self.component_codec(Member::new("net/md_5/bungee/api/chat/BaseComponent",&name,descriptor),target,&[value])?;
        }
        if current!=Value::Null{
            let mut message=self.message(self.field(builder,"prefix"))?;
            message.append(&self.message(current)?,&crate::Style::default());
            let extra=message.size().saturating_sub(self.message(builder)?.size());
            self.vm.heap.reserve(extra)?;
            self.object_mut(builder)?.data=Data::Rich(Box::new(message));
        }
        Ok(builder)
    }

    pub(super) fn bungee_boss_bar(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.name=="<init>"{
            for (key,&value) in ["Uuid","Action"].iter().zip(args){self.put(this,key,value)?;}
            return Ok(Some(Value::Null));
        }
        let Some(key)=m.name.strip_prefix("get").or_else(||m.name.strip_prefix("set"))else{return Ok(None)};
        if !matches!(key,"Uuid"|"Action"|"Title"|"Health"|"Color"|"Division"|"Flags"){return Ok(None);}
        if m.name.starts_with("set"){
            self.put(this,key,crate::java::arg(args,0)?)?;
            return Ok(Some(Value::Null));
        }
        Ok(Some(self.object(this)?.get(key).unwrap_or(match key{
            "Health"=>Value::Float(0.0),"Uuid"|"Title"=>Value::Null,_=>Value::Int(0),
        })))
    }
}
