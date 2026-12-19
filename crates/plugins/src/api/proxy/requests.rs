use super::{V_SERVER, network::{LOCAL,V_REGISTERED,V_BACKEND},players::V_PLAYER};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const REQUEST:&str="com/velocitypowered/api/proxy/ConnectionRequestBuilder";
const RESULT:&str="com/velocitypowered/api/proxy/ConnectionRequestBuilder$Result";
pub(super) const STATUS:&str="com/velocitypowered/api/proxy/ConnectionRequestBuilder$Status";

const KICK:&str="com/velocitypowered/api/event/player/KickedFromServerEvent";
const KICK_RESULT:&str="com/velocitypowered/api/event/player/KickedFromServerEvent$ServerKickResult";
const REDIRECT:&str="com/velocitypowered/api/event/player/KickedFromServerEvent$RedirectPlayer";
const DISCONNECT:&str="com/velocitypowered/api/event/player/KickedFromServerEvent$DisconnectPlayer";
const NOTIFY:&str="com/velocitypowered/api/event/player/KickedFromServerEvent$Notify";

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(REDIRECT|DISCONNECT|NOTIFY,KICK_RESULT)|(KICK,"com/velocitypowered/api/event/ResultedEvent"))
}

pub(super) fn native(class:&str)->bool{matches!(class,REQUEST|RESULT|STATUS|KICK|KICK_RESULT|REDIRECT|DISCONNECT|NOTIFY)}

