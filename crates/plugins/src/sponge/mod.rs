mod manifest;
mod lifecycle;
mod commands;
mod players;
mod scheduler;
mod registry;

pub(crate) use players::{assignable,player,connection};
pub(crate) use scheduler::SCHEDULED;

pub(crate) use manifest::discover;
pub(crate) use lifecycle::{bind_container,construct,lifecycle,service};
pub(crate) use commands::{run,allowed,suggest};

use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value,reference_type};

const CONTAINER:&str="org/spongepowered/plugin/PluginContainer";
const LEGACY_CONTAINER:&str="org/spongepowered/api/plugin/PluginContainer";
const METADATA:&str="org/spongepowered/plugin/metadata/PluginMetadata";
const SPONGE:&str="org/spongepowered/api/Sponge";
const GAME:&str="org/spongepowered/api/Game";
const SERVER:&str="org/spongepowered/api/Server";
const EVENTS:&str="org/spongepowered/api/event/EventManager";
const PLUGINS:&str="org/spongepowered/api/plugin/PluginManager";
const PLATFORM:&str="org/spongepowered/api/Platform";
const VERSION:&str="org/spongepowered/api/MinecraftVersion";

pub(crate) fn native(name:&str)->bool{
    name.starts_with("org/spongepowered/api/")||name.starts_with("org/spongepowered/plugin/")
}

pub(crate) fn visible(exec:&Execution<'_>,name:&str)->bool{
    native(name)&&exec.vm.plugins.get(exec.owner).is_some_and(|plugin|plugin.info.platform==crate::Platform::Sponge)
}

const CAUSE:&str="org/spongepowered/api/event/Cause";
const CAUSE_BUILDER:&str="org/spongepowered/api/event/Cause$Builder";
const TRI:&str="org/spongepowered/api/util/Tristate";
const COMPONENT:&str="org/spongepowered/api/Platform$Component";
const METRICS:&str="org/spongepowered/api/util/metric/MetricsConfigManager";

pub(crate) fn field(exec:&mut Execution<'_>,m:Member<'_>)->Result<Option<Value>>{
    if let Some(value)=registry::field(exec,m)?{return Ok(Some(value));}
    let ty=match (m.class,m.name){
        (COMPONENT,"IMPLEMENTATION"|"API"|"GAME"|"LAUNCHER")|(TRI,"TRUE"|"FALSE"|"UNDEFINED")=>m.class,
        ("org/spongepowered/api/text/serializer/TextSerializers","JSON"|"FORMATTING_CODE")=>reference_type(m.descriptor).ok_or_else(Fault::null)?,
        _=>return Ok(None)
    };
    exec.named(ty,m.name).map(Some)
}

