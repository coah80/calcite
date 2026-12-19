use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,Platform,Plugins,Sender,Server};
use super::{SERVER,SPONGE,lifecycle};

const PLAYER:&str="org/spongepowered/api/entity/living/player/server/ServerPlayer";
const LEGACY:&str="org/spongepowered/api/entity/living/player/Player";
const CONNECTION:&str="org/spongepowered/api/network/ServerPlayerConnection";
const SIDE:&str="org/spongepowered/api/network/ServerSideConnection";
const PLAY:&str="org/spongepowered/api/network/ServerConnectionState$Game";
const MUTABLE:&str="org/spongepowered/api/data/value/Value$Mutable";
const USER:&str="org/spongepowered/api/entity/living/player/User";
const PROPERTY:&str="org/spongepowered/api/profile/property/ProfileProperty";
const CHANGE_WORLD:&str="org/spongepowered/api/event/entity/ChangeEntityWorldEvent";
const PROPERTIES:&str="org/spongepowered/api/world/server/storage/ServerWorldProperties";
const SUBJECT_PROXY:&str="org/spongepowered/api/service/permission/SubjectProxy";
const PROFILE:&str="org/spongepowered/api/profile/GameProfile";
const WORLD:&str="org/spongepowered/api/world/server/ServerWorld";
const LOCATION:&str="org/spongepowered/api/world/server/ServerLocation";
const CONSOLE:&str="org/spongepowered/api/command/source/ConsoleSource";
const SYSTEM:&str="org/spongepowered/api/SystemSubject";
const TEXT:&str="org/spongepowered/api/text/Text";
const SOURCE:&str="org/spongepowered/api/command/CommandSource";
const SUBJECT:&str="org/spongepowered/api/service/permission/Subject";
const NAMEABLE:&str="org/spongepowered/api/util/Nameable";
const NETWORK:&str="org/spongepowered/api/event/network/";

pub(crate) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),
        (PLAYER,LEGACY|"org/spongepowered/api/entity/Entity")|
        (PLAYER|USER|SYSTEM,NAMEABLE|SUBJECT|SUBJECT_PROXY)|
        (PLAYER|SYSTEM,"net/kyori/adventure/audience/Audience")|
        (LEGACY|CONSOLE,SOURCE)|(TEXT,"org/spongepowered/api/text/TextRepresentable")|
        (WORLD,"org/spongepowered/api/world/World")|(SERVER,"org/spongepowered/api/Engine")|
        (CONNECTION,"org/spongepowered/api/network/EngineConnection"|SIDE)|(PLAY,"org/spongepowered/api/network/ServerConnectionState"))
}

pub(super) fn console(exec:&mut Execution<'_>,sender:Sender,legacy:bool)->Result<Value>{
    let base=exec.sender(sender)?;
    let ty=if legacy{CONSOLE}else{SYSTEM};
    let cached=exec.field(base,ty);
    if cached!=Value::Null{return Ok(cached);}
    let value=exec.new_object(ty)?;
    exec.put(value,"sender",base)?;
    exec.put(base,ty,value)?;
    Ok(value)
}

pub(crate) fn player(exec:&mut Execution<'_>,id:u128,legacy:bool)->Result<Value>{
    let ty=if legacy{LEGACY}else{PLAYER};
    let base=exec.sender(Sender::Player(id))?;
    let cached=exec.field(base,ty);
    if cached!=Value::Null{return Ok(cached);}
    let value=exec.allocate(ty,Data::Id(id))?;
    exec.put(value,"sender",base)?;
    exec.put(base,ty,value)?;
    Ok(value)
}

pub(crate) fn connection(exec:&mut Execution<'_>,player:Value)->Result<Value>{
    let cached=exec.field(player,"connection");
    if cached!=Value::Null{return Ok(cached);}
    let value=exec.new_object(CONNECTION)?;
    exec.put(value,"player",player)?;
    exec.put(player,"connection",value)?;
    Ok(value)
}

fn world(exec:&mut Execution<'_>,index:usize)->Result<Value>{
    let key=exec.server()?.world(index).ok_or_else(||Fault::invalid("missing Sponge world"))?.key;
    let value=exec.named(WORLD,&key)?;
    exec.put(value,"index",Value::Int(index as i32))?;
    Ok(value)
}

