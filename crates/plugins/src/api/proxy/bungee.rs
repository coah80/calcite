use calcite_java_core::{mutf8,uuid::uuid_to_string};
use calcite_nbt::json_to_tag;
use super::network::LOCAL;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,Sender};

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

pub(super) const BOSS_BAR:&str="net/md_5/bungee/protocol/packet/BossBar";

impl Execution<'_>{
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
