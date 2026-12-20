mod commands;
pub(super) mod channels;
pub(super) mod scheduler;
mod lifecycle;
pub(super) mod login;
mod network;
mod protocol;
mod registry;
mod encryption;
mod codecs;
mod tab;
mod requests;
mod messages;
mod sponge;
mod bungee;
pub(super) mod players;

pub(crate) use network::V_PROTOCOL;
use super::{PROXY_PLUGIN,audience,config};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Platform,Plugins,Server,Sender};

const CAFFEINE:&str="com/github/benmanes/caffeine/cache/Caffeine";
const CACHE:&str="com/github/benmanes/caffeine/cache/Cache";
const V_SERVER:&str="com/velocitypowered/api/proxy/ProxyServer";
const V_PLUGIN:&str="com/velocitypowered/api/plugin/PluginContainer";
const V_MANAGER:&str="com/velocitypowered/api/plugin/PluginManager";
const V_INFO:&str="com/velocitypowered/api/plugin/PluginDescription";
const V_VERSION:&str="com/velocitypowered/api/util/ProxyVersion";
const B_SERVER:&str="net/md_5/bungee/api/ProxyServer";
const B_MANAGER:&str="net/md_5/bungee/api/plugin/PluginManager";
const B_INFO:&str="net/md_5/bungee/api/plugin/PluginDescription";
pub(super) const EVENT_TASK:&str="com/velocitypowered/api/event/EventTask";
const EVENTS:&str="com/velocitypowered/api/event/EventManager";
const VELOCITY_EVENTS:&str="com/velocitypowered/proxy/event/VelocityEventManager";
pub(super) const HANDLER_REGISTRATION:&str="com/velocitypowered/proxy/event/VelocityEventManager$HandlerRegistration";
pub(super) const CONTINUATION_TASK:&str="com/velocitypowered/proxy/event/VelocityEventManager$ContinuationTask";
const CHANNELS:&str="com/velocitypowered/api/proxy/messages/ChannelRegistrar";

pub(super) fn applies(class:&str)->bool{
    matches!(class,CAFFEINE|CACHE)||class.starts_with("com/google/inject/")||class.starts_with("com/velocitypowered/")||class.starts_with("net/md_5/bungee/")
}

pub(super) fn native(class:&str)->bool{
    matches!(class,CAFFEINE|CACHE|V_SERVER|V_MANAGER|V_INFO|V_VERSION|V_PLUGIN|B_SERVER|B_MANAGER|B_INFO|PROXY_PLUGIN|
        HANDLER_REGISTRATION|CONTINUATION_TASK|
        "com/velocitypowered/api/proxy/crypto/IdentifiedKey"|EVENT_TASK|EVENTS|VELOCITY_EVENTS|CHANNELS|config::B_CONFIG|config::B_YAML|config::B_PROVIDER|config::B_JSON|lifecycle::INITIALIZE|lifecycle::SHUTDOWN|"com/velocitypowered/api/plugin/Plugin"|
        "com/velocitypowered/api/event/Subscribe"|"net/md_5/bungee/event/EventHandler"|"net/md_5/bungee/api/plugin/Listener")
        ||registry::native(class)||encryption::native(class)||codecs::native(class)||protocol::native(class)||requests::native(class)||tab::native(class)||class==bungee::BOSS_BAR||login::native(class)||channels::native(class)||lifecycle::native(class)||scheduler::native(class)||network::native(class)||messages::native(class)||commands::native(class)||players::native(class)
}

pub(super) fn hidden(exec:&Execution<'_>,class:&str)->bool{
    let platform=if class.starts_with("com/velocitypowered/")&&!class.starts_with("com/velocitypowered/natives/"){Platform::Velocity}
        else if class.starts_with("net/md_5/bungee/")&&!spigot_chat(class){Platform::Waterfall}
        else{return false};
    exec.vm.plugins.get(exec.owner).is_some_and(|plugin|plugin.info.platform!=platform)
}

