use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::Sender;
use super::{V_SERVER,B_SERVER,audience};

pub(in crate::api) const V_PLAYER:&str="com/velocitypowered/api/proxy/Player";
pub(in crate::api) const V_CONSOLE:&str="com/velocitypowered/api/proxy/ConsoleCommandSource";
pub(in crate::api) const B_PLAYER:&str="net/md_5/bungee/api/connection/ProxiedPlayer";
pub(in crate::api) const B_CONSOLE:&str="net/md_5/bungee/api/CommandSender";
const SETTINGS:&str="com/velocitypowered/api/proxy/player/PlayerSettings";
const SOURCE:&str="com/velocitypowered/api/command/CommandSource";
pub(super) const CONNECTION:&str="net/md_5/bungee/api/connection/Connection";
pub(in crate::api) const PENDING:&str="net/md_5/bungee/api/connection/PendingConnection";
pub(in crate::api) const INBOUND:&str="com/velocitypowered/api/proxy/InboundConnection";
const PERMISSIONS:&str="com/velocitypowered/api/permission/PermissionSubject";

pub(super) const JOIN:&[&str]=&[
    "net/md_5/bungee/api/event/PostLoginEvent",
    "com/velocitypowered/api/event/connection/PostLoginEvent",
    "net/md_5/bungee/api/event/ServerConnectedEvent",
    "com/velocitypowered/api/event/player/ServerConnectedEvent",
    "net/md_5/bungee/api/event/ServerSwitchEvent",
    "com/velocitypowered/api/event/player/ServerPostConnectEvent",
];

pub(super) const QUIT:&[&str]=&[
    "net/md_5/bungee/api/event/PlayerDisconnectEvent",
    "com/velocitypowered/api/event/connection/DisconnectEvent",
];

pub(super) fn native(class:&str)->bool{
    matches!(class,SETTINGS|V_PLAYER|V_CONSOLE|B_PLAYER|B_CONSOLE|CONNECTION|PENDING|INBOUND|PERMISSIONS|SOURCE)||JOIN.contains(&class)||QUIT.contains(&class)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),
        (V_PLAYER|V_CONSOLE,SOURCE|PERMISSIONS|audience::AUDIENCE)
        |(V_PLAYER,INBOUND)|(B_PLAYER,B_CONSOLE|CONNECTION|PENDING))
}

