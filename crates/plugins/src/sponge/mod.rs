mod manifest;
mod lifecycle;
mod commands;

pub(crate) use manifest::discover;
pub(crate) use lifecycle::{construct,lifecycle,service};
pub(crate) use commands::run;

use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value,reference_type};

const CONTAINER:&str="org/spongepowered/plugin/PluginContainer";
const LEGACY_CONTAINER:&str="org/spongepowered/api/plugin/PluginContainer";
const METADATA:&str="org/spongepowered/plugin/metadata/PluginMetadata";
const SPONGE:&str="org/spongepowered/api/Sponge";
const GAME:&str="org/spongepowered/api/Game";
const SERVER:&str="org/spongepowered/api/Server";
const EVENTS:&str="org/spongepowered/api/event/EventManager";
const PLATFORM:&str="org/spongepowered/api/Platform";
const VERSION:&str="org/spongepowered/api/MinecraftVersion";

pub(crate) fn native(name:&str)->bool{
    name.starts_with("org/spongepowered/api/")||name.starts_with("org/spongepowered/plugin/")
}

pub(crate) fn visible(exec:&Execution<'_>,name:&str)->bool{
    native(name)&&exec.vm.plugins.get(exec.owner).is_some_and(|plugin|plugin.info.platform==crate::Platform::Sponge)
}

pub(crate) fn dispatch(exec:&mut Execution<'_>,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
    use Value::Null;
    if !native(m.class){return Ok(None);}
    let first=||arg(args,0);
    let owner=exec.module(this);
    let plugin=&exec.vm.plugins[owner];
    let result=match (m.class,m.name){
        (CONTAINER|LEGACY_CONTAINER,"instance"|"getInstance")=>{
            let instance=plugin.instance;
            if m.class==LEGACY_CONTAINER{exec.boxed("java/util/Optional",instance)?}else{instance}
        }
        (CONTAINER|LEGACY_CONTAINER,"logger"|"getLogger")=>{
            let ty=reference_type(m.result()).ok_or_else(||Fault::invalid("invalid logger type"))?;
            exec.named(ty,&plugin.info.name.clone())?
        }
        (CONTAINER,"metadata")=>{
            let value=exec.field(this,"metadata");
            if value!=Null{value}else{
                let metadata=exec.vm.heap.allocate(owner,METADATA,Data::Empty)?;
                exec.put(this,"metadata",metadata)?;
                metadata
            }
        }
        (METADATA,"id")|(LEGACY_CONTAINER,"getId")=>exec.string(plugin.info.name.clone())?,
        (METADATA,"version")=>exec.allocate("org/apache/maven/artifact/versioning/DefaultArtifactVersion",Data::Text(plugin.info.version.clone()))?,
        (METADATA,"name"|"description")|(LEGACY_CONTAINER,"getVersion"|"getDescription"|"getName")=>{
            let key=m.name.trim_start_matches("get").to_ascii_lowercase();
            let text=plugin.info.metadata[key].as_str().map(str::to_owned);
            if m.name=="getName"{exec.string(text.unwrap_or_else(||plugin.info.name.clone()))?}else{
                let value=text.map(|s|exec.string(s)).transpose()?.unwrap_or(Null);
                exec.boxed("java/util/Optional",value)?
            }
        }
        (SPONGE|GAME|SERVER,"game"|"getGame"|"server"|"getServer"|"asyncScheduler"|"scheduler"|"getScheduler"|"commandManager"|"getCommandManager"|"eventManager"|"getEventManager"|"platform"|"getPlatform"|"systemSubject"|"getConsole")=>{
            let ty=reference_type(m.result()).ok_or_else(||Fault::invalid("invalid Sponge service"))?;
            exec.named(ty,if m.name=="asyncScheduler"{"async"}else{"Calcite"})?
        }
        (SPONGE|GAME,"isServerAvailable")=>exec.server.is_some().into(),
        (SERVER,"onMainThread"|"isMainThread")=>(!exec.background).into(),
        (SERVER,"boundAddress"|"getBoundAddress")=>{
            let settings=exec.server()?.settings();
            let address=std::net::SocketAddr::new(settings.host.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED.into()),settings.port as u16);
            let socket=exec.socket_address(address)?;
            exec.boxed("java/util/Optional",socket)?
        }
        (SERVER,"motd")=>exec.allocate("net/kyori/adventure/text/TextComponent",Data::Rich(Box::new(crate::Message::legacy(exec.server()?.settings().motd,'§'))))?,
        (PLATFORM,"minecraftVersion"|"getMinecraftVersion")=>exec.named(VERSION,exec.vm.environment.version)?,
        (VERSION,"name"|"getName")=>exec.string(exec.vm.environment.version)?,
        (VERSION,"protocolVersion"|"getProtocol")=>Value::Int(exec.vm.environment.protocol),
        (EVENTS,"registerListeners")=>{
            if first()?!=exec.vm.plugins[exec.owner].context&&first()?!=exec.vm.plugins[exec.owner].instance{return Err(Fault::invalid("foreign Sponge listener"));}
            lifecycle::register(exec,arg(args,1)?)?;
            if m.result()=="V"{Null}else{this}
        }
        (EVENTS,"post")=>{
            lifecycle::fire(exec,first()?,false)?;
            exec.field(first()?,"cancelled").truth().into()
        }
        (class,"engine"|"game"|"plugin") if class.starts_with("org/spongepowered/api/event/lifecycle/")=>match m.name{
            "engine"=>exec.named(SERVER,"Calcite")?,"game"=>exec.named(GAME,"Calcite")?,_=>exec.field(this,"plugin")
        },
        _=>return commands::dispatch(exec,m,this,args)
    };
    Ok(Some(result))
}