fn spigot_chat(class:&str)->bool{
    class.starts_with("net/md_5/bungee/api/chat/")||class.starts_with("net/md_5/bungee/chat/")
        ||matches!(class,"net/md_5/bungee/api/ChatColor"|"net/md_5/bungee/api/ChatMessageType")
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    crate::sponge::assignable(name,target)||matches!((name,target),
        (VELOCITY_EVENTS,EVENTS)|(CONTINUATION_TASK,login::CONTINUATION)|(bungee::SCHEDULER,scheduler::B_SCHEDULER)
        |("net/md_5/bungee/connection/InitialHandler",players::PENDING|players::CONNECTION))
        ||(name=="net/md_5/bungee/api/chat/TextComponent"&&target=="net/md_5/bungee/api/chat/BaseComponent")||players::assignable(name,target)||commands::assignable(name,target)||network::assignable(name,target)||messages::assignable(name,target)
        ||channels::assignable(name,target)||protocol::assignable(name,target)||requests::assignable(name,target)||tab::assignable(name,target)
        ||target==audience::AUDIENCE&&name==V_SERVER
        ||target=="net/md_5/bungee/api/plugin/Event"&&name.starts_with("net/md_5/bungee/api/event/")&&name.ends_with("Event")
}

impl Plugins{
    pub(super) fn proxy_notice(&mut self,server:&mut dyn Server,id:u128,join:bool){
        self.sponge_notice(server,id,join);
        let classes=if join{players::JOIN}else{players::QUIT};
        for &class in classes{
            self.event(server,class,|exec,event|{
                let player=exec.proxy_sender(Sender::Player(id),class.starts_with("com/velocitypowered/"))?;
                exec.put(event,"player",player)?;
                exec.fire(event)
            });
        }
    }
}

