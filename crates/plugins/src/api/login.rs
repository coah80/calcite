use std::net::SocketAddr;

use super::COMPONENT;
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use crate::{Location,Message,Plugins,Sender,Server};

pub(super) const PRE:&str="org/bukkit/event/player/AsyncPlayerPreLoginEvent";
pub(super) const LOGIN:&str="org/bukkit/event/player/PlayerLoginEvent";
pub(super) const ASYNC_RESULT:&str="org/bukkit/event/player/AsyncPlayerPreLoginEvent$Result";
pub(super) const RESULT:&str="org/bukkit/event/player/PlayerLoginEvent$Result";
pub(super) const OLD_RESULT:&str="org/bukkit/event/player/PlayerPreLoginEvent$Result";

pub struct Login<'a>{
    pub id:u128,
    pub name:&'a str,
    pub address:SocketAddr,
    pub hostname:&'a str,
    pub transferred:bool,
    pub spawn:Option<Location>,
}

impl Plugins{
    pub fn player_login(&mut self,server:&mut dyn Server,login:Login<'_>)->Option<Message>{
        if !self.initialize_channel(server,login.id){
            self.disconnect_player(server,login.id);
            return Some(Message::literal("Could not initialize the network channel."));
        }
        if let Some(reason)=self.sponge_auth(server,&login){
            self.disconnect_player(server,login.id);
            return Some(reason);
        }
        for class in [super::proxy::login::V_LOGIN,PRE,LOGIN]{
            if !self.listens(class) || class==PRE&&self.pre_login_checked(login.id){continue;}
            let outcome=self.event(server,class,|exec,event|{
                if class==super::proxy::login::V_LOGIN{exec.velocity_login(event,login.id)}
                else{exec.login_event(event,class,&login)}
            });
            let reason=match outcome{
                Some(None)=>continue,
                Some(Some(message))=>message,
                None=>Message::literal("A login plugin failed to check your account."),
            };
            self.disconnect_player(server,login.id);
            return Some(reason);
        }
        None
    }
}

impl Execution<'_>{
    pub(super) fn save_disconnected_player(&mut self,player:Value,id:u128)->Result<()>{
        if let Some(name)=self.server()?.player_name(id){
            let name=self.string(name)?;
            self.put(player,"sessionName",name)?;
        }
        if let Some(locale)=self.server()?.language(id).map(str::to_owned){
            let locale=self.string(locale)?;
            self.put(player,"sessionLocale",locale)?;
        }
        if let Some(address)=self.server()?.client_address(id){
            let address=self.socket_address(address)?;
            self.put(player,"sessionAddress",address)?;
        }
        if let Some(location)=self.server()?.location(id){
            let location=self.location_object(location,None)?;
            self.put(player,"sessionLocation",location)?;
            let handle=self.field(player,"handle");
            if handle!=Value::Null{self.put(handle,"sessionLocation",location)?;}
        }
        if let Some(state)=self.server()?.state(id){self.store_saved_state(player,&state)?;}
        self.put(player,"disconnected",true.into())
    }

    pub(super) fn session_name(&self,player:Value,id:u128)->Result<String>{
        if !self.field(player,"disconnected").truth()&&let Some(name)=self.server()?.player_name(id){return Ok(name);}
        Ok(self.text(self.field(player,"sessionName")).unwrap_or_default().to_owned())
    }

    pub(super) fn login_event(&mut self,event:Value,class:&str,login:&Login<'_>)->Result<Option<Option<Message>>>{
        let pre=class==PRE;
        let name=self.string(login.name)?;
        let uuid=self.uuid(login.id)?;
        let hostname=self.string(login.hostname)?;
        let remote=self.socket_address(login.address)?;
        let allowed=self.enum_value(if pre{ASYNC_RESULT}else{RESULT},"ALLOWED")?;
        self.put(event,"async",pre.into())?;
        self.put(event,"transferred",login.transferred.into())?;
        self.put(event,"name",name)?;
        self.put(event,"uuid",uuid)?;
        self.put(event,"hostname",hostname)?;
        self.put(event,"remote",remote)?;
        self.put(event,"result",allowed)?;
        if !pre{
            let player=self.sender(Sender::Player(login.id))?;
            let loc=self.location_object(login.spawn.ok_or_else(crate::vm::Fault::null)?,None)?;
            self.put(player,"sessionName",name)?;
            self.put(player,"sessionAddress",remote)?;
            self.put(player,"sessionLocation",loc)?;
            self.put(event,"player",player)?;
        }
        self.background=pre;
        if !self.fire_checked(event)?{return Ok(None);}
        let player=self.field(event,"player");
        if player!=Value::Null{
            for key in ["sessionName","sessionAddress"]{self.put(player,key,Value::Null)?;}
        }
        if self.text(self.field(event,"result"))?=="ALLOWED"{return Ok(Some(None));}
        let kick=self.field(event,"kick");
        let message=if kick==Value::Null{Message::literal("Login denied.")}else{self.message(kick)?};
        Ok(Some(Some(message)))
    }

    pub(super) fn login_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let pre=self.vm.heap.class(this)?==PRE;
        let kind=if pre{ASYNC_RESULT}else{RESULT};
        let value=match m.name{
            "getName"=>self.field(this,"name"),
            "getUniqueId"=>self.field(this,"uuid"),
            "getHostname"=>self.field(this,"hostname"),
            "isTransferred"=>self.field(this,"transferred").truth().into(),
            "getAddress"|"getRealAddress"|"getRawAddress"=>self.field(self.field(this,"remote"),"host"),
            "getResult" if pre=>{
                let name=self.text(self.field(this,"result"))?.to_owned();
                self.enum_value(OLD_RESULT,&name)?
            }
            "getLoginResult"|"getResult"=>self.field(this,"result"),
            "getKickMessage"|"kickMessage" if args.is_empty()=>{
                let kick=self.field(this,"kick");
                let message=if kick==Null{Message::default()}else{self.message(kick)?};
                if m.name=="getKickMessage"{self.string(message.serialize_legacy('§',true,true))?}
                else if self.vm.heap.class(kick).ok()==Some(COMPONENT){kick}
                else{self.component(message)?}
            }
            "setKickMessage"|"kickMessage"=>{self.put(this,"kick",arg(args,0)?)?;Null}
            "setLoginResult"|"setResult"|"disallow"|"allow"=>{
                let name=if m.name=="allow"{"ALLOWED".to_owned()}else{self.text(arg(args,0)?)?.to_owned()};
                let result=self.enum_value(kind,&name)?;
                self.put(this,"result",result)?;
                if m.name=="disallow"{self.put(this,"kick",arg(args,1)?)?;}
                if m.name=="allow"{self.put(this,"kick",Null)?;}
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