fn player_data(exec:&mut Execution<'_>,player:Value,key:&str)->Result<Value>{
    let id=exec.id(player)?;
    Ok(match key{
        "sponge:display_name"=>exec.virtual_call(exec.field(player,"sender"),"displayName","()Lnet/kyori/adventure/text/Component;",&[])?,
        "sponge:health"=>{
            let Some(health)=exec.server()?.health(id)else{return Ok(Value::Null)};
            exec.boxed("java/lang/Double",Value::Double(f64::from(health.current)))?
        }
        "sponge:game_mode"=>{
            let Some(mode)=exec.server()?.game_mode(id,false)else{return Ok(Value::Null)};
            exec.named("org/spongepowered/api/entity/living/player/gamemode/GameMode",mode)?
        }
        "sponge:experience"|"sponge:experience_level"=>{
            let Some(state)=exec.server()?.state(id)else{return Ok(Value::Null)};
            exec.boxed("java/lang/Integer",Value::Int(if key=="sponge:experience"{state.total}else{state.level}))?
        }
        "sponge:statistics"=>{
            let mut values=Vec::new();
            for &stat in (exec.vm.environment.registry)("minecraft:custom_stat"){
                if let Some(count)=exec.server_mut()?.statistic(id,"minecraft:custom",stat,None){
                    let key=exec.named(super::registry::STAT,stat)?;
                    let value=exec.boxed("java/lang/Long",Value::Long(i64::from(count)))?;
                    values.push((key,value));
                }
            }
            exec.allocate("java/util/LinkedHashMap",Data::Map(values))?
        }
        _=>Value::Null
    })
}

impl Plugins{
    pub fn sponge_refresh(&mut self,server:&mut dyn Server){
        let class="org/spongepowered/api/event/lifecycle/RefreshGameEvent";
        let Some(owner)=self.sponge_listener(class)else{return};
        self.attempt(Some(server),owner,class,|exec|{
            let event=exec.new_object(class)?;
            lifecycle::fire(exec,event,false)
        });
    }

    pub fn sponge_changed_world(&mut self,server:&mut dyn Server,id:u128,old:usize){
        let Some(owner)=self.sponge_listener(CHANGE_WORLD)else{return};
        self.attempt(Some(server),owner,CHANGE_WORLD,|exec|{
            let event=exec.new_object(CHANGE_WORLD)?;
            let entity=player(exec,id,false)?;
            let from=world(exec,old)?;
            let to=world(exec,exec.server()?.location(id).ok_or_else(Fault::null)?.world)?;
            exec.put(event,"entity",entity)?;
            exec.put(event,"originalWorld",from)?;
            exec.put(event,"destinationWorld",to)?;
            lifecycle::fire(exec,event,false)
        });
    }

    pub(crate) fn sponge_notice(&mut self,server:&mut dyn Server,id:u128,join:bool){
        let types:&[(&str,bool)]=if join{&[("ClientConnectionEvent$Join",true),("ServerSideConnectionEvent$Join",false)]}
            else{&[("ClientConnectionEvent$Disconnect",true),("ServerSideConnectionEvent$Leave",false),("ServerSideConnectionEvent$Disconnect",false)]};
        for &(kind,legacy) in types{
            let class=format!("{NETWORK}{kind}");
            let Some(owner)=self.sponge_listener(&class)else{continue};
            self.attempt(Some(server),owner,&class,|exec|{
                let event=exec.new_object(&class)?;
                let player=player(exec,id,legacy)?;
                exec.put(event,"player",player)?;
                lifecycle::fire(exec,event,false)
            });
        }
    }

    fn sponge_listener(&self,class:&str)->Option<usize>{
        self.plugins.iter().position(|p|p.enabled&&p.info.platform==Platform::Sponge&&self.heap.field(p.context,class)!=Value::Null)
    }

    pub(crate) fn sponge_auth(&mut self,server:&mut dyn Server,login:&crate::Login<'_>)->Option<Message>{
        for kind in ["ClientConnectionEvent$Auth","ServerSideConnectionEvent$Auth"]{
            let class=format!("{NETWORK}{kind}");
            let Some(owner)=self.sponge_listener(&class)else{continue};
            let result=self.attempt(Some(server),owner,&class,|exec|{
                let profile=exec.allocate(PROFILE,Data::Id(login.id))?;
                let name=exec.string(login.name)?;
                exec.put(profile,"name",name)?;
                let event=exec.new_object(&class)?;
                exec.put(event,"profile",profile)?;
                lifecycle::fire(exec,event,false)?;
                if !exec.field(event,"cancelled").truth(){return Ok(None);}
                let message=exec.field(event,"message");
                Ok(Some(if let Some(Data::Rich(text))=exec.object(message).ok().map(|o|&o.data){text.as_ref().clone()}else{Message::literal("Login cancelled")}))
            });
            match result{
                Some(None)=>continue,
                Some(reason)=>return reason,
                None=>return Some(Message::literal("A login plugin failed to check your account."))
            }
        }
        None
    }
}

