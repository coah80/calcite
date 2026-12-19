use super::{B_SERVER,V_SERVER,CHANNELS,players::{self,B_PLAYER,V_PLAYER}};
use crate::api::messaging::{wire,logical,valid_channel,MAX_PAYLOAD};
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Fault,Value};
use crate::Sender;

pub(super) const BOUND:&str="com/velocitypowered/api/event/proxy/ListenerBoundEvent";
pub(super) const CLOSED:&str="com/velocitypowered/api/event/proxy/ListenerCloseEvent";
pub(super) const FORWARDING:&str="com/velocitypowered/proxy/config/PlayerInfoForwarding";
const CONFIG:&str="com/velocitypowered/proxy/config/VelocityConfiguration";
const V_CONFIG:&str="com/velocitypowered/api/proxy/config/ProxyConfig";
const B_CONFIG:&str="net/md_5/bungee/api/ProxyConfig";
const B_ADAPTER:&str="net/md_5/bungee/api/config/ConfigurationAdapter";
const B_LISTENER:&str="net/md_5/bungee/api/config/ListenerInfo";
const B_PROXY:&str="net/md_5/bungee/BungeeCord";
pub(crate) const V_PROTOCOL:&str="com/velocitypowered/api/network/ProtocolVersion";
pub(super) const V_REGISTERED:&str="com/velocitypowered/api/proxy/server/RegisteredServer";
pub(super) const V_LINK:&str="com/velocitypowered/api/proxy/ServerConnection";
const V_DEST:&str="com/velocitypowered/api/proxy/messages/ChannelMessageSink";
pub(super) const V_ID:&str="com/velocitypowered/api/proxy/messages/ChannelIdentifier";
pub(super) const V_KEY:&str="com/velocitypowered/api/proxy/messages/MinecraftChannelIdentifier";
pub(super) const V_LEGACY:&str="com/velocitypowered/api/proxy/messages/LegacyChannelIdentifier";
pub(super) const V_BACKEND:&str="com/velocitypowered/api/proxy/server/ServerInfo";
pub(super) const B_LINK:&str="net/md_5/bungee/api/connection/Server";
const V_PING:&str="com/velocitypowered/api/proxy/server/ServerPing";
const V_BUILDER:&str="com/velocitypowered/api/proxy/server/ServerPing$Builder";
const V_ICON:&str="com/velocitypowered/api/util/Favicon";
const B_BACKEND:&str="net/md_5/bungee/api/config/ServerInfo";
pub(super) const LOCAL:&str="Calcite";

pub(super) fn native(class:&str)->bool{
    matches!(class,BOUND|CLOSED|CONFIG|V_CONFIG|B_CONFIG|B_ADAPTER|B_LISTENER|B_PROXY|V_PROTOCOL|V_ID|V_KEY|V_LEGACY|V_DEST|V_REGISTERED|V_LINK|V_BACKEND|B_LINK|B_BACKEND)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(CONFIG,V_CONFIG)|(B_PROXY,B_SERVER)|(V_PLAYER|V_LINK|V_REGISTERED,V_DEST)|(V_KEY|V_LEGACY,V_ID))
}

