use super::{Execution,Fault,Member,Result,Value,Data,arg};
use crate::{Plugins,Server,PacketChannel};
use std::sync::Arc;

const HOLDER:&str="io/papermc/paper/network/ChannelInitializeListenerHolder";
const LISTENER:&str="io/papermc/paper/network/ChannelInitializeListener";

pub(super) fn native(name:&str)->bool{
    matches!(name,HOLDER|LISTENER)
}

#[derive(Clone,Copy)]
pub(super) struct Listener{
    pub owner:usize,
    pub key:Value,
    pub handler:Value,
}

impl Plugins{
    pub fn has_channel_listeners(&self)->bool{
        !self.bindings.channels.listeners.is_empty()||!self.bound_handlers().is_empty()
    }

    pub fn attach_channel(&mut self,id:u128,endpoint:Arc<PacketChannel>){
        self.bindings.channels.players.insert(id,endpoint);
    }

    pub fn open_channel(&mut self,server:&mut dyn Server,endpoint:Arc<PacketChannel>)->bool{
        let token=endpoint.token;
        self.start_channel(server,token,Some(endpoint))
    }

    pub(in crate::api) fn initialize_channel(&mut self,server:&mut dyn Server,id:u128)->bool{
        let token=self.bindings.channels.token(id);
        if self.bindings.channels.active.contains_key(&token){return true;}
        self.start_channel(server,token,self.bindings.channels.players.get(&id).cloned())
    }

    fn start_channel(&mut self,server:&mut dyn Server,id:u128,endpoint:Option<Arc<PacketChannel>>)->bool{
        if !self.accept_socket(server,id,&endpoint){return false;}
        for listener in self.bindings.channels.listeners.clone(){
            if self.attempt(Some(server),listener.owner,"channel initialization",|exec|{
                let network=exec.make_channel(id,endpoint.clone())?;
                let socket=exec.field(network,"channel");
                exec.notify_initializer(listener,socket)
            }).is_none(){return false;}
        }
        self.channel_event(server,id,"channelRegistered")&&self.channel_event(server,id,"channelActive")
    }
}

impl Execution<'_>{
    pub(in crate::api) fn proxy_initializer(&mut self,key:Value,handler:Value)->Result<()>{
        let listeners=&mut self.vm.bindings.channels.listeners;
        listeners.retain(|entry|entry.key!=key);
        listeners.push(Listener{owner:self.principal,key,handler});
        Ok(())
    }

    pub(super) fn notify_initializer(&mut self,listener:Listener,socket:Value)->Result<Value>{
        if self.vm.heap.class(listener.key)?=="java/lang/String"{
            return self.initialize_proxy_socket(listener.handler,socket);
        }
        self.invoke(Member::new(LISTENER,"afterInitChannel","(Lio/netty/channel/Channel;)V"),Some(listener.handler),&[socket],false)
    }

    pub(super) fn initialize_listener_api(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        if m.class!=HOLDER{return Ok(None);}
        if m.name=="getListeners"{
            let entries=self.vm.bindings.channels.listeners.iter().map(|l|(l.key,l.handler)).collect();
            return self.allocate("java/util/LinkedHashMap",Data::Map(entries)).map(Some)
        }
        let key=arg(args,0)?;
        let name=self.text(key)?;
        let i=self.vm.bindings.channels.listeners.iter().position(|l|self.text(l.key).ok()==Some(name));
        let listeners=&mut self.vm.bindings.channels.listeners;
        Ok(Some(match m.name{
            "addListener"=>{
                let handler=arg(args,1)?;
                if i.is_some(){return Err(Fault::new("java/lang/IllegalArgumentException","duplicate channel listener key"));}
                if handler==Value::Null{return Err(Fault::null());}
                if listeners.len()>=256{return Err(Fault::invalid("too many channel listeners"));}
                listeners.push(Listener{owner:self.principal,key,handler});
                Value::Null
            }
            "hasListener"=>i.is_some().into(),
            "getListener"=>i.map_or(Value::Null,|i|listeners[i].handler),
            "removeListener"=>i.map_or(Value::Null,|i|listeners.remove(i).handler),
            _=>return Ok(None)
        }))
    }
}