pub(super) fn dispatch(exec:&mut Execution<'_>,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
    use Value::{Null,Int,Double};
    let first=||arg(args,0);
    let result=match (m.class,m.name){
        (SPONGE|SERVER,"getConsole"|"systemSubject")=>console(exec,Sender::Console,m.name=="getConsole")?,
        (SERVER,"onlinePlayers"|"getOnlinePlayers")|(WORLD,"players")=>{
            let mut ids=exec.server()?.online();
            if m.class==WORLD{
                let index=exec.field(this,"index").int()? as usize;
                ids.retain(|&id|exec.server.as_ref().and_then(|s|s.location(id)).is_some_and(|loc|loc.world==index));
            }
            let values=ids.into_iter().map(|id|player(exec,id,m.name=="getOnlinePlayers")).collect::<Result<_>>()?;
            exec.list(values)?
        }
        (SERVER,"player"|"getPlayer")=>{
            let id=if exec.vm.heap.class(first()?)?=="java/util/UUID"{Some(exec.id(first()?)?)}else{
                let name=exec.text(first()?)?.to_owned();
                exec.server_mut()?.profile_id(&name,true)
            };
            let found=if let Some(id)=id&&exec.server()?.player_name(id).is_some(){player(exec,id,m.name=="getPlayer")?}else{Null};
            exec.boxed("java/util/Optional",found)?
        }
        ("org/spongepowered/api/world/server/WorldManager","worlds")=>{
            let values=(0..exec.server()?.world_count()).map(|i|world(exec,i)).collect::<Result<_>>()?;
            exec.list(values)?
        }
        ("org/spongepowered/api/world/server/WorldManager","world")=>{
            let key=exec.text(first()?)?;
            let index=(0..exec.server()?.world_count()).find(|&i|exec.server.as_deref().and_then(|s|s.world(i)).is_some_and(|w|w.key==key));
            let value=index.map(|i|world(exec,i)).transpose()?.unwrap_or(Null);
            exec.boxed("java/util/Optional",value)?
        }
        (WORLD,"properties")=>exec.copy_object(this,PROPERTIES)?,
        (PROPERTIES,"name")=>{
            let index=exec.field(this,"index").int()? as usize;
            exec.string(exec.server()?.world(index).ok_or_else(Fault::null)?.name)?
        }
        (CHANGE_WORLD,"entity"|"originalWorld"|"destinationWorld")=>exec.field(this,m.name),
        (WORLD,"key")=>exec.named("org/spongepowered/api/ResourceKey",&exec.text(this)?.to_owned())?,
        (PLAYER,"world"|"serverLocation"|"location")=>{
            let loc=exec.server()?.location(exec.id(this)?).ok_or_else(Fault::null)?;
            let world=world(exec,loc.world)?;
            if m.name=="world"{world}else{
                let value=exec.new_object(LOCATION)?;
                exec.put(value,"world",world)?;
                for (key,n) in ["x","y","z"].into_iter().zip(loc.position){exec.put(value,key,Double(n))?;}
                value
            }
        }
        (LOCATION,"world"|"x"|"y"|"z")=>exec.field(this,m.name),
        (PLAYER,"connection")=>connection(exec,this)?,
        (CONNECTION,"player")=>exec.field(this,"player"),
        (SIDE|CONNECTION,"state")=>{
            let player=exec.field(this,"player");
            let state=if exec.server()?.player_name(exec.id(player)?).is_some(){
                let state=exec.new_object(PLAY)?;
                exec.put(state,"player",player)?;
                state
            }else{Null};
            exec.boxed("java/util/Optional",state)?
        }
        (PLAYER,"user")=>exec.copy_object(this,USER)?,
        (USER,"player")=>{
            let id=exec.id(this)?;
            let value=if exec.server()?.player_name(id).is_some(){player(exec,id,false)?}else{Null};
            exec.boxed("java/util/Optional",value)?
        }
        (PLAYER,"get")=>{
            let key=exec.text(first()?)?.to_owned();
            let value=player_data(exec,this,&key)?;
            exec.boxed("java/util/Optional",value)?
        }
        (PLAYER,"displayName"|"health"|"gameMode")=>{
            let key=match m.name{"displayName"=>"sponge:display_name","health"=>"sponge:health",_=>"sponge:game_mode"};
            let value=player_data(exec,this,key)?;
            exec.boxed(MUTABLE,value)?
        }
        (MUTABLE,"get")=>exec.field(this,"value"),
        (PROFILE,"of")=>{
            let profile=exec.allocate(PROFILE,Data::Id(exec.id(first()?)?))?;
            exec.put(profile,"name",arg(args,1)?)?;
            profile
        }
        (PROFILE,"properties"|"withProperty")=>{
            let properties=exec.field(this,"properties");
            let mut entries=if properties==Null{Vec::new()}else{exec.iterable_items(properties)?};
            if m.name=="properties"{exec.list(entries)?}else{
                entries.push(first()?);
                let profile=exec.copy_object(this,PROFILE)?;
                let list=exec.list(entries)?;
                exec.put(profile,"properties",list)?;
                profile
            }
        }
        (PROPERTY,"of")=>{
            let property=exec.new_object(PROPERTY)?;
            for (&value,key) in args.iter().zip(["name","value","signature"]){exec.put(property,key,value)?;}
            property
        }
        (PROPERTY,"name"|"value")=>exec.field(this,m.name),
        (PROPERTY,"signature")=>exec.boxed("java/util/Optional",exec.field(this,"signature"))?,
        (PLAY|CONNECTION,"latency")=>Int(exec.server()?.ping(exec.id(exec.field(this,"player"))?)),
        (PROFILE,"name"|"getName")=>exec.boxed("java/util/Optional",exec.field(this,"name"))?,
        (PROFILE,"uuid"|"getUniqueId")|(PLAYER|USER|LEGACY,"uniqueId"|"getUniqueId")=>exec.uuid(exec.id(this)?)?,
        (PLAYER|USER|LEGACY,"isOnline")=>exec.server()?.player_name(exec.id(this)?).is_some().into(),
        (PLAYER|LEGACY,"hasPlayedBefore")=>exec.server()?.has_played_before(exec.id(this)?).into(),
        (PLAYER|USER|LEGACY|NAMEABLE|SYSTEM|CONSOLE|SUBJECT|SUBJECT_PROXY,"name"|"getName"|"displayName"|"hasPermission"|"sendMessage"|"locale")=>{
            let name=if m.name=="name"{"getName"}else{m.name};
            exec.virtual_call(exec.field(this,"sender"),name,m.descriptor,args)?
        }
        (PLAYER|LEGACY,"kick")|(CONNECTION,"close")=>{
            let player=if m.class==CONNECTION{exec.field(this,"player")}else{this};
            exec.virtual_call(exec.field(player,"sender"),"kick",m.descriptor,args)?
        }
        (class,name) if class.starts_with(NETWORK)=>match name{
            "player"|"getTargetEntity"=>exec.field(this,"player"),
            "profile"|"getProfile"=>exec.field(this,"profile"),
            "isCancelled"=>exec.field(this,"cancelled").truth().into(),
            "setCancelled"|"setMessage"|"setMessageCancelled"=>{
                let key=match name{"setCancelled"=>"cancelled","setMessage"=>"message",_=>"messageCancelled"};
                exec.put(this,key,first()?)?;
                Null
            }
            _=>return Ok(None)
        },
        (TEXT,"of")=>{
            let text=exec.describe(first()?,"")?;
            exec.allocate(TEXT,Data::Rich(Box::new(Message::literal(&text))))?
        }
        (TEXT,"toPlain")=>{
            let Data::Rich(text)=&exec.object(this)?.data else{return Err(Fault::invalid("invalid Sponge text"))};
            exec.string(text.text().to_owned())?
        }
        ("org/spongepowered/api/text/serializer/TextSerializer"|"org/spongepowered/api/text/serializer/FormattingCodeTextSerializer","deserialize")=>{
            let text=exec.text(first()?)?;
            let message=if exec.text(this)?=="JSON"{
                let json=serde_json::from_str(text).map_err(|e|Fault::new("org/spongepowered/api/text/serializer/TextParseException",e.to_string()))?;
                Message::from_tag(&calcite_nbt::json_to_tag(&json))
            }else{Message::legacy(text,'&')};
            exec.allocate(TEXT,Data::Rich(Box::new(message)))?
        }
        _=>return Ok(None)
    };
    Ok(Some(result))
}