pub(crate) fn dispatch(exec:&mut Execution<'_>,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
    use Value::Null;
    if !native(m.class){return Ok(None);}
    if let Some(value)=registry::dispatch(exec,m,this,args)?{return Ok(Some(value));}
    if let Some(value)=scheduler::dispatch(exec,m,this,args)?{return Ok(Some(value));}
    if let Some(value)=exec.sponge_channels(m,this,args)?{return Ok(Some(value));}
    if let Some(value)=players::dispatch(exec,m,this,args)?{return Ok(Some(value));}
    let first=||arg(args,0);
    let owner=exec.module(this);
    let plugin=&exec.vm.plugins[owner];
    let result=match (m.class,m.name){
        (SPONGE|GAME,"pluginManager"|"getPluginManager")=>exec.named(PLUGINS,"Calcite")?,
        (PLUGINS,"plugin"|"getPlugin"|"isLoaded"|"fromInstance")=>{
            let target=first()?;
            let id=if m.name=="fromInstance"{
                let id=exec.module(target);
                (target!=Null&&exec.vm.plugins[id].instance==target).then_some(id)
            }else{
                exec.vm.names.get(&crate::Platform::Sponge.key(exec.text(target)?)).copied()
            };
            let container=id.map(|id|&exec.vm.plugins[id]).filter(|p|p.info.platform==crate::Platform::Sponge&&p.loaded)
                .map_or(Null,|p|p.context);
            if m.name=="isLoaded"{(container!=Null).into()}else{exec.boxed("java/util/Optional",container)?}
        }
        (PLUGINS,"plugins"|"getPlugins")=>{
            let plugins=exec.vm.plugins.iter().filter(|p|p.info.platform==crate::Platform::Sponge&&p.loaded&&p.context!=Null)
                .map(|p|p.context).collect();
            exec.list(plugins)?
        }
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
        (METADATA,"id"|"version"|"name"|"description") if exec.field(this,"id")!=Null=>match m.name{
            "id"=>exec.field(this,"id"),
            "version"=>exec.allocate("org/apache/maven/artifact/versioning/DefaultArtifactVersion",Data::Text(exec.vm.environment.version.into()))?,
            _=>exec.boxed("java/util/Optional",exec.field(this,m.name))?
        },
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
        (SPONGE|GAME|SERVER,"game"|"getGame"|"server"|"getServer"|"asyncScheduler"|"scheduler"|"getScheduler"|"commandManager"|"getCommandManager"|"eventManager"|"getEventManager"|"platform"|"getPlatform"|"channelManager"|"worldManager"|"metricsConfigManager")=>{
            let ty=reference_type(m.result()).ok_or_else(||Fault::invalid("invalid Sponge service"))?;
            exec.named(ty,if m.name=="asyncScheduler"{"async"}else{"Calcite"})?
        }
        (SPONGE|GAME,"isClientAvailable")=>false.into(),
        (SERVER,"isOnlineModeEnabled")=>exec.server()?.online_mode().into(),
        (SERVER,"maxPlayers")=>Value::Int(exec.server()?.max_players()),
        (METRICS,"collectionState"|"effectiveCollectionState")=>exec.named(TRI,"UNDEFINED")?,
        (TRI,"asBoolean")=>(exec.text(this)?=="TRUE").into(),
        (PLATFORM,"container")=>{
            let kind=exec.text(first()?)?.to_owned();
            let container=exec.named(CONTAINER,&kind)?;
            let meta=exec.named(METADATA,&kind)?;
            let id=exec.string(if kind=="GAME"{"minecraft"}else{"calcite"})?;
            let name=exec.string(if kind=="GAME"{"Minecraft"}else{"Calcite"})?;
            exec.put(meta,"id",id)?;
            exec.put(meta,"name",name)?;
            exec.put(container,"metadata",meta)?;
            container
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
        (CAUSE,"builder")=>exec.allocate(CAUSE_BUILDER,Data::Values(Vec::new()))?,
        (CAUSE_BUILDER,"append")=>{
            exec.object(first()?)?;
            exec.vm.heap.append_element(this,first()?)?;
            this
        }
        (CAUSE_BUILDER,"build")=>{
            let values=exec.vm.heap.values(this)?.to_vec();
            if values.is_empty(){return Err(Fault::new("java/lang/IllegalStateException","empty event cause"));}
            exec.allocate(CAUSE,Data::Values(values))?
        }
        (CAUSE,"root")=>arg(&exec.vm.heap.values(this)?,0)?,
        (CAUSE,"first"|"last")=>{
            let ty=exec.text(first()?)?.to_owned();
            let mut values=exec.vm.heap.values(this)?.to_vec();
            if m.name=="last"{values.reverse();}
            let mut found=Null;
            for value in values{if exec.is_instance(value,&ty)?{found=value;break;}}
            exec.boxed("java/util/Optional",found)?
        }
        (lifecycle::PROVIDE,"suggest")=>{
            exec.object(first()?)?;
            exec.put(this,"supplier",first()?)?;
            Null
        }
        (SERVER,"serviceProvider")=>exec.named("org/spongepowered/api/service/ServiceProvider$ServerScoped","Calcite")?,
        ("org/spongepowered/api/service/ServiceProvider$ServerScoped"|"org/spongepowered/api/service/ServiceProvider","provide"|"economyService")=>{
            let name=if m.name=="economyService"{"org/spongepowered/api/service/economy/EconomyService"}else{exec.text(first()?)?};
            let key=format!("service.{name}");
            let value=exec.vm.plugins.iter().filter(|p|p.enabled&&p.info.platform==crate::Platform::Sponge)
                .map(|p|exec.field(p.context,&key)).find(|&value|value!=Null).unwrap_or(Null);
            exec.boxed("java/util/Optional",value)?
        }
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
