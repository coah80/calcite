use crate::channel::LoginAction;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::PacketChannel;

pub(in crate::api) const CONTINUATION:&str="com/velocitypowered/api/event/Continuation";
pub(in crate::api) const V_LOGIN:&str="com/velocitypowered/api/event/connection/LoginEvent";
const COMPONENT_RESULT:&str="com/velocitypowered/api/event/ResultedEvent$ComponentResult";
const V_PRE:&str="com/velocitypowered/api/event/connection/PreLoginEvent";
const V_RESULT:&str="com/velocitypowered/api/event/connection/PreLoginEvent$PreLoginComponentResult";
const V_REQUEST:&str="com/velocitypowered/api/event/player/GameProfileRequestEvent";
pub(super) const PROFILE:&str="com/velocitypowered/api/util/GameProfile";
pub(super) const PROPERTY:&str="com/velocitypowered/api/util/GameProfile$Property";
const B_PRE:&str="net/md_5/bungee/api/event/PreLoginEvent";
const B_LOGIN:&str="net/md_5/bungee/api/event/LoginEvent";
const B_PENDING:&str="net/md_5/bungee/connection/InitialHandler";
const B_PROFILE:&str="net/md_5/bungee/connection/LoginResult";
const B_PROPERTY:&str="net/md_5/bungee/protocol/Property";
const B_NAME:&str="net/md_5/bungee/connection/InitialHandler.name";
const PENDING:&str=super::players::PENDING;

pub(super) fn native(class:&str)->bool{
    matches!(class,CONTINUATION|V_LOGIN|COMPONENT_RESULT|V_PRE|V_RESULT|V_REQUEST|PROFILE|PROPERTY|B_PROFILE|B_PROPERTY|B_PRE|B_LOGIN)
}

