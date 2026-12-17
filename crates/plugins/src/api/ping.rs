mod proxy;

use std::net::SocketAddr;

use super::proxy::players::{PENDING,INBOUND};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,Plugins,Sender,Server};

pub(super) const BUKKIT:&str="org/bukkit/event/server/ServerListPingEvent";
pub(super) const PAPER:&str="com/destroystokyo/paper/event/server/PaperServerListPingEvent";
const LISTED:&str="com/destroystokyo/paper/event/server/PaperServerListPingEvent$ListedPlayerInfo";
const CLIENT:&str="com/destroystokyo/paper/network/StatusClient";
const NETWORK:&str="com/destroystokyo/paper/network/NetworkClient";
const ICON:&str="org/bukkit/util/CachedServerIcon";
const B_EVENT:&str="net/md_5/bungee/api/event/ProxyPingEvent";
const V_EVENT:&str="com/velocitypowered/api/event/proxy/ProxyPingEvent";
const EVENTS:[&str;3]=[PAPER,B_EVENT,V_EVENT];

#[derive(Clone)]
pub struct SampleEntry{
    pub id:u128,
    pub name:String,
}

pub struct PingQuery{
    pub address:SocketAddr,
    pub host:String,
    pub port:u16,
    pub protocol:i32,
}

pub struct PingReply{
    pub motd:Message,
    pub online:i32,
    pub max:i32,
    pub sample:Vec<SampleEntry>,
    pub version:String,
    pub protocol:i32,
    pub hide_players:bool,
    pub favicon:Option<String>,
    pub contact:String,
}

pub(super) fn native(class:&str)->bool{
    matches!(class,PAPER|LISTED|BUKKIT|CLIENT|NETWORK|ICON|B_EVENT|V_EVENT)||proxy::native(class)
}

pub(super) fn applies(class:&str)->bool{
    native(class)||matches!(class,PENDING|INBOUND)
}

impl Plugins{
    pub fn handles_ping(&self)->bool{
        EVENTS.iter().any(|event|self.listens(event))
    }

    pub fn server_ping(&mut self,server:&mut dyn Server,query:&PingQuery,reply:&mut PingReply)->bool{
        EVENTS.into_iter().any(|class|self.event(server,class,|exec,event|exec.ping_event(class,event,query,reply)))
    }
}