impl Execution<'_>{
    fn velocity_servers(&mut self)->Result<Value>{
        let proxy=self.named(V_SERVER,LOCAL)?;
        let cached=self.field(proxy,"servers");
        if cached!=Value::Null{return Ok(cached);}
        let key=self.string(LOCAL.to_ascii_lowercase())?;
        let local=self.named(V_REGISTERED,LOCAL)?;
        let servers=self.allocate("java/util/LinkedHashMap",Data::Map(vec![(key,local)]))?;
        self.put(proxy,"servers",servers)?;
        Ok(servers)
    }

    fn backend_key(&mut self,info:Value)->Result<Value>{
        let name=self.field(info,"name");
        self.string(self.text(if name==Value::Null{info}else{name})?.to_ascii_lowercase())
    }

    fn request_status(&mut self,request:Value)->Result<&'static str>{
        let target=self.field(request,"server");
        let player=self.field(request,"player");
        if self.field(self.field(player,"sender"),"disconnected").truth(){return Ok("CONNECTION_CANCELLED");}
        if target==self.named(V_REGISTERED,LOCAL)?{return Ok("ALREADY_CONNECTED");}
        let key=self.backend_key(self.field(target,"info"))?;
        let servers=self.velocity_servers()?;
        let registered=self.virtual_call(servers,"get","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;
        Ok(if target==registered{"SERVER_DISCONNECTED"}else{"CONNECTION_CANCELLED"})
    }

    pub(super) fn velocity_request(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (KICK,"<init>")=>{
                for (key,&value) in ["player","server","reason","duringConnect","result"].iter().zip(args){self.put(this,key,value)?;}
                Null
            }
            (KICK,"getPlayer")=>self.field(this,"player"),
            (KICK,"getResult")=>self.field(this,"result"),
            (KICK,"setResult")=>{self.object(first()?)?;self.put(this,"result",first()?)?;Null}
            (KICK,"getServerKickReason")=>self.boxed("java/util/Optional",self.field(this,"reason"))?,
            (KICK,"kickedDuringServerConnect")=>self.field(this,"duringConnect"),
            (REDIRECT|NOTIFY|DISCONNECT,"create")=>{
                let result=self.new_object(m.class)?;
                if m.class==REDIRECT{self.put(result,"server",first()?)?;}
                if let Some(&message)=args.get(usize::from(m.class==REDIRECT)){self.put(result,"message",message)?;}
                result
            }
            (KICK|REDIRECT,"getServer")=>self.field(this,"server"),
            (REDIRECT|DISCONNECT|NOTIFY,"getMessage"|"getReason")=>self.field(this,"message"),
            (V_BACKEND,"<init>")=>{
                self.object(first()?)?;
                self.object(arg(args,1)?)?;
                self.put(this,"name",first()?)?;
                self.put(this,"address",arg(args,1)?)?;
                Null
            }
            (V_BACKEND,"getName")=>{
                let name=self.field(this,"name");
                if name==Null{self.string(LOCAL)?}else{name}
            }
            (V_BACKEND,"getAddress") if self.field(this,"address")!=Null=>self.field(this,"address"),
            (V_REGISTERED,"getServerInfo") if self.field(this,"info")!=Null=>self.field(this,"info"),
            (V_REGISTERED,"getPlayersConnected") if self.field(this,"info")!=Null=>self.list(Vec::new())?,
            (V_REGISTERED,"sendPluginMessage") if self.field(this,"info")!=Null=>false.into(),
            (V_SERVER,"getAllServers")=>{
                let servers=self.velocity_servers()?;
                let entries=self.map_items(servers)?.into_iter().map(|(_,server)|server).collect();
                self.list(entries)?
            }
            (V_SERVER,"getServer"|"registerServer"|"unregisterServer"|"createRawRegisteredServer")=>{
                let servers=self.velocity_servers()?;
                let key=self.backend_key(first()?)?;
                let existing=self.virtual_call(servers,"get","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;
                match m.name{
                    "getServer"=>self.boxed("java/util/Optional",existing)?,
                    "unregisterServer"=>{
                        let info=self.field(existing,"info");
                        if info!=Null && (info==first()?||self.virtual_call(self.field(info,"address"),"equals","(Ljava/lang/Object;)Z",&[self.field(first()?,"address")])?.truth()){
                            self.virtual_call(servers,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;
                        }
                        Null
                    }
                    _=>{
                        let register=m.name=="registerServer";
                        if register&&existing!=Null{return Err(Fault::new("java/lang/IllegalArgumentException","server already registered"));}
                        let server=self.new_object(V_REGISTERED)?;
                        self.put(server,"info",first()?)?;
                        if register{self.map_put(servers,key,server)?;}
                        server
                    }
                }
            }
            (V_PLAYER,"createConnectionRequest")=>{
                self.object(first()?)?;
                let request=self.new_object(REQUEST)?;
                self.put(request,"server",first()?)?;
                self.put(request,"player",this)?;
                request
            }
            (REQUEST,"getServer")|(RESULT,"getAttemptedConnection")=>self.field(this,"server"),
            (REQUEST,"connect"|"connectWithIndication"|"fireAndForget")=>{
                let status=self.request_status(this)?;
                let reason=match status{
                    "SERVER_DISCONNECTED"=>self.component(crate::Message::literal("No connection to this backend"))?,
                    "CONNECTION_CANCELLED"=>self.component(crate::Message::literal("Connection cancelled"))?,
                    _=>Null
                };
                if m.name=="connect"{
                    let result=self.new_object(RESULT)?;
                    let value=self.velocity_constant(STATUS,status)?;
                    self.put(result,"status",value)?;
                    self.put(result,"server",self.field(this,"server"))?;
                    self.put(result,"reason",reason)?;
                    self.completed_future(result)?
                }else{
                    if reason!=Null{
                        self.virtual_call(self.field(this,"player"),"sendMessage","(Lnet/kyori/adventure/text/Component;)V",&[reason])?;
                    }
                    if m.name=="fireAndForget"{Null}else{
                        let success=self.boxed("java/lang/Boolean",(status=="SUCCESS").into())?;
                        self.completed_future(success)?
                    }
                }
            }
            (RESULT,"getStatus")=>self.field(this,"status"),
            (RESULT,"isSuccessful")=>(self.text(self.field(this,"status"))?=="SUCCESS").into(),
            (RESULT,"getReasonComponent")=>self.boxed("java/util/Optional",self.field(this,"reason"))?,
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