impl Execution<'_>{
    pub(in crate::api) fn velocity_login(&mut self,event:Value,id:u128)->Result<Option<Option<crate::Message>>>{
        let player=self.proxy_sender(crate::Sender::Player(id),true)?;
        let allowed=self.named(COMPONENT_RESULT,"allowed")?;
        self.put(event,"player",player)?;
        self.put(event,"result",allowed)?;
        if !self.fire_checked(event)?{return Ok(None);}
        let reason=self.field(self.field(event,"result"),"reason");
        Ok(Some(if reason==Value::Null{None}else{Some(self.message(reason)?)}))
    }

    pub(in crate::api) fn proxy_login(&mut self,endpoint:&PacketChannel,network:Value,hello:Value)->Result<bool>{
        let name=self.field(hello,"name");
        let id=self.field(hello,"profileId");
        let inbound=self.field(network,"inbound");
        let pending=self.field(network,"bungee");
        let mut profile=Value::Null;
        let mut reason=Value::Null;
        if inbound!=Value::Null{
            let login=self.login_connection(inbound)?;
            let event=self.new_object(V_PRE)?;
            self.put(event,"connection",login)?;
            let allowed=self.named(V_RESULT,"allowed")?;
            self.put(event,"result",allowed)?;
            self.put(event,"name",name)?;
            self.fire(event)?;
            let result=self.field(event,"result");
            reason=self.field(result,"reason");
            if reason==Value::Null&&(!self.server()?.online_mode()||self.text(result).ok()==Some("forceOfflineMode")){
                let connection=self.field(network,"velocity");
                if self.vm.heap.class(self.field(connection,"session")).ok()==Some(super::channels::V_LOGIN){
                    let session=self.new_object(super::channels::V_AUTH)?;
                    self.put(session,"mcConnection",connection)?;
                    self.put(connection,"session",session)?;
                }
                let request=self.new_object(V_REQUEST)?;
                let original=self.new_object(PROFILE)?;
                self.put(original,"name",name)?;
                self.put(original,"id",id)?;
                let properties=self.list(Vec::new())?;
                self.put(original,"properties",properties)?;
                self.put(request,"profile",original)?;
                self.put(request,"original",original)?;
                self.put(request,"connection",login)?;
                self.fire(request)?;
                let replacement=self.field(request,"profile");
                if replacement!=original{profile=replacement;}
            }
        }
        if pending!=Value::Null{
            self.put(pending,B_NAME,name)?;
            self.put(pending,"id",id)?;
            self.put(pending,"online",self.server()?.online_mode().into())?;
            for class in [B_PRE,B_LOGIN]{
                let event=self.new_object(class)?;
                self.put(event,"connection",pending)?;
                self.fire(event)?;
                if self.cancelled(event){
                    reason=self.field(event,"reason");
                    if reason==Value::Null{reason=self.string("Login cancelled")?;}
                    break;
                }
                if self.field(pending,"online").truth(){break;}
            }
            let updated=self.field(pending,B_NAME);
            if !self.field(pending,"online").truth()&&(updated!=name||self.field(pending,"id")!=id){
                self.put(pending,"name",updated)?;
                profile=pending;
            }
        }
        let action=if reason!=Value::Null{LoginAction::Disconnect(self.message(reason)?.text().to_owned())}
            else if profile!=Value::Null{LoginAction::Verify{
                name:self.text(self.field(profile,"name"))?.to_owned(),
                id:self.id(self.field(profile,"id"))?,
                properties:self.profile_values(profile)?,
            }}else{return Ok(false)};
        if !endpoint.decide_login(action){return Err(Fault::invalid("login already decided"));}
        Ok(true)
    }

    pub(super) fn proxy_login_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (V_PRE|V_REQUEST|B_PRE|B_LOGIN,"getConnection")=>self.field(this,"connection"),
            (V_PRE,"getUsername")=>self.field(this,"name"),
            (V_LOGIN,"getPlayer")=>self.field(this,"player"),
            (V_LOGIN|V_PRE,"setResult")=>{self.put(this,"result",first()?)?;Null}
            (V_LOGIN|V_PRE,"getResult")=>self.field(this,"result"),
            (V_RESULT,"forceOfflineMode"|"forceOnlineMode"|"allowed")=>self.named(V_RESULT,m.name)?,
            (COMPONENT_RESULT,"allowed")=>self.named(COMPONENT_RESULT,m.name)?,
            (V_RESULT|COMPONENT_RESULT,"denied")=>{
                let result=self.new_object(m.class)?;
                self.put(result,"reason",first()?)?;
                result
            }
            (V_RESULT|COMPONENT_RESULT,"getReasonComponent")=>self.boxed("java/util/Optional",self.field(this,"reason"))?,
            (V_RESULT,"isForceOfflineMode"|"isOnlineModeAllowed")=>{
                let offline=self.text(this).ok()==Some("forceOfflineMode");
                (if m.name=="isForceOfflineMode"{offline}else{!offline&&self.field(this,"reason")==Null}).into()
            }
            (V_RESULT|COMPONENT_RESULT,"isAllowed")=>(self.field(this,"reason")==Null).into(),
            (CONTINUATION|super::CONTINUATION_TASK,"resume"|"resumeWithException")=>{
                if self.field(this,"resumed").truth(){return Err(Fault::invalid("continuation already resumed"));}
                self.put(this,"resumed",true.into())?;
                Null
            }
            (V_REQUEST,"<init>")=>{
                self.put(this,"connection",first()?)?;
                self.put(this,"original",arg(args,1)?)?;
                self.put(this,"profile",arg(args,1)?)?;
                self.put(this,"online",arg(args,2)?)?;
                Null
            }
            (V_REQUEST,"isOnlineMode")=>self.field(this,"online").truth().into(),
            (V_REQUEST,"getUsername")=>self.field(self.field(this,"original"),"name"),
            (V_REQUEST,"getOriginalProfile")=>self.field(this,"original"),
            (PROFILE,"withId"|"withName"|"withProperties")=>{
                let copy=self.copy_object(this,PROFILE)?;
                self.put(copy,&m.name[4..].to_ascii_lowercase(),first()?)?;
                copy
            }
            (V_REQUEST,"setGameProfile")=>{self.put(this,"profile",first()?)?;Null}
            (V_REQUEST,"getGameProfile")=>self.field(this,"profile"),
            (B_PENDING,"getLoginProfile")=>self.field(this,"net/md_5/bungee/connection/InitialHandler.loginProfile"),
            (B_PROFILE,"setProperties")=>{self.put(this,"properties",first()?)?;Null}
            (B_PROPERTY|B_PROFILE|PROPERTY|PROFILE,"<init>")=>{
                let keys=if matches!(m.class,PROFILE|B_PROFILE){["id","name","properties"]}else{["name","value","signature"]};
                for (key,&value) in keys.iter().zip(args){self.put(this,key,value)?;}
                Null
            }
            (PROFILE|PROPERTY|B_PROFILE|B_PROPERTY,"getName"|"getId"|"getProperties"|"getValue"|"getSignature")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (B_PRE|B_LOGIN,"isCancelled")=>self.cancelled(this).into(),
            (B_PRE|B_LOGIN,"setCancelled")=>{self.put(this,"cancelled",first()?)?;Null}
            (B_PRE|B_LOGIN,"setCancelReason")=>{self.put(this,"reason",first()?)?;Null}
            (PENDING,"setOnlineMode"|"setUniqueId")=>{self.put(this,if m.name=="setOnlineMode"{"online"}else{"id"},first()?)?;Null}
            (PENDING,"getUniqueId"|"isOnlineMode"|"getName") if self.vm.heap.class(this)?==B_PENDING=>
                self.field(this,match m.name{"getName"=>B_NAME,"isOnlineMode"=>"online",_=>"id"}),
            _=>return Ok(None)
        }))
    }
}
