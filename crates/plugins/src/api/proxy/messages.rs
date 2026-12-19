use super::network::{B_LINK,V_LINK,V_KEY};
use super::players::{V_PLAYER,CONNECTION};
use crate::api::messaging::{wire,logical};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Platform,Plugins,Sender,Server};

const V_MESSAGE:&str="com/velocitypowered/api/event/connection/PluginMessageEvent";
const V_SOURCE:&str="com/velocitypowered/api/proxy/messages/ChannelMessageSource";
const V_RESULT:&str="com/velocitypowered/api/event/connection/PluginMessageEvent$ForwardResult";
const PING:&str="com/velocitypowered/api/event/proxy/ProxyPingEvent";
const GENERIC:&str="com/velocitypowered/api/event/ResultedEvent$GenericResult";
const RESULTED:&str="com/velocitypowered/api/event/ResultedEvent";
const RESULT:&str="com/velocitypowered/api/event/ResultedEvent$Result";
const B_MESSAGE:&str="net/md_5/bungee/api/event/PluginMessageEvent";
const CANCELLABLE:&str="net/md_5/bungee/api/plugin/Cancellable";

pub(super) fn native(class:&str)->bool{
    matches!(class,GENERIC|V_MESSAGE|V_SOURCE|V_RESULT|RESULTED|RESULT|B_MESSAGE|CANCELLABLE)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(V_PLAYER|V_LINK,V_SOURCE)|(V_MESSAGE|PING,RESULTED)|(V_RESULT|GENERIC,RESULT)|(B_MESSAGE,CANCELLABLE)|(B_LINK,CONNECTION))
}

impl Plugins{
    pub(in crate::api) fn forward_client_message(&mut self,server:&mut dyn Server,id:u128,name:&str,bytes:&[u8])->bool{
        self.sponge_payload(server,id,name,bytes);
        let router=self.bindings.messaging.proxy.iter().find(|(_,key)|key==name);
        let Some(&(owner,_))=router else{return name!="BungeeCord"};
        self.attempt(Some(server),owner,"client plugin message",|exec|{
            exec.route_plugin_message(id,name,bytes,true)
        }).unwrap_or(false)&&name!="BungeeCord"
    }
}

impl Execution<'_>{
    fn forwarding_result(&mut self,forward:bool)->Result<Value>{
        self.named(V_RESULT,if forward{"forward"}else{"handled"})
    }

    pub(in crate::api) fn route_plugin_message(&mut self,id:u128,name:&str,bytes:&[u8],from_client:bool)->Result<bool>{
        for (platform,class,link) in [(Platform::Velocity,V_MESSAGE,V_LINK),(Platform::Waterfall,B_MESSAGE,B_LINK)]{
            if !self.vm.listens(class)||!self.vm.bindings.messaging.proxy.iter().any(|(owner,registered)|
                registered==name&&self.vm.plugins[*owner].info.platform==platform){continue;}
            let event=self.new_object(class)?;
            let velocity=platform==Platform::Velocity;
            let player=self.proxy_sender(Sender::Player(id),velocity)?;
            let backend=self.proxy_link(player,link)?;
            let (source,target)=if from_client{(player,backend)}else{(backend,player)};
            let channel=if velocity{
                let result=self.forwarding_result(true)?;
                self.put(event,"result",result)?;
                self.named(V_KEY,wire(name))?
            }else{self.string(logical(name))?};
            let data=self.allocate("[B",Data::Bytes(bytes.to_vec()))?;
            self.put(event,"source",source)?;
            self.put(event,"target",target)?;
            self.put(event,"channel",channel)?;
            self.put(event,"data",data)?;
            if !self.fire_checked(event)?||self.cancelled(event){return Ok(false);}
            if velocity&&self.text(self.field(event,"result"))?!="forward"{return Ok(false);}
        }
        Ok(true)
    }

    pub(super) fn proxy_message_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let value=match (m.class,m.name){
            (GENERIC,"allowed"|"denied")=>self.named(GENERIC,m.name)?,
            (GENERIC|RESULT,"isAllowed") if self.vm.heap.class(this)?==GENERIC=>(self.text(this)?=="allowed").into(),
            (PING|RESULTED,"getResult") if self.vm.heap.class(this)?==PING=>{
                self.named(GENERIC,if self.cancelled(this){"denied"}else{"allowed"})?
            }
            (PING|RESULTED,"setResult") if self.vm.heap.class(this)?==PING=>{
                let result=arg(args,0)?;
                if self.vm.heap.class(result)?!=GENERIC{return Err(Fault::invalid("invalid ping result"));}
                self.put(this,"cancelled",(self.text(result)?=="denied").into())?;
                Null
            }
            (V_RESULT,"handled"|"forward")=>self.forwarding_result(m.name=="forward")?,
            (V_RESULT|RESULT,"isAllowed") if self.vm.heap.class(this)?==V_RESULT=>(self.text(this)?=="forward").into(),
            (V_MESSAGE|RESULTED,"getResult") if self.vm.heap.class(this)?==V_MESSAGE=>self.field(this,"result"),
            (V_MESSAGE|RESULTED,"setResult") if self.vm.heap.class(this)?==V_MESSAGE=>{
                let result=arg(args,0)?;
                if self.vm.heap.class(result)?!=V_RESULT{return Err(Fault::invalid("invalid plugin message result"));}
                self.put(this,"result",result)?;
                Null
            }
            (B_MESSAGE|CANCELLABLE,"isCancelled")=>self.cancelled(this).into(),
            (B_MESSAGE|CANCELLABLE,"setCancelled")=>{self.put(this,"cancelled",arg(args,0)?)?;Null}
            (B_MESSAGE,"getSender")|(V_MESSAGE,"getSource")=>self.field(this,"source"),
            (B_MESSAGE,"getReceiver")|(V_MESSAGE,"getTarget")=>self.field(this,"target"),
            (B_MESSAGE,"getTag")|(V_MESSAGE,"getIdentifier")=>self.field(this,"channel"),
            (B_MESSAGE|V_MESSAGE,"getData")=>self.field(this,"data"),
            (V_MESSAGE,"dataAsInputStream"|"dataAsDataStream")=>{
                let bytes=self.bytes(self.field(this,"data"))?.to_vec();
                if m.name=="dataAsInputStream"{self.stream("java/io/ByteArrayInputStream",bytes)?}else{self.data_input(bytes)?}
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