impl Execution<'_>{
    pub(in crate::api) fn proxy_sender(&mut self,sender:Sender,velocity:bool)->Result<Value>{
        let base=self.sender(sender)?;
        let class=match sender{
            Sender::Player(_)=>if velocity{V_PLAYER}else{B_PLAYER},
            Sender::Console|Sender::Remote=>if velocity{V_CONSOLE}else{B_CONSOLE}
        };
        let cached=self.field(base,class);
        if cached!=Value::Null{return Ok(cached);}
        let wrapper=self.allocate(class,match sender{Sender::Player(id)=>Data::Id(id),_=>Data::Empty})?;
        self.put(base,class,wrapper)?;
        self.put(wrapper,"sender",base)?;
        Ok(wrapper)
    }

    fn proxy_lookup(&mut self,query:Value,velocity:bool)->Result<Value>{
        let id=if self.vm.heap.class(query)?=="java/util/UUID"{Some(self.id(query)?)}else{
            let name=self.text(query)?.to_owned();
            self.server_mut()?.profile_id(&name,true)
        };
        let id=id.filter(|id|self.server.as_ref().is_some_and(|s|s.player_name(*id).is_some()));
        let result=if let Some(id)=id{self.proxy_sender(Sender::Player(id),velocity)?}else{Value::Null};
        if velocity{self.boxed("java/util/Optional",result)}else{Ok(result)}
    }

    pub(super) fn proxy_online(&mut self,velocity:bool)->Result<Value>{
        let ids=self.server()?.online();
        let players=ids.into_iter().map(|id|self.proxy_sender(Sender::Player(id),velocity)).collect::<Result<_>>()?;
        self.list(players)
    }

    pub(super) fn proxy_players(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (V_PLAYER|B_PLAYER|CONNECTION,"disconnect")=>{
                let id=self.id(this)?;
                let reason=self.join_messages(args)?;
                self.request_kick(id,&reason,"PLUGIN")?;
                Null
            }
            (V_SERVER|B_SERVER,"getPlayer")=>self.proxy_lookup(first()?,m.class==V_SERVER)?,
            (V_SERVER|B_SERVER,"getPlayerCount"|"getOnlineCount")=>Int(self.server()?.online().len() as i32),
            (V_SERVER|B_SERVER,"getAllPlayers"|"getPlayers")=>self.proxy_online(m.class==V_SERVER)?,
            (V_SERVER|B_SERVER,"getConsoleCommandSource"|"getConsole")=>self.proxy_sender(Sender::Console,m.class==V_SERVER)?,
            (event,"getPlayer") if JOIN.contains(&event)||QUIT.contains(&event)=>self.field(this,"player"),
            (V_PLAYER|B_PLAYER|PERMISSIONS|SOURCE|B_CONSOLE|V_CONSOLE,"hasPermission"|"getPermissionValue")=>{
                let sender=self.as_sender(this).ok_or_else(Fault::null)?;
                let allowed=self.allowed(sender,&self.text(first()?)?.to_owned())?;
                if m.name=="getPermissionValue"{self.velocity_constant(super::protocol::TRISTATE,if allowed{"TRUE"}else{"FALSE"})?}else{allowed.into()}
            }
            ("com/velocitypowered/api/event/connection/DisconnectEvent","<init>")=>{
                self.put(this,"player",first()?)?;
                self.put(this,"status",arg(args,1)?)?;
                Null
            }
            ("com/velocitypowered/api/event/connection/DisconnectEvent","getLoginStatus")=>{
                let status=self.field(this,"status");
                if status==Null{self.velocity_constant(super::protocol::LOGIN_STATUS,"SUCCESSFUL_LOGIN")?}else{status}
            }
            (V_PLAYER|B_PLAYER|PENDING|B_CONSOLE,"getName"|"getUsername"|"getDisplayName")=>{
                let name=match self.as_sender(this).ok_or_else(Fault::null)?{
                    Sender::Player(id)=>self.session_name(self.field(this,"sender"),id)?,
                    _=>"CONSOLE".into()
                };
                self.string(name)?
            }
            (B_PLAYER|V_PLAYER|PENDING,"getUniqueId")=>self.uuid(self.id(this)?)?,
            (V_PLAYER|INBOUND,"getVirtualHost")=>{
                let inbound=if m.class==V_PLAYER{
                    let network=self.network_connection(self.id(this)?)?;
                    self.field(network,"inbound")
                }else{this};
                self.boxed("java/util/Optional",self.field(inbound,"host"))?
            }
            (V_PLAYER,"getPlayerSettings")=>{
                let settings=self.new_object(SETTINGS)?;
                self.put(settings,"sender",self.field(this,"sender"))?;
                settings
            }
            (SETTINGS|B_PLAYER,"getLocale")|(V_PLAYER,"getEffectiveLocale")=>
                self.virtual_call(self.field(this,"sender"),"locale","()Ljava/util/Locale;",&[])?,
            (V_PLAYER,"getGameProfile")=>{
                let profile=self.game_profile(self.field(this,"sender"))?;
                let copy=self.copy_object(profile,super::login::PROFILE)?;
                let properties=self.multi_pairs(self.field(profile,"properties"))?.into_iter().map(|(_,property)|self.copy_object(property,super::login::PROPERTY)).collect::<Result<_>>()?;
                let list=self.list(properties)?;
                self.put(copy,"properties",list)?;
                copy
            }

            (V_PLAYER,"getPing")=>Long(i64::from(self.server()?.ping(self.id(this)?))),
            (B_PLAYER,"getPing")=>Int(self.server()?.ping(self.id(this)?)),
            (B_PLAYER|CONNECTION|V_PLAYER|INBOUND,"isActive"|"isConnected")=>(!self.field(self.field(this,"sender"),"disconnected").truth()&&self.server()?.player_name(self.id(this)?).is_some()).into(),
            (B_PLAYER|CONNECTION|V_PLAYER|INBOUND,"getAddress"|"getRemoteAddress"|"getSocketAddress")=>{
                if let Some(address)=self.server()?.client_address(self.id(this)?){self.socket_address(address)?}else{Null}
            }
            (V_PLAYER|B_PLAYER,"getServer"|"getCurrentServer")=>self.player_backend(this,m.class==V_PLAYER)?,
            (B_PLAYER,"getPendingConnection")=>{
                let network=self.network_connection(self.id(this)?)?;
                let pending=self.field(network,"bungee");
                if pending==Null{this}else{pending}
            }
            (PENDING,"getVersion")=>Int(self.vm.environment.protocol),
            (PENDING,"isOnlineMode")=>self.server()?.online_mode().into(),
            (V_PLAYER,"isOnlineMode")=>self.server()?.online_mode().into(),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