impl Execution<'_>{
    pub(in crate::api) fn complete_proxy_event(&mut self,event:Value)->Result<()>{
        let callback=self.field(event,"callback");
        if callback!=Value::Null&&self.field(event,"fired").truth()&&self.field(event,"pending").int().unwrap_or(0)==0{
            self.put(event,"callback",Value::Null)?;
            self.virtual_call(callback,"done","(Ljava/lang/Object;Ljava/lang/Throwable;)V",&[event,Value::Null])?;
        }
        Ok(())
    }

    fn proxy_metadata(&mut self,owner:usize,class:&str)->Result<Value>{
        self.vm.heap.allocate(owner,class,Data::Empty)
    }

    pub(crate) fn velocity_event_field(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>>{
        Ok(Some(match (m.class,m.name){
            (VELOCITY_EVENTS,"handlersByType")=>self.velocity_handlers()?,
            (HANDLER_REGISTRATION,"plugin")=>self.proxy_metadata(self.module(self.field(this,"plugin")),V_PLUGIN)?,
            (CONTINUATION_TASK,"future")=>self.field(this,"future"),
            _=>return Ok(None),
        }))
    }

    fn proxy_module(&mut self,owner:usize,velocity:bool)->Result<Value>{
        if velocity{self.proxy_metadata(owner,V_PLUGIN)}else{Ok(self.vm.plugins[owner].instance)}
    }

    fn proxy_plugins(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let velocity=m.class==V_MANAGER;
        let kind=if velocity{Platform::Velocity}else{Platform::Waterfall};
        let value=match m.name{
            "addToClasspath" if velocity=>{
                let plugin=arg(args,0)?;
                if plugin==Null||plugin!=self.vm.plugins[self.owner].instance||self.owner!=self.principal{
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid plugin instance"));
                }
                let loader=self.loader_object(self.owner)?;
                let uri=self.virtual_call(arg(args,1)?,"toUri","()Ljava/net/URI;",&[])?;
                let url=self.virtual_call(uri,"toURL","()Ljava/net/URL;",&[])?;
                self.virtual_call(loader,"addURL","(Ljava/net/URL;)V",&[url])?;
                Null
            }
            "getPlugin"|"isLoaded"|"fromInstance"=>{
                let target=arg(args,0)?;
                let id=if m.name=="fromInstance"{Some(self.module(target)).filter(|&i|self.vm.plugins[i].instance==target)}
                    else{self.vm.names.get(&kind.key(self.text(target)?)).copied()};
                let id=id.filter(|&id|self.vm.plugins[id].info.platform==kind&&self.vm.plugins[id].loaded);
                if m.name=="isLoaded"{id.is_some().into()}else{
                    let value=if let Some(id)=id{self.proxy_module(id,velocity)?}else{Null};
                    if velocity{self.boxed("java/util/Optional",value)?}else{value}
                }
            }
            "getPlugins"=>{
                let mut values=Vec::new();
                for id in 0..self.vm.plugins.len(){
                    let plugin=&self.vm.plugins[id];
                    if plugin.info.platform==kind&&plugin.loaded{values.push(self.proxy_module(id,velocity)?);}
                }
                self.list(values)?
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    fn velocity_info(&mut self,object:Value,name:&str)->Result<Option<Value>>{
        let owner=self.module(object);
        let info=&self.vm.plugins[owner].info;
        let value=match name{
            "getId"=>self.string(info.name.clone())?,
            "getAuthors"=>{
                let names=crate::manifest::strings(&info.metadata["authors"]);
                let values=names.into_iter().map(|name|self.string(name)).collect::<Result<_>>()?;
                self.list(values)?
            }
            "getName"|"getVersion"|"getDescription"|"getUrl"|"getSource"=>{
                let value=if name=="getSource"{
                    let path=self.vm.classes.loaders[owner].jar.path.to_string_lossy().into_owned();
                    self.allocate("java/nio/file/Path",Data::Text(path))?
                }else if let Some(text)=crate::manifest::text(&info.metadata[name[3..].to_ascii_lowercase()]){
                    self.string(text)?
                }else{Value::Null};
                self.boxed("java/util/Optional",value)?
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn proxy_server_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if matches!(m.class,CAFFEINE|CACHE)&&self.vm.plugins[self.owner].info.platform==Platform::Velocity{
            let builder=m.class==CAFFEINE;
            let target=if builder{"com/google/common/cache/CacheBuilder"}else{"com/google/common/cache/Cache"};
            match (m.class,m.name){
                (CAFFEINE,"newBuilder"|"expireAfterAccess"|"expireAfterWrite"|"maximumSize"|"initialCapacity"|"build")|
                (CACHE,"getIfPresent"|"put"|"putAll"|"invalidate"|"invalidateAll"|"asMap"|"estimatedSize"|"cleanUp")=>{
                    let name=if m.name=="estimatedSize"{"size"}else{m.name};
                    let delegate=if this==Null{Null}else{self.field(this,"delegate")};
                    let Some(value)=self.library(Member::new(target,name,m.descriptor),delegate,args)?else{return Ok(None)};
                    if !builder{return Ok(Some(value));}
                    if value==delegate{return Ok(Some(this));}
                    let object=self.new_object(if m.name=="build"{CACHE}else{CAFFEINE})?;
                    self.put(object,"delegate",value)?;
                    return Ok(Some(object));
                }
                _=>return Ok(None)
            }
        }
        if m.class.starts_with("com/google/inject/"){return self.injector_api(m,this,args);}
        if let Some(value)=self.proxy_codec(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_encryption(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.velocity_registry(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.velocity_protocol(m,this,args)?{return Ok(Some(value));}
        let m=Member::new(bungee::interface(protocol::interface(m.class)),m.name,m.descriptor);
        if let Some(value)=self.velocity_request(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.velocity_tab(m,this,args)?{return Ok(Some(value));}
        if m.class==bungee::BOSS_BAR{return self.bungee_boss_bar(m,this,args);}
        if let Some(value)=self.proxy_login_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_channels(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_scheduler(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_command_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_message_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_network(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_players(m,this,args)?{return Ok(Some(value));}
        let value=match (m.class,m.name){
            ("net/md_5/bungee/api/plugin/Event","<init>"|"postCall")=>Null,
            (EVENT_TASK,"async"|"withContinuation"|"resumeWhenComplete")=>{
                let task=self.new_object(EVENT_TASK)?;
                self.object(first()?)?;
                self.put(task,m.name,first()?)?;
                self.put(task,"runnable",task)?;
                task
            }
            (EVENT_TASK,"requiresAsync")=>(self.field(this,"async")!=Null).into(),
            (EVENT_TASK,"run"|"execute")=>{
                let continuation=if m.name=="run"{self.velocity_continuation()?}else{first()?};
                let consumer=self.field(this,"withContinuation");
                if consumer!=Null{
                    self.virtual_call(consumer,"accept","(Ljava/lang/Object;)V",&[continuation])?;
                }else{
                    let future=self.field(this,"resumeWhenComplete");
                    if future!=Null{self.virtual_call(future,"join","()Ljava/lang/Object;",&[])?;}
                    else{self.virtual_call(self.field(this,"async"),"run","()V",&[])?;}
                    self.virtual_call(continuation,"resume","()V",&[])?;
                }
                Null
            }
            (config::B_CONFIG,_)=>return self.configuration(m,this,args),
            (config::B_PROVIDER|config::B_YAML|config::B_JSON,_)=>return self.configuration_provider(m,this,args),
            (V_SERVER,"shutdown") if matches!(m.descriptor,"()V"|"(Lnet/kyori/adventure/text/Component;)V")=>{
                let reason=if args.is_empty(){None}else{
                    self.object(first()?)?;
                    Some(self.message(first()?)?)
                };
                let server=self.server_mut()?;
                if !server.is_stopping(){
                    server.shutdown();
                    if let Some(reason)=reason{
                        for id in server.online(){server.kick_player(id,&reason);}
                    }
                }
                Null
            }
            (V_SERVER,"getPluginManager")=>self.named(V_MANAGER,"Calcite")?,
            (V_SERVER,"getCommandManager")=>self.named(commands::MANAGER,"Calcite")?,
            (V_SERVER,"getEventManager")=>self.named(VELOCITY_EVENTS,"Calcite")?,
            (V_SERVER,"getChannelRegistrar")=>self.named(CHANNELS,"Calcite")?,
            (V_SERVER,"getVersion")=>self.named(V_VERSION,"Calcite")?,
            (V_VERSION|B_SERVER,"getName")=>self.string("Calcite")?,
            (V_VERSION,"getVersion")=>self.vm.heap.intern("4.2.0")?,
            (B_SERVER,"getVersion")=>self.string(self.vm.environment.version)?,
            (V_VERSION,"getVendor")=>self.string("Calcite")?,
            (V_SERVER|B_SERVER,"broadcast"|"sendMessage")=>return self.audience_api(m,this,args,true),
            (PROXY_PLUGIN,"getResourceAsStream")=>self.resource(self.module(this),&self.text(first()?)?.to_owned())?,
            (B_SERVER,"getLogger")=>self.named("java/util/logging/Logger","Calcite")?,
            ("net/md_5/bungee/api/chat/ComponentBuilder","append"|"color"|"bold"|"italic"|"underlined"|"strikethrough"|"obfuscated")=>self.bungee_component(m,this,first()?)?,
            (B_SERVER,"getPluginManager")=>self.named(B_MANAGER,"Calcite")?,
            (EVENTS|VELOCITY_EVENTS,"register") if args.len()>=3=>{
                if self.module(first()?)!=self.owner{return Err(Fault::invalid("cannot register for another plugin"));}
                let priority=if args.len()==3{0}else{match arg(args,2)?{
                    Value::Int(priority)=> -priority,
                    order=>match self.text(order)?{"FIRST"=>-32768,"EARLY"=>-16384,"LAST"=>32767,"LATE"=>16384,_=>0}
                }};
                self.register_velocity_handler(arg(args,1)?,arg(args,args.len()-1)?,priority)?;
                Null
            }
            (EVENTS|VELOCITY_EVENTS,"register")|(B_MANAGER,"registerListener") if args.len()==2=>{
                let owner=self.module(first()?);
                if owner!=self.owner{return Err(Fault::invalid("cannot register for another plugin"));}
                self.register_listener(arg(args,1)?,owner)?;
                Null
            }
            (B_MANAGER,"unregisterListener")=>{self.unregister_listeners(self.owner,Some(first()?));Null}
            (EVENTS|VELOCITY_EVENTS|B_MANAGER,"unregisterListeners"|"unregisterListener")=>{
                let owner=self.module(first()?);
                if owner==self.owner{self.unregister_listeners(owner,args.get(1).copied());}
                Null
            }
            (EVENTS|VELOCITY_EVENTS,"fire") if args.len()==5=>{
                self.fire_registrations(first()?,arg(args,1)?,usize::try_from(arg(args,2)?.int()?).unwrap_or(0),arg(args,4)?)?;
                Null
            }
            (EVENTS|VELOCITY_EVENTS,"fire"|"fireAndForget")|(B_MANAGER,"callEvent") if args.len()==1=>{
                self.fire(first()?)?;
                if m.name=="callEvent"{
                    self.put(first()?,"fired",true.into())?;
                    self.complete_proxy_event(first()?)?;
                }
                if m.name=="fire"{self.completed_future(first()?)?}else if m.name=="callEvent"{first()?}else{Null}
            }
            (B_MANAGER|V_MANAGER,_)=>return self.proxy_plugins(m,args),
            (B_INFO,"getAuthor")=>self.string(crate::manifest::text(&self.vm.plugins[self.module(this)].info.metadata["author"]).unwrap_or_default())?,
            (B_INFO,_)=>return self.plugin_metadata(m,this),
            (V_PLUGIN,"getDescription")=>self.proxy_metadata(self.module(this),V_INFO)?,
            (V_PLUGIN,"getInstance")=>self.boxed("java/util/Optional",self.vm.plugins[self.module(this)].instance)?,
            (V_INFO,_)=>return self.velocity_info(this,m.name),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
