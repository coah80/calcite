use super::{Channel,Handler,Execution,Member,Data,Result,Value,FUTURE};
use crate::{Plugins,Server,PacketChannel};
use std::sync::Arc;

pub(in crate::api) const ACCEPTOR:&str="net/minecraft/server/network/ServerConnectionListener";
const VERSION:&str="io/netty/util/Version";
const TOKEN:u128=u128::MAX;

pub(super) fn native(class:&str)->bool{
    matches!(class,ACCEPTOR|VERSION)
}

impl Plugins{
    pub(super) fn bound_handlers(&self)->Vec<Handler>{
        self.bindings.channels.active.get(&TOKEN).into_iter().flat_map(|listener|listener.entries.iter())
            .filter(|entry|entry.owner.is_some()&&entry.inbound).cloned().collect()
    }

    pub(super) fn accept_socket(&mut self,server:&mut dyn Server,id:u128,endpoint:&Option<Arc<PacketChannel>>)->bool{
        for handler in self.bound_handlers(){
            let Some(owner)=handler.owner else{continue;};
            let accepted=self.attempt(Some(server),owner,"channel accept",|exec|{
                let network=exec.make_channel(id,endpoint.clone())?;
                let socket=exec.field(network,"channel");
                let forwarded=exec.pipeline_forward(&handler,true,socket,Value::Null)?;
                if std::env::var_os("CALCITE_TRACE_JAR").is_some(){eprintln!("TRACE_ACCEPT {socket:?} {forwarded:?}");}
                Ok(forwarded==socket)
            });
            if accepted!=Some(true){return false;}
        }
        true
    }

    pub(super) fn untrack_connection(&mut self,id:u128){
        let Some(channel)=self.bindings.channels.active.get(&id)else{return};
        let current=self.heap.field(self.bindings.channels.acceptor,"connections");
        if let Ok(values)=self.heap.values_mut(current){values.retain(|&v|v!=channel.network);}
    }
}

impl Execution<'_>{
    pub(in crate::api) fn server_listener(&mut self)->Result<Value>{
        let listener=self.vm.bindings.channels.acceptor;
        if listener!=Value::Null{return Ok(listener);}
        let listener=self.new_object(ACCEPTOR)?;
        let server=self.named(crate::api::MINECRAFT_SERVER,"Calcite")?;
        self.put(listener,"server",server)?;
        self.put(listener,"running",(!self.vm.stopping).into())?;
        let network=self.make_channel(TOKEN,None)?;
        let future=self.allocate(FUTURE,Data::Id(TOKEN))?;
        self.complete_future(future,Value::Null)?;
        let channels=self.list(vec![future])?;
        let clients=self.vm.bindings.channels.active.values().filter(|c|c.network!=network&&c.endpoint.is_some()).map(|c|c.network).collect();
        let connections=self.list(clients)?;
        self.put(listener,"channels",channels)?;
        self.put(listener,"connections",connections)?;
        self.vm.bindings.channels.acceptor=listener;
        Ok(listener)
    }

    pub(super) fn track_connection(&mut self,id:u128,channel:&mut Channel)->Result<()>{
        if id==TOKEN{
            channel.entries.clear();
            let acceptor=self.new_object(super::SERVER_ACCEPTOR)?;
            let initializer=self.new_object(super::INITIALIZER)?;
            self.put(acceptor,"childHandler",initializer)?;
            let name="ServerBootstrap$ServerBootstrapAcceptor#0";
            let context=self.handler_context(id,acceptor,name)?;
            channel.entries.push(Handler{name:name.into(),owner:None,object:acceptor,context,inbound:true,outbound:false});
        }else if channel.endpoint.is_some(){
            self.track_network(channel.network)?;
        }
        Ok(())
    }

    pub(super) fn track_network(&mut self,network:Value)->Result<()>{
        if self.vm.bindings.channels.acceptor!=Value::Null{
            let connections=self.field(self.vm.bindings.channels.acceptor,"connections");
            self.vm.heap.append_element(connections,network)?;
        }
        Ok(())
    }

    pub(super) fn acceptor_method(&mut self,m:Member<'_>,this:Value,_args:&[Value])->Result<Option<Value>>{
        Ok(Some(match (m.class,m.name){
            (ACCEPTOR,"getConnections")=>self.field(this,"connections"),
            (ACCEPTOR,"getServer")=>self.field(this,"server"),
            (VERSION,"identify")=>self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?,
            _=>return Ok(None)
        }))
    }
}