impl Execution<'_>{
    pub(in crate::api) fn proxy_protocols(&mut self)->Result<Vec<i32>>{
        let mut versions=vec![self.vm.environment.protocol];
        let api="com/viaversion/viaversion/api/Via";
        let entry=format!("{api}.class");
        for id in 0..self.vm.plugins.len(){
            if !self.vm.plugins[id].enabled||!self.vm.classes.loaders[id].jar.has(&entry){continue;}
            self.as_plugin(id,|exec|->Result<()>{
                let provider=exec.invoke(Member::new(api,"getAPI","()Lcom/viaversion/viaversion/api/ViaAPI;"),None,&[],true)?;
                let supported=exec.virtual_call(provider,"getSupportedProtocolVersions","()Ljava/util/SortedSet;",&[])?;
                for version in exec.iterable_items(supported)?{
                    versions.push(exec.virtual_call(version,"getVersion","()I",&[])?.int()?);
                }
                Ok(())
            })?;
        }
        versions.sort_unstable();
        versions.dedup();
        Ok(versions)
    }

    pub(super) fn player_backend(&mut self,player:Value,velocity:bool)->Result<Value>{
        let class=if velocity{V_LINK}else{B_LINK};
        let link=self.proxy_link(player,class)?;
        if velocity{self.boxed("java/util/Optional",link)}else{Ok(link)}
    }

    pub(super) fn proxy_link(&mut self,player:Value,class:&str)->Result<Value>{
        let mut link=self.field(player,class);
        if link==Value::Null{
            link=self.allocate(class,Data::Id(self.id(player)?))?;
            self.put(link,"player",player)?;
            if class==V_LINK{
                let server=self.named(V_REGISTERED,LOCAL)?;
                self.put(link,"registeredServer",server)?;
            }
            self.put(player,class,link)?;
        }
        Ok(link)
    }

    fn local_ping(&mut self,velocity:bool)->Result<Value>{
        let class=if velocity{V_PING}else{"net/md_5/bungee/api/ServerPing"};
        let ping=self.new_object(class)?;
        let version=self.new_object(&format!("{class}${}",if velocity{"Version"}else{"Protocol"}))?;
        let name=self.string(self.vm.environment.version)?;
        self.put(version,"name",name)?;
        self.put(version,"protocol",Value::Int(self.vm.environment.protocol))?;
        self.put(ping,"version",version)?;
        let players=self.new_object(&format!("{class}$Players"))?;
        let ids=self.server()?.online();
        let mut sample=Vec::new();
        let ty=if velocity{"SamplePlayer"}else{"PlayerInfo"};
        let ty=format!("{class}${ty}");
        for &id in ids.iter().take(12){
            let Some(name)=self.server()?.player_name(id)else{continue};
            let entry=self.new_object(&ty)?;
            let name=self.string(name)?;
            let uuid=self.uuid(id)?;
            self.put(entry,"name",name)?;
            self.put(entry,"uuid",uuid)?;
            sample.push(entry);
        }
        let sample=if velocity{self.list(sample)?}else{self.allocate(&format!("[L{ty};"),Data::Values(sample))?};
        self.put(players,"sample",sample)?;
        self.put(players,"max",Value::Int(self.server()?.max_players()))?;
        self.put(players,"online",Value::Int(ids.len() as i32))?;
        self.put(ping,"players",players)?;
        let motd=self.component(crate::Message::legacy(self.server()?.settings().motd,'§'))?;
        self.put(ping,"description",motd)?;
        if let Some(icon)=self.server()?.favicon(){
            let value=self.allocate(if velocity{V_ICON}else{"net/md_5/bungee/api/Favicon"},Data::Text(icon))?;
            self.put(ping,"favicon",value)?;
        }
        Ok(ping)
    }

    fn backend_message(&mut self,m:Member<'_>,target:Value,args:&[Value])->Result<Value>{
        let name=logical(self.text(arg(args,0)?)?).to_owned();
        let data=arg(args,1)?;
        if self.bytes(data)?.len()>MAX_PAYLOAD{return Err(Fault::invalid("plugin message exceeds 1 MiB"));}
        let object=self.vm.heap.class(target)?;
        let Some(id)=self.id(target).ok().or_else(||self.server().ok()?.online().first().copied())else{
            return Ok(if m.result()=="Z"{false.into()}else{Value::Null});
        };
        if matches!(object,V_PLAYER|B_PLAYER){
            if !valid_channel(&name){return Err(Fault::invalid("invalid client channel"));}
            let payload=self.bytes(data)?.to_vec();
            self.server_mut()?.plugin_message(id,wire(&name),&payload);
        }else{
            let source=self.sender(Sender::Player(id))?;
            self.deliver_backend(&name,source,data)?;
        }
        Ok(if m.result()=="Z"{true.into()}else{Value::Null})
    }

    pub(super) fn proxy_network(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (CHANNELS,"register"|"unregister")|(B_SERVER,"registerChannel"|"unregisterChannel")=>{
                let channels=if m.class==CHANNELS{self.vm.heap.values(first()?)?.to_vec()}else{vec![first()?]};
                for channel in channels{
                    let name=logical(self.text(channel)?).to_owned();
                    if !valid_channel(&name){return Err(Fault::new("java/lang/IllegalArgumentException",name));}
                    let entry=(self.owner,name);
                    if m.name.starts_with("un"){self.vm.bindings.messaging.proxy.remove(&entry);}
                    else{self.vm.bindings.messaging.proxy.insert(entry);}
                }
                Null
            }
            (B_SERVER,"getChannels")=>{
                let names=self.vm.bindings.messaging.proxy.iter().map(|(_,n)|n.clone()).collect::<Vec<_>>();
                let values=names.into_iter().map(|n|self.string(n)).collect::<Result<_>>()?;
                self.set(values)?
            }
            (V_KEY,"from"|"create")=>{
                let key=if args.len()==2{format!("{}:{}",self.text(first()?)?,self.text(arg(args,1)?)?)}else{self.text(first()?)?.to_owned()};
                if !valid_channel(&key){return Err(Fault::new("java/lang/IllegalArgumentException",key));}
                self.named(V_KEY,&key)?
            }
            (V_LEGACY,"<init>")=>{
                let key=self.text(first()?)?.to_owned();
                self.object_mut(this)?.data=Data::Text(key);
                Null
            }
            (V_KEY|V_ID|V_LEGACY,"getId"|"getNamespace"|"getName")=>{
                let key=self.text(this)?;
                let (ns,name)=key.split_once(':').unwrap_or(("",key));
                self.string(match m.name{"getNamespace"=>ns,"getName"=>name,_=>key}.to_owned())?
            }
            (V_REGISTERED|V_LINK|V_DEST|V_PLAYER,"sendPluginMessage")|
            (B_LINK|B_BACKEND|B_PLAYER,"sendData")=>self.backend_message(m,this,args)?,
            (B_SERVER,"getServers"|"getServersCopy")=>{
                let key=self.string(LOCAL)?;
                let local=self.named(B_BACKEND,LOCAL)?;
                self.allocate("java/util/LinkedHashMap",Data::Map(vec![(key,local)]))?
            }
            (B_SERVER,"getServerInfo")=>if self.text(first()?)?.eq_ignore_ascii_case(LOCAL){self.named(B_BACKEND,LOCAL)?}else{Null},
            (V_REGISTERED,"ping")=>{
                if self.field(this,"info")==Null{
                    let ping=self.local_ping(true)?;
                    self.completed_future(ping)?
                }else{
                    let future=self.future()?;
                    let error=self.exception_object(Fault::new("java/net/ConnectException","No connection to this backend"))?;
                    self.finish_future(future,Null,error)?;
                    future
                }
            }
            (B_BACKEND,"ping")=>{
                let ping=self.local_ping(false)?;
                self.virtual_call(first()?,"done","(Ljava/lang/Object;Ljava/lang/Throwable;)V",&[ping,Null])?;
                Null
            }
            (V_BUILDER,"notModCompatible"|"mods")=>{
                self.put(this,"mods",args.first().copied().unwrap_or(Null))?;
                this
            }
            (V_PING,"getModinfo")=>self.boxed("java/util/Optional",self.field(this,"mods"))?,
            (V_LINK,"getServer")=>self.named(V_REGISTERED,LOCAL)?,
            (V_REGISTERED|V_LINK,"getServerInfo")=>self.named(V_BACKEND,LOCAL)?,
            (B_LINK,"getInfo")=>self.named(B_BACKEND,LOCAL)?,
            (B_BACKEND,"getName")=>self.string(LOCAL)?,
            (BOUND|CLOSED,"getListenerType")=>self.enum_value("com/velocitypowered/api/network/ListenerType","MINECRAFT")?,
            (super::PROXY_PLUGIN,"getProxy")|(B_SERVER|B_PROXY,"getInstance")=>{
                let proxy=self.named(B_PROXY,LOCAL)?;
                if self.field(proxy,&format!("{B_PROXY}.listeners"))!=Null{return Ok(Some(proxy));}
                let listener=self.server_listener()?;
                let mut sockets=Vec::new();
                for future in self.iterable_items(self.field(listener,"channels"))?{
                    sockets.push(self.virtual_call(future,"channel","()Lio/netty/channel/Channel;",&[])?);
                }
                let channels=self.set(sockets)?;
                self.put(proxy,&format!("{B_PROXY}.listeners"),channels)?;
                proxy
            }
            (B_SERVER|B_PROXY,"getConfig")=>self.named(B_CONFIG,LOCAL)?,
            (B_CONFIG,"getFaviconObject")=>if let Some(icon)=self.server()?.favicon(){
                self.allocate("net/md_5/bungee/api/Favicon",Data::Text(icon))?
            }else{Null},
            (B_SERVER|B_PROXY,"getConfigurationAdapter")=>self.named(B_ADAPTER,LOCAL)?,
            (B_ADAPTER,"getList") if self.text(first()?)?=="listeners"=>{
                let settings=self.server()?.settings();
                let host=if settings.host.is_empty(){"0.0.0.0"}else{settings.host};
                let address=format!("{host}:{}",settings.port);
                let motd=settings.motd.to_owned();
                let mut entries=Vec::new();
                for (key,value) in [("host",address),("motd",motd)]{
                    entries.push((self.string(key)?,self.string(value)?));
                }
                let listener=self.allocate("java/util/LinkedHashMap",Data::Map(entries))?;
                self.list(vec![listener])?
            }
            (B_ADAPTER,"getList")=>arg(args,1)?,
            (B_ADAPTER,"getGroups")=>{
                let group=self.string("default")?;
                self.set(vec![group])?
            }
            (B_BACKEND,"canAccess")=>true.into(),
            (B_BACKEND,"isRestricted")=>false.into(),
            (B_CONFIG|B_ADAPTER,"getListeners")=>{
                let listener=self.named(B_LISTENER,LOCAL)?;
                self.list(vec![listener])?
            }
            (V_SERVER,"getConfiguration")=>self.named(CONFIG,LOCAL)?,
            (CONFIG,"getPlayerInfoForwardingMode")=>self.velocity_constant(FORWARDING,"NONE")?,
            (CONFIG,"getCompressionLevel")=>Value::Int(1),
            (CONFIG,"getReadTimeout")=>Value::Int(30000),
            (B_LISTENER,"<init>")=>{
                for (i,name) in ["getSocketAddress","getMotd","getMaxPlayers","getTabListSize","getServerPriority","isForceDefault",
                    "getForcedHosts","getTabListType","isSetLocalAddress","isPingPassthrough","getQueryPort","isQueryEnabled","isProxyProtocol"].iter().enumerate(){
                    self.put(this,name,arg(args,i)?)?;
                }
                Null
            }
            (B_LISTENER,name) if self.object(this)?.get(name).is_some()=>self.field(this,name),
            (B_LISTENER,"getServerPriority")=>{
                let local=self.string(LOCAL)?;
                self.list(vec![local])?
            }
            (B_LISTENER|V_CONFIG,"getForcedHosts")=>self.allocate("java/util/HashMap",Data::Map(Vec::new()))?,
            (B_LISTENER,"getTabListType")=>self.string("SERVER")?,
            (B_LISTENER,"isForceDefault"|"isSetLocalAddress"|"isPingPassthrough"|"isProxyProtocol")=>false.into(),
            (CONFIG|V_CONFIG|B_CONFIG,"isOnlineMode")=>self.server()?.online_mode().into(),
            (CONFIG|V_CONFIG|B_CONFIG,"getCompressionThreshold")=>Value::Int(self.server()?.settings().compression_threshold),
            (V_CONFIG,"getAttemptConnectionOrder")=>{
                let name=self.string(LOCAL)?;
                self.list(vec![name])?
            }
            (V_CONFIG,"getFavicon")=>{
                let icon=self.server()?.favicon().map(|data|self.allocate(V_ICON,Data::Text(data))).transpose()?.unwrap_or(Null);
                self.boxed("java/util/Optional",icon)?
            }
            (V_CONFIG,"getShowMaxPlayers")|(B_LISTENER,"getMaxPlayers"|"getTabListSize")=>Value::Int(self.server()?.max_players()),
            (B_LISTENER,"getMotd")=>self.string(self.server()?.settings().motd.to_owned())?,
            (V_CONFIG,"getMotd")=>self.component(crate::Message::legacy(self.server()?.settings().motd,'§'))?,
            (B_LISTENER,"isQueryEnabled")=>self.server()?.settings().query_enabled.into(),
            (B_LISTENER,"getQueryPort")=>Value::Int(self.server()?.settings().query_port),
            (CONFIG,"getBind")|(B_LISTENER|BOUND|CLOSED|V_BACKEND|B_BACKEND|V_SERVER,"getAddress"|"getSocketAddress"|"getBoundAddress")=>{
                let settings=self.server()?.settings();
                let host=settings.host.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED.into());
                self.socket_address(std::net::SocketAddr::new(host,settings.port as u16))?
            }
            (V_REGISTERED,"getPlayersConnected")=>self.proxy_online(true)?,
            (B_BACKEND,"getPlayers")=>self.proxy_online(false)?,
            (B_BACKEND,"getMotd")=>self.string(self.server()?.settings().motd.to_owned())?,
            (V_LINK,"getPlayer")=>self.field(this,"player"),
            (event,"getFrom"|"getPreviousServer") if players::JOIN.contains(&event)=>{
                if m.result()=="Ljava/util/Optional;"{self.boxed("java/util/Optional",Null)?}else{Null}
            }
            ("com/velocitypowered/api/event/player/ServerConnectedEvent","getServer")=>self.named(V_REGISTERED,LOCAL)?,
            ("net/md_5/bungee/api/event/ServerConnectedEvent","getServer")=>self.player_backend(self.field(this,"player"),false)?,
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