impl Execution<'_>{
    fn ping_event(&mut self,class:&str,event:Value,query:&PingQuery,reply:&mut PingReply)->Result<bool>{
        self.background=true;
        self.put(event,"async",true.into())?;
        let client=self.new_object(match class{V_EVENT=>INBOUND,B_EVENT=>PENDING,_=>CLIENT})?;
        let remote=self.socket_address(query.address)?;
        let hostname=self.string(query.host.split('\0').next().unwrap_or_default())?;
        let host=self.unresolved_socket(hostname,Value::Int(i32::from(query.port)))?;
        self.put(client,"remote",remote)?;
        self.put(client,"host",host)?;
        self.put(client,"protocol",Value::Int(query.protocol))?;
        self.put(event,"client",client)?;
        let (ping,players,version,sample_class,icon_class)=match class{
            V_EVENT=>(self.new_object(proxy::V_PING)?,self.new_object(proxy::V_PLAYERS)?,self.new_object(proxy::V_VERSION)?,proxy::V_SAMPLE,proxy::V_ICON),
            B_EVENT=>(self.new_object(proxy::B_PING)?,self.new_object(proxy::B_PLAYERS)?,self.new_object(proxy::B_VERSION)?,proxy::B_SAMPLE,proxy::B_ICON),
            _=>(event,event,event,"",ICON)
        };
        let description=self.component(reply.motd.clone())?;
        let name=self.string(&reply.version)?;
        let contact=self.string(&reply.contact)?;
        self.put(ping,"description",description)?;
        self.put(ping,"contact",contact)?;
        self.put(ping,"hidden",reply.hide_players.into())?;
        self.put(version,"protocol",Value::Int(reply.protocol))?;
        self.put(version,"name",name)?;
        self.put(players,"max",Value::Int(reply.max))?;
        self.put(players,"online",Value::Int(reply.online))?;
        if let Some(data)=&reply.favicon{
            let icon=self.allocate(icon_class,Data::Text(data.clone()))?;
            self.put(ping,"favicon",icon)?;
        }
        let mut sample=Vec::with_capacity(reply.sample.len());
        for entry in &reply.sample{
            let name=self.string(&entry.name)?;
            let uuid=self.uuid(entry.id)?;
            let value=if class==PAPER{self.new_profile(uuid,name)?}else{
                let profile=self.new_object(sample_class)?;
                self.put(profile,"uuid",uuid)?;
                self.put(profile,"name",name)?;
                profile
            };
            sample.push(value);
        }
        let entries=if class==B_EVENT{self.allocate(&format!("[L{sample_class};"),Data::Values(sample))?}else{self.list(sample)?};
        self.put(players,"sample",entries)?;
        if class!=PAPER{
            self.put(ping,"players",players)?;
            self.put(ping,"version",version)?;
            self.put(event,"ping",ping)?;
        }
        self.fire(event)?;
        if self.cancelled(event){return Ok(true);}
        let (ping,players,version)=if class==PAPER{(event,event,event)}else{
            let ping=self.field(event,"ping");
            if ping==Value::Null{return Ok(true);}
            (ping,self.field(ping,"players"),self.field(ping,"version"))
        };
        let sample=self.field(players,"sample");
        let entries=self.vm.heap.values(sample).unwrap_or_default();
        if entries.len()>2048{return Err(Fault::invalid("too many status sample players"));}
        let mut updated=Vec::with_capacity(entries.len());
        let mut bytes=0;
        for &entry in entries.iter(){
            let name=self.text(self.field(entry,"name"))?;
            bytes+=name.len();
            if bytes>32767{return Err(Fault::invalid("status player sample too large"));}
            let uuid=self.field(entry,"uuid");
            updated.push(SampleEntry{id:if uuid==Value::Null{0}else{self.id(uuid)?},name:name.into()});
        }
        let icon=self.field(ping,"favicon");
        *reply=PingReply{
            motd:self.message(self.field(ping,"description"))?,
            version:self.text(self.field(version,"name"))?.to_owned(),
            protocol:self.field(version,"protocol").int()?,
            max:self.field(players,"max").int().unwrap_or(reply.max),
            online:self.field(players,"online").int().unwrap_or(reply.online),
            sample:updated,
            hide_players:players==Value::Null||self.field(ping,"hidden").truth(),
            favicon:if icon==Value::Null{None}else{Some(self.text(icon)?.to_owned())},
            contact:self.text(self.field(ping,"contact")).unwrap_or_default().to_owned()
        };
        Ok(false)
    }

    pub(super) fn ping_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        if !matches!(m.class,BUKKIT|PAPER|LISTED|PENDING|INBOUND|CLIENT|NETWORK|ICON){
            return self.proxy_ping_api(m,this,args);
        }
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (CLIENT|NETWORK|INBOUND|PENDING,_) if self.field(this,"remote")==Null=>return Ok(None),
            (CLIENT|NETWORK|INBOUND|PENDING,"getVirtualHost")=>{
                let host=self.field(this,"host");
                if m.class==INBOUND{self.boxed("java/util/Optional",host)?}else{host}
            }
            (CLIENT|NETWORK|INBOUND|PENDING,"getAddress"|"getRemoteAddress"|"getSocketAddress")=>self.field(this,"remote"),
            (CLIENT|NETWORK|PENDING,"getProtocolVersion"|"getVersion")=>self.field(this,"protocol"),
            (CLIENT,"isLegacy")=>false.into(),
            (LISTED,"<init>")=>{
                self.put(this,"name",first()?)?;
                self.put(this,"uuid",arg(args,1)?)?;
                Null
            }
            (LISTED,"name")=>self.field(this,"name"),
            (LISTED,"id")=>self.field(this,"uuid"),
            (ICON,"getData")=>self.string(self.text(this)?.to_owned())?,
            (PAPER,"<init>") if matches!(args.len(),7|8)=>{
                self.put(this,"client",args[0])?;
                self.put(this,"description",args[1])?;
                self.put(this,"hidden",false.into())?;
                self.put(this,"previews",(args.len()==8&&args[2].truth()).into())?;
                for (key,&value) in ["online","max","name","protocol","favicon"].iter().zip(&args[args.len()-5..]){
                    self.put(this,key,value)?;
                }
                let sample=self.list(Vec::new())?;
                self.put(this,"sample",sample)?;
                Null
            }
            (PAPER|BUKKIT,"getClient")=>self.field(this,"client"),
            (PAPER|BUKKIT,"getSocketAddress")=>self.field(self.field(this,"client"),"remote"),
            (PAPER|BUKKIT,"getAddress")=>self.field(self.field(self.field(this,"client"),"remote"),"host"),
            (PAPER|BUKKIT,"getHostname")=>self.field(self.field(self.field(this,"client"),"host"),"hostname"),
            (PAPER|BUKKIT,"getMotd")=>{
                let motd=self.message(self.field(this,"description"))?;
                self.string(motd.serialize_legacy('§',true,true))?
            }
            (PAPER|BUKKIT,"motd") if args.is_empty()=>self.field(this,"description"),
            (PAPER|BUKKIT,"motd"|"setMotd")=>{
                let motd=if m.name=="setMotd"{self.component(Message::legacy(self.text(first()?)?,'§'))?}else{first()?};
                self.put(this,"description",motd)?;
                Null
            }
            (PAPER|BUKKIT,"getNumPlayers"|"getMaxPlayers") if self.field(this,"hidden").truth()=>Int(-1),
            (PAPER|BUKKIT,"getNumPlayers")=>self.field(this,"online"),
            (PAPER|BUKKIT,"getMaxPlayers")=>self.field(this,"max"),
            (PAPER|BUKKIT,"getPlayerSample"|"getListedPlayers")=>self.field(this,"sample"),
            (PAPER|BUKKIT,"getVersion")=>self.field(this,"name"),
            (PAPER|BUKKIT,"getProtocolVersion")=>self.field(this,"protocol"),
            (PAPER|BUKKIT,"getServerIcon")=>self.field(this,"favicon"),
            (PAPER|BUKKIT,"getContact")=>self.field(this,"contact"),
            (PAPER|BUKKIT,"shouldHidePlayers")=>self.field(this,"hidden"),
            (PAPER|BUKKIT,"shouldSendChatPreviews")=>self.field(this,"previews").truth().into(),
            (PAPER|BUKKIT,"setNumPlayers"|"setMaxPlayers"|"setHidePlayers"|"setVersion"|"setProtocolVersion"|"setServerIcon"|"setContact")=>{
                let field=match m.name{
                    "setNumPlayers"=>"online","setMaxPlayers"=>"max","setHidePlayers"=>"hidden",
                    "setVersion"=>"name","setProtocolVersion"=>"protocol","setServerIcon"=>"favicon",_=>"contact",
                };
                self.put(this,field,first()?)?;
                Null
            }
            (PAPER|BUKKIT,"iterator")=>{
                let players=self.server()?.online().into_iter().map(|id|self.sender(Sender::Player(id))).collect::<Result<Vec<_>>>()?;
                self.iterator_of(players)?
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
