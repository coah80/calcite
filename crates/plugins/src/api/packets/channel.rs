mod child;
mod tcp;
mod flow;
mod local;
mod initialize;
mod datagram;
mod bootstrap;
pub(in crate::api) use bootstrap::SERVER_ACCEPTOR;
mod login;
pub(in crate::api) use login::{HELLO, INTENTION, LISTENER};
mod accept;
pub(in crate::api) use accept::ACCEPTOR;
mod codecs;
mod wire;
mod attributes;
mod future;
use std::sync::Arc;
use crate::PacketChannel;

use std::collections::HashMap;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Message, Sender};

pub(in crate::api) const COMMON:&str="net/minecraft/server/network/ServerCommonPacketListenerImpl";
pub(in crate::api) const NETWORK:&str="net/minecraft/network/Connection";
const EVENT_LOOP:&str="io/netty/channel/EventLoop";
const EXECUTOR:&str="io/netty/util/concurrent/EventExecutor";
const INITIALIZER:&str="io/netty/channel/ChannelInitializer";
const CHANNEL:&str="io/netty/channel/Channel";
const CHANNEL_ID:&str="io/netty/channel/ChannelId";
const PIPELINE:&str="io/netty/channel/ChannelPipeline";
const HANDLER:&str="io/netty/channel/ChannelHandler";
const CONTEXT:&str="io/netty/channel/ChannelHandlerContext";
const DUPLEX:&str="io/netty/channel/ChannelDuplexHandler";
const INBOUND:&str="io/netty/channel/ChannelInboundHandler";
const OUTBOUND:&str="io/netty/channel/ChannelOutboundHandler";
const SIMPLE:&str="io/netty/channel/SimpleChannelInboundHandler";
const IN_ADAPTER:&str="io/netty/channel/ChannelInboundHandlerAdapter";
const OUT_ADAPTER:&str="io/netty/channel/ChannelOutboundHandlerAdapter";
const ADAPTER:&str="io/netty/channel/ChannelHandlerAdapter";
const PROMISE:&str="io/netty/channel/ChannelPromise";
const FUTURE:&str="io/netty/channel/ChannelFuture";
const TERMINAL:&str="packet_handler";
const MAX_HANDLERS:usize=64;
const WRITE:&str="(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Lio/netty/channel/ChannelPromise;)V";

pub(super) fn native(name:&str)->bool{
    child::native(name)||datagram::native(name)||bootstrap::native(name)||login::native(name)||accept::native(name)||attributes::native(name)||future::native(name)||initialize::native(name)||codecs::native(name)||codecs::exception(name)||matches!(name,flow::FLOW|flow::FLUSH|flow::READ|flow::WRITE|EVENT_LOOP|EXECUTOR|INITIALIZER|NETWORK|COMMON|CHANNEL|CHANNEL_ID|PIPELINE|HANDLER|CONTEXT|DUPLEX|INBOUND|OUTBOUND|ADAPTER|
        SIMPLE|IN_ADAPTER|OUT_ADAPTER|PROMISE|FUTURE)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    if login::assignable(class,target)||class==child::SERVER&&matches!(target,child::ABSTRACT|CHANNEL|"io/netty/channel/ServerChannel")||class==child::ABSTRACT&&target==CHANNEL||datagram::assignable(class,target)||bootstrap::assignable(class,target)||codecs::assignable(class,target){return true;}
    match target{
        EXECUTOR|"java/util/concurrent/Executor"|"java/util/concurrent/ExecutorService"|"java/util/concurrent/ScheduledExecutorService" if class==EVENT_LOOP=>true,
        DUPLEX|IN_ADAPTER|ADAPTER|HANDLER|INBOUND|OUTBOUND if class==flow::FLUSH=>true,
        IN_ADAPTER|ADAPTER|HANDLER|INBOUND if matches!(class,flow::READ|flow::FLOW)=>true,
        OUT_ADAPTER|ADAPTER|HANDLER|OUTBOUND if matches!(class,flow::WRITE|flow::FLOW)=>true,
        DUPLEX|IN_ADAPTER|ADAPTER|HANDLER|INBOUND|OUTBOUND if class==flow::FLUSH=>true,
        IN_ADAPTER|ADAPTER|HANDLER|INBOUND if matches!(class,INITIALIZER|SIMPLE)=>true,
        HANDLER=>matches!(class,NETWORK|INBOUND|OUTBOUND|ADAPTER|IN_ADAPTER|OUT_ADAPTER|DUPLEX),
        INBOUND=>matches!(class,NETWORK|IN_ADAPTER|DUPLEX),
        OUTBOUND=>matches!(class,OUT_ADAPTER|DUPLEX),
        IN_ADAPTER=>class==DUPLEX,
        ADAPTER=>matches!(class,IN_ADAPTER|OUT_ADAPTER|DUPLEX),
        FUTURE|future::GENERIC_PROMISE=>class==PROMISE,
        "io/netty/util/concurrent/Future"|"java/util/concurrent/Future"=>matches!(class,FUTURE|PROMISE|future::SCHEDULED),
        "java/util/concurrent/ScheduledFuture"|"java/util/concurrent/Delayed"=>class==future::SCHEDULED,
        _=>false
    }
}

#[derive(Clone)]
struct Handler{
    name:String,
    owner:Option<usize>,
    object:Value,
    context:Value,
    inbound:bool,
    outbound:bool,
}

struct Channel{
    network:Value,
    socket:Value,
    pipeline:Value,
    entries:Vec<Handler>,
    endpoint:Option<Arc<PacketChannel>>,
    close_future:Value,
    transport:Option<datagram::Transport>,
}

impl Channel{
    fn wire_entries(&self,inbound:bool)->impl Iterator<Item=&Handler>{
        let boundary=if inbound{"decoder"}else{"encoder"};
        self.entries.iter().take_while(move |e|e.name!=boundary).filter(move |e|
            e.owner.is_some()&&if inbound{e.inbound}else{e.outbound})
    }

    fn decoded_entries(&self)->impl Iterator<Item=&Handler>{
        let start=self.entries.iter().position(|e|e.name=="decoder").map_or(self.entries.len(),|i|i+1);
        self.entries[start..].iter().take_while(|e|e.name!=TERMINAL).filter(|e|e.owner.is_some()&&e.inbound)
    }

    fn packet_entries(&self)->impl DoubleEndedIterator<Item=&Handler>{
        let start=self.entries.iter().position(|e|e.name=="encoder").map_or(0,|i|i+1);
        self.entries[start..].iter().filter(|e|e.owner.is_some()&&e.outbound)
    }

    fn observe(&self){
        if let Some(endpoint)=&self.endpoint{
            endpoint.observe(self.wire_entries(true).next().is_some()||self.decoded_entries().next().is_some(),self.wire_entries(false).next().is_some());
        }
    }
}

#[derive(Default)]
pub(in crate::api) struct Channels{
    active:HashMap<u128,Channel>,
    acceptor:Value,
    listeners:Vec<initialize::Listener>,
    players:HashMap<u128,Arc<PacketChannel>>,
}

impl Channels{
    pub(in crate::api) fn disconnect(&mut self,id:u128){
        if self.players.remove(&id).is_none(){self.active.remove(&id);}
    }

    pub(in crate::api) fn remove(&mut self,owner:usize){
        self.active.retain(|_,channel|channel.transport.as_ref().is_none_or(|t|t.owner!=owner));
        self.listeners.retain(|listener|listener.owner!=owner);
        for channel in self.active.values_mut(){
            channel.entries.retain(|entry|entry.owner!=Some(owner));
            channel.observe();
        }
    }

    pub(in crate::api) fn roots(&self,roots:&mut Vec<Value>){
        roots.push(self.acceptor);
        roots.extend(self.listeners.iter().flat_map(|l|[l.key,l.handler]));
        for channel in self.active.values(){
            if let Some(tcp)=channel.transport.as_ref().and_then(|t|t.stream.as_ref()){roots.extend(tcp.roots());}
            roots.extend([channel.network,channel.socket,channel.pipeline,channel.close_future]);
            roots.extend(channel.entries.iter().flat_map(|item|[item.object,item.context]));
        }
    }

    fn handlers(&self, id: u128) -> &[Handler] {
        self.active.get(&id).map_or(&[], |channel| channel.entries.as_slice())
    }

    fn channel(&self,uuid:u128)->Result<&Channel>{
        self.active.get(&uuid).ok_or_else(closed)
    }

    fn token(&self,uuid:u128)->u128{
        self.players.get(&uuid).map_or(uuid,|endpoint|endpoint.token)
    }

    fn has_handlers(&self,uuid:u128)->bool{
        self.active.get(&self.token(uuid)).is_some_and(|c|c.packet_entries().next().is_some())
    }
}

const CLOSED:&str="java/nio/channels/ClosedChannelException";

fn closed()->Fault{
    Fault::new(CLOSED,"channel closed")
}

fn missing()->Fault{
    Fault::new("java/util/NoSuchElementException","unknown packet handler")
}

impl Execution<'_>{
    pub(in crate::api) fn network_connection(&mut self,uuid:u128)->Result<Value>{
        let endpoint=self.vm.bindings.channels.players.get(&uuid).cloned();
        let token=self.vm.bindings.channels.token(uuid);
        self.make_channel(token,endpoint)
    }

    fn in_channel_loop<T>(&mut self,origin:Value,run:impl FnOnce(&mut Self)->Result<T>)->Result<T>{
        let socket=self.id(origin).ok().and_then(|id|self.vm.bindings.channels.active.get(&id)).map(|c|c.socket);
        let previous=self.channel_loop;
        if let Some(socket)=socket{
            let group=self.field(socket,"group");
            let executor=self.field(group,"loop");
            self.channel_loop=if executor==Value::Null{self.field(socket,"eventLoop")}else{executor};
        }
        let value=run(self);
        self.channel_loop=previous;
        value
    }

    fn outbound_write(&mut self,origin:Value,packet:Value,promise:Value)->Result<Value>{
        let id=self.id(origin)?;
        let channel=self.vm.bindings.channels.active.get(&id);
        let socket=channel.map(|ch|ch.socket).unwrap_or_else(||{
            let stored=self.field(origin,"channel");
            if stored==Value::Null{origin}else{stored}
        });
        let open=channel.is_some_and(|ch|ch.endpoint.as_ref().is_none_or(|e|!e.closed()));
        let immediate=channel.is_some_and(|ch|ch.transport.is_some())&&self.field(origin,"writeQueue")==Value::Null;
        let future=if promise==Value::Null{
            let future=self.allocate(PROMISE,Data::Id(id))?;
            self.put(future,"channel",socket)?;
            future
        }else{promise};
        if immediate&&self.stream_connection(id).is_some(){
            let executor=self.field(self.field(socket,"group"),"loop");
            if executor!=Value::Null&&self.channel_loop!=executor&&self.active_worker().is_some_and(|task|self.field(task,"pool")!=executor){
                while self.step_pool(0,Some(executor))?{}
            }
            let result=self.forward_stream(origin,packet,future);
            if let Err(error)=result{
                let cause=self.exception_object(error)?;
                self.complete_future(future,cause)?;
            }
            return Ok(future)
        }
        let failure=if !open{
            self.release_packet(packet)?;
            self.exception_object(closed())?
        }else{
            match self.forward_message(origin,false,packet){
                Ok(())=>Value::Null,
                Err(err) if err.class==CLOSED=>self.exception_object(err)?,
                Err(err)=>return Err(err)
            }
        };
        if promise==Value::Null||immediate||failure!=Value::Null{self.complete_future(future,failure)?;}
        Ok(future)
    }

    fn channel_close_future(&mut self,id:u128,socket:Value,pipeline:Value)->Result<Value>{
        let future=self.allocate(FUTURE,Data::Id(id))?;
        self.put(future,"channel",socket)?;
        if self.field(socket,"pipeline")==Value::Null{
            self.put(socket,"closeFuture",future)?;
            self.put(socket,"pipeline",pipeline)?;
        }
        self.put(pipeline,"channel",socket)?;
        Ok(future)
    }

    fn make_channel(&mut self,uuid:u128,endpoint:Option<Arc<PacketChannel>>)->Result<Value>{
        if let Some(channel)=self.vm.bindings.channels.active.get(&uuid){return Ok(channel.network);}
        let network=self.allocate(NETWORK,Data::Id(uuid))?;
        let socket=self.allocate(CHANNEL,Data::Id(uuid))?;
        let pipeline=self.allocate(PIPELINE,Data::Id(uuid))?;
        self.put(network,"channel",socket)?;
        let entries=self.connection_handlers(uuid,network)?;
        let close_future=self.channel_close_future(uuid,socket,pipeline)?;
        let mut channel=Channel{network,socket,pipeline,entries,endpoint,close_future,transport:None};
        self.track_connection(uuid,&mut channel)?;
        channel.observe();
        self.vm.bindings.channels.active.insert(uuid,channel);
        Ok(network)
    }

    fn connection_handlers(&mut self,uuid:u128,network:Value)->Result<Vec<Handler>>{
        let mut entries=Vec::new();
        for (name,object) in [
            ("splitter",self.new_object("net/minecraft/network/Varint21FrameDecoder")?),
            ("FlowControlHandler#0",self.new_object("io/netty/handler/flow/FlowControlHandler")?),
            ("decoder",self.new_object("net/minecraft/network/PacketDecoder")?),
            ("prepender",self.new_object("net/minecraft/network/Varint21LengthFieldPrepender")?),
            ("encoder",self.new_object("net/minecraft/network/PacketEncoder")?),(TERMINAL,network)]{
            let context=self.handler_context(uuid,object,name)?;
            entries.push(Handler{name:name.into(),owner:None,object,context,inbound:false,outbound:false});
        }
        Ok(entries)
    }

    fn initialize_connection(&mut self, socket: Value) -> Result<()> {
        let id=self.id(socket)?;
        if self.vm.bindings.channels.channel(id)?.entries.iter().any(|e|e.name==TERMINAL){
            return Err(Fault::new("java/lang/IllegalArgumentException","connection pipeline already initialized"));
        }
        let network=self.allocate(NETWORK,Data::Id(id))?;
        self.put(network,"channel",socket)?;
        let entries=self.connection_handlers(id,network)?;
        let channel=self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?;
        channel.network=network;
        channel.entries.extend(entries);
        self.accept_local_child(id,socket,network)
    }

    pub(in crate::api) fn attach_proxy_pipeline(&mut self,socket:Value,velocity:bool)->Result<()>{
        let id=self.id(socket)?;
        if self.vm.bindings.channels.channel(id)?.network==Value::Null{
            self.initialize_connection(socket)?;
        }
        let network=self.vm.bindings.channels.channel(id)?.network;
        let (name,object)=self.proxy_pipeline_handler(socket,network,velocity)?;
        let context=self.handler_context(id,object,name)?;
        let channel=self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?;
        let index=channel.entries.iter().position(|e|e.name==TERMINAL).ok_or_else(missing)?;
        channel.entries.insert(index,Handler{name:name.into(),owner:Some(self.principal),object,context,inbound:true,outbound:false});
        channel.observe();
        Ok(())
    }

    fn handler_context(&mut self,id:u128,handler:Value,name:&str)->Result<Value>{
        let ctx=self.allocate(CONTEXT,Data::Id(id))?;
        if let Some(channel)=self.vm.bindings.channels.active.get(&id){self.put(ctx,"channel",self.field(channel.pipeline,"channel"))?;}
        let key=self.string(name)?;
        self.put(ctx,"name",key)?;
        self.put(ctx,"handler",handler)?;
        Ok(ctx)
    }

    fn handler_at(&mut self,id:u128,key:Value)->Result<Option<usize>>{
        let entries=self.vm.bindings.channels.handlers(id);
        if self.vm.heap.class(key)?=="java/lang/Class"{
            let class=self.text(key)?.to_owned();
            let objects=entries.iter().map(|entry|entry.object).collect::<Vec<_>>();
            for (i,object) in objects.into_iter().enumerate(){
                if self.is_instance(object,&class)?{return Ok(Some(i));}
            }
            return Ok(None);
        }
        Ok(if self.vm.heap.class(key)?=="java/lang/String"{
            let name=match self.text(key)?{
                "minecraft-decoder"|"packet-decoder"=>"decoder",
                "minecraft-encoder"|"packet-encoder"=>"encoder",
                name=>name
            };
            entries.iter().position(|entry|entry.name==name)
        }else{entries.iter().position(|entry|entry.object==key)})
    }

    fn pipeline_user_event(&mut self,origin:Value,event:Value)->Result<()>{
        let channel=self.vm.bindings.channels.channel(self.id(origin)?)?;
        let start=channel.entries.iter().position(|entry|entry.context==origin).map_or(0,|n|n+1);
        let entries=channel.entries[start..].to_vec();
        let pipeline=channel.pipeline;
        for entry in entries.iter().filter(|entry|entry.inbound){
            if self.override_call(entry.object,"userEventTriggered","(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;)V",&[entry.context,event])?.is_some(){return Ok(());}
        }
        if self.override_call(pipeline,"onUnhandledInboundUserEventTriggered","(Ljava/lang/Object;)V",&[event])?.is_none(){
            self.release_packet(event)?;
        }
        Ok(())
    }

    fn handler_event(&mut self,entry:&Handler,event:&str)->Result<()>{
        if matches!(event,"channelRegistered"|"handlerAdded")&&self.is_instance(entry.object,INITIALIZER)?{
            let socket=self.field(entry.context,"channel");
            if self.field(socket,"registered").truth(){
                let id=self.id(entry.context)?;
                if let Some(channel)=self.vm.bindings.channels.active.get_mut(&id)
                    &&let Some(index)=channel.entries.iter().position(|e|e.context==entry.context){
                    channel.entries.remove(index);
                    self.as_plugin(entry.owner.unwrap_or(self.principal),|exec|exec.virtual_call(entry.object,"initChannel","(Lio/netty/channel/Channel;)V",&[socket]))?;
                    self.handler_event(entry,"handlerRemoved")?;
                }
                return Ok(());
            }
        }
        self.finish_flush_batch(entry,event)?;
        if matches!(event,"channelActive"|"handlerAdded"){self.reset_read_timer(entry)?;}
        if matches!(event,"channelInactive"|"handlerRemoved")&&self.field(entry.object,"releaseMessages").truth(){
            let queue=self.field(entry.object,"backlog");
            if queue!=Value::Null{
                for packet in std::mem::take(self.vm.heap.values_mut(queue)?){self.release_packet(packet)?;}
            }
        }
        if let Some(owner)=entry.owner{
            self.as_plugin(owner,|exec|exec.override_call(entry.object,event,"(Lio/netty/channel/ChannelHandlerContext;)V",&[entry.context]))?;
        }
        Ok(())
    }

    fn pipeline_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let id=self.id(this)?;
        let first=||arg(args,0);
        let result=match m.name{
            "names"=>{
                let entries=self.vm.bindings.channels.handlers(id).iter().map(|e|self.field(e.context,"name")).collect();
                self.list(entries)?
            }
            "addFirst"|"addLast" if m.arguments().last()==Some("[Lio/netty/channel/ChannelHandler;")=>{
                let array=args.last().copied().ok_or_else(Fault::null)?;
                let mut handlers=self.vm.heap.values(array)?.iter().copied().take_while(|&v|v!=Null).collect::<Vec<_>>();
                if m.name=="addFirst"{handlers.reverse();}
                for handler in handlers{
                    let method=Member::new(PIPELINE,m.name,"(Ljava/lang/String;Lio/netty/channel/ChannelHandler;)Lio/netty/channel/ChannelPipeline;");
                    self.pipeline_method(method,this,&[Null,handler])?;
                }
                this
            }
            "addFirst"|"addLast"|"addBefore"|"addAfter"|"replace"=>{
                let channel=self.vm.bindings.channels.channel(id)?;
                let relative=matches!(m.name,"addBefore"|"addAfter"|"replace");
                let start=args.len().checked_sub(if relative{3}else{2}).ok_or_else(||Fault::missing(&m))?;
                let name=arg(args,start+usize::from(relative))?;
                let object=*args.last().ok_or_else(Fault::null)?;
                let class=self.vm.heap.class(object)?;
                let name=if name==Null{
                    let base=class.rsplit('/').next().unwrap_or(class);
                    (0..=MAX_HANDLERS).map(|i|format!("{base}#{i}")).find(|n|!channel.entries.iter().any(|e|e.name==*n))
                        .ok_or_else(||Fault::invalid("too many packet handlers"))?
                }else{self.text(name)?.to_owned()};
                let replace=m.name=="replace";
                let len=channel.entries.len();
                let index=if relative{
                    self.handler_at(id,args[start])?.ok_or_else(missing)?+usize::from(m.name=="addAfter")
                }else if m.name=="addFirst"{
                    usize::from(channel.entries.first().is_some_and(|entry|self.vm.heap.class(entry.object).ok()==Some(SERVER_ACCEPTOR)))
                }else{len};
                let entries=&self.vm.bindings.channels.channel(id)?.entries;
                if name.len()>512||len>=MAX_HANDLERS&&!replace||entries.iter().enumerate().any(|(i,e)|e.name==name&&!(replace&&i==index)){
                    return Err(Fault::new("java/lang/IllegalArgumentException","duplicate or invalid channel handler"));
                }
                if replace&&entries[index].owner.is_none(){return Err(Fault::new("java/lang/UnsupportedOperationException",TERMINAL));}
                let context=self.handler_context(id,object,&name)?;
                let inbound=self.is_instance(object,INBOUND)?;
                let outbound=self.is_instance(object,OUTBOUND)?;
                let entry=Handler{name,owner:Some(self.principal),object,context,inbound,outbound};
                let entries=&mut self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?.entries;
                let previous=if replace{Some(entries.remove(index))}else{None};
                entries.insert(index,entry.clone());
                if let Err(err)=self.handler_event(&entry,"handlerAdded"){
                    if let Some(channel)=self.vm.bindings.channels.active.get_mut(&id){
                        channel.entries.retain(|e|e.context!=context);
                        if let Some(old)=previous{channel.entries.insert(index.min(channel.entries.len()),old);}
                    }
                    return Err(err);
                }
                self.vm.bindings.channels.channel(id)?.observe();
                if let Some(old)=previous{
                    self.handler_event(&old,"handlerRemoved")?;
                    if m.result()=="Lio/netty/channel/ChannelPipeline;"{this}else{old.object}
                }else{this}
            }
            "first"|"last"|"firstContext"|"lastContext"|"get"|"context"|"remove"|"removeFirst"|"removeLast"=>{
                let count=self.vm.bindings.channels.handlers(id).len();
                let index=match m.name{
                    "first"|"firstContext"|"removeFirst"=>(count>0).then_some(0),
                    "last"|"lastContext"|"removeLast"=>count.checked_sub(1),
                    _=>self.handler_at(id,first()?)?,
                };
                let remove=m.name.starts_with("remove");
                let Some(index)=index else{return if remove{Err(missing())}else{Ok(Some(Null))};};
                let entry=self.vm.bindings.channels.channel(id)?.entries.get(index).ok_or_else(missing)?.clone();
                if remove{
                    if entry.owner.is_none(){return Err(Fault::new("java/lang/UnsupportedOperationException",TERMINAL));}
                    self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?.entries.remove(index);
                    self.vm.bindings.channels.channel(id)?.observe();
                    self.handler_event(&entry,"handlerRemoved")?;
                    if m.result()=="Lio/netty/channel/ChannelPipeline;"{this}else{entry.object}
                }else if matches!(m.name,"context"|"lastContext"|"firstContext"){entry.context}else{entry.object}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(super) fn channel_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if matches!(m.class,flow::READ|flow::WRITE|flow::FLOW|flow::FLUSH){return self.flow_method(m,this,args);}
        if child::native(m.class)&&let Some(value)=self.child_method(m,this,args)?{return Ok(Some(value));}
        if datagram::native(m.class)&&let Some(value)=self.datagram_method(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.bootstrap_method(m,this,args)?{return Ok(Some(value));}
        let m=match m.class{
            bootstrap::GLOBAL=>Member::new(EXECUTOR,m.name,m.descriptor),
            SIMPLE if !matches!(m.name,"<init>"|"acceptInboundMessage"|"channelRead")=>Member::new(IN_ADAPTER,m.name,m.descriptor),
            datagram::DEFAULT_PIPELINE=>Member::new(PIPELINE,m.name,m.descriptor),
            child::ABSTRACT|child::SERVER|tcp::NIO|tcp::SOCKET|"io/netty/channel/socket/DuplexChannel"|datagram::DATAGRAM|datagram::NIO|bootstrap::LOCAL_SERVER|local::CHANNEL=>Member::new(CHANNEL,m.name,m.descriptor),
            _=>m
        };
        if login::native(m.class){return self.login_packet_api(m,this,args);}
        if accept::native(m.class){return self.acceptor_method(m,this,args);}
        if attributes::native(m.class)||matches!(m.class,CHANNEL|CONTEXT)&&matches!(m.name,"hasAttr"|"attr"){
            return self.netty_attribute(m,this,args);
        }
        if future::native(m.class)&&let Some(value)=self.future_method(m,this,args)?{return Ok(Some(value));}
        if initialize::native(m.class){return self.initialize_listener_api(m,args);}
        if matches!(m.name,"channelRead"|"write")&&matches!(m.class,INBOUND|OUTBOUND|codecs::BYTES_IN|codecs::BYTES_OUT|codecs::MESSAGE_IN|codecs::MESSAGE_OUT|codecs::BOTH|codecs::BYTE_CODEC){
            let inbound=m.name=="channelRead";
            if self.is_instance(this,if inbound{codecs::BYTES_IN}else{codecs::BYTES_OUT})?||
                self.is_instance(this,if inbound{codecs::MESSAGE_IN}else{codecs::MESSAGE_OUT})?||self.is_instance(this,codecs::BOTH)?||self.is_instance(this,codecs::BYTE_CODEC)?{
                self.direct_codec(this,first()?,arg(args,1)?,inbound)?;
                return Ok(Some(Null));
            }
        }
        if codecs::native(m.class){return self.channel_codec_api(m,this,args);}
        let class=self.vm.heap.class(this).unwrap_or_default();
        let value=match (m.class,m.name){
            (SIMPLE,"<init>")=>{
                let matcher=match args.first(){
                    Some(&class) if self.vm.heap.class(class).ok()==Some("java/lang/Class")=>class,
                    _=>self.netty_parameter(this,SIMPLE,"I")?
                };
                self.put(this,"matcher",matcher)?;
                let auto_release=!matches!(args.last(),Some(Value::Int(0)));
                self.put(this,"autoRelease",auto_release.into())?;
                Null
            }
            (SIMPLE,"acceptInboundMessage")=>{
                let class=self.text(self.field(this,"matcher"))?.to_owned();
                self.is_instance(first()?,&class)?.into()
            }
            (SIMPLE,"channelRead")=>{
                let packet=arg(args,1)?;
                if self.virtual_call(this,"acceptInboundMessage","(Ljava/lang/Object;)Z",&[packet])?.truth(){
                    let result=self.virtual_call(this,"channelRead0","(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;)V",args);
                    if self.field(this,"autoRelease").truth(){self.release_packet(packet)?;}
                    result?;
                }else{self.forward_message(first()?,true,packet)?;}
                Null
            }
            (DUPLEX|IN_ADAPTER|OUT_ADAPTER|ADAPTER,"channelActive"|"channelInactive"|"channelRegistered"|"channelUnregistered"|"channelReadComplete")=>Null,
            (DUPLEX|OUT_ADAPTER,"flush")=>{self.flush_channel(first()?)?;Null},
            (PIPELINE,"fireChannelRegistered"|"fireChannelUnregistered"|"fireChannelActive"|"fireChannelInactive"|"fireChannelReadComplete")=>{
                let id=self.id(this)?;
                if self.vm.bindings.channels.active.get(&id).is_some_and(|ch|ch.transport.is_some()){
                    self.transport_event(id,&format!("channel{}",&m.name[11..]))?;
                }
                this
            }
            (CONTEXT|PIPELINE,"fireUserEventTriggered")=>{
                self.pipeline_user_event(this,first()?)?;
                this
            }
            (IN_ADAPTER|DUPLEX,"userEventTriggered")=>{
                self.pipeline_user_event(first()?,arg(args,1)?)?;
                Null
            }
            (CHANNEL|PIPELINE|CONTEXT,"read")=>{
                let socket=self.vm.bindings.channels.channel(self.id(this)?)?.socket;
                self.put(socket,"readPending",true.into())?;
                this
            }
            (CHANNEL,"shutdownInput"|"shutdownOutput"|"shutdown")=>self.shutdown_stream(self.id(this)?,m.name)?,
            (CHANNEL|PIPELINE|CONTEXT,"flush")=>self.flush_channel(this)?,
            (CONTEXT,"fireChannelActive"|"fireChannelInactive"|"fireChannelRegistered"|"fireChannelUnregistered"|"fireChannelReadComplete")=>this,
            (INITIALIZER,"initChannel") if self.field(this,"proxy").truth()=>{
                self.attach_proxy_pipeline(first()?,true)?;
                Null
            }
            (INITIALIZER,"initChannel")=>{
                let socket=first()?;
                let acceptor=self.field(this,"acceptor");
                if acceptor==Null{
                    self.initialize_connection(socket)?;
                }else{
                    self.accept_proxy_socket(acceptor,socket)?;
                }
                Null
            }
            (INITIALIZER|DUPLEX|IN_ADAPTER|OUT_ADAPTER|ADAPTER,"<init>"|"handlerAdded"|"handlerRemoved")=>Null,
            (DUPLEX|IN_ADAPTER|OUT_ADAPTER|ADAPTER,"write"|"channelRead")=>{
                self.forward_message(first()?,m.name=="channelRead",arg(args,1)?)?;
                Null
            }
            (DUPLEX|IN_ADAPTER|OUT_ADAPTER|ADAPTER,"exceptionCaught")=>return Err(self.throwable(arg(args,1)?)?),
            (CONTEXT,"fireExceptionCaught")=>return Err(self.throwable(first()?)?),
            (CONTEXT,"name"|"handler")=>self.field(this,m.name),
            (CONTEXT|CHANNEL|PIPELINE,"fireChannelRead")=>{
                self.forward_message(this,true,first()?)?;
                this
            }
            (CONTEXT|CHANNEL|PIPELINE,"write"|"writeAndFlush")=>{
                let promise=args.get(1).copied().unwrap_or_else(||self.field(this,"promise"));
                let future=self.outbound_write(this,first()?,promise)?;
                if m.name=="writeAndFlush"&&self.vm.bindings.channels.active.get(&self.id(this)?).is_some_and(|c|
                    c.transport.as_ref().is_some_and(|t|t.stream.is_some())||self.field(c.socket,"outboundBuffer")!=Null){
                    self.flush_channel(this)?;
                }
                future
            }
            (EVENT_LOOP|EXECUTOR,"newPromise"|"newSucceededFuture"|"newFailedFuture")=>{
                let promise=self.new_object(future::GENERIC_PROMISE)?;
                self.put(promise,"executor",this)?;
                if m.name=="newSucceededFuture"{self.put(promise,"result",first()?)?;}
                if m.name.ends_with("Future"){self.complete_future(promise,if m.name=="newFailedFuture"{first()?}else{Null})?;}
                promise
            }
            (CHANNEL|CONTEXT|PIPELINE,"newSucceededFuture"|"newFailedFuture"|"newPromise"|"voidPromise")=>{
                let promise=self.allocate(PROMISE,Data::Id(self.id(this)?))?;
                let socket=self.vm.bindings.channels.channel(self.id(this)?)?.socket;
                self.put(promise,"channel",socket)?;
                if m.name=="voidPromise"{self.put(promise,"void",true.into())?;}
                if m.name.ends_with("Future"){self.complete_future(promise,args.first().copied().unwrap_or(Null))?;}
                promise
            }
            (CHANNEL,"eventLoop")|(CONTEXT,"executor")=>{
                let id=self.id(this)?;
                let socket=if m.class==CHANNEL{this}else if self.field(this,"channel")!=Null{self.field(this,"channel")}else{self.vm.bindings.channels.channel(id)?.socket};
                let group=self.field(socket,"group");
                if self.field(group,"loop")!=Null{return Ok(Some(self.field(group,"loop")));}
                let event_loop=self.field(socket,"eventLoop");
                if event_loop==Null{
                    let event_loop=self.allocate(EVENT_LOOP,Data::Id(id))?;
                    self.put(socket,"eventLoop",event_loop)?;
                    event_loop
                }else{event_loop}
            }
            (EVENT_LOOP|EXECUTOR,"schedule"|"scheduleAtFixedRate"|"scheduleWithFixedDelay"|"submit") if m.descriptor.starts_with("(Ljava/lang/Runnable;")||m.descriptor.starts_with("(Ljava/util/concurrent/Callable;")=>{
                let mut delay=0;
                let mut period=None;
                if m.name!="submit"{
                    let unit=self.text(*args.last().ok_or_else(||Fault::missing(&m))?)?;
                    delay=crate::api::scheduler::time_ticks(unit,arg(args,1)?.long()?)?;
                    if args.len()==4{
                        let every=crate::api::scheduler::time_ticks(unit,arg(args,2)?.long()?)?;
                        if every==0{return Err(Fault::new("java/lang/IllegalArgumentException","invalid schedule period"));}
                        period=Some(every);
                    }
                }
                let task=self.schedule(first()?,delay,period,false,false,future::SCHEDULED)?;
                self.put(task,"netty",true.into())?;
                self.put(task,"callable",m.descriptor.starts_with("(Ljava/util/concurrent/Callable;").into())?;
                if m.name=="submit"&&args.len()==2{self.put(task,"result",arg(args,1)?)?;}
                self.put(task,"pool",this)?;
                self.put(task,"channelTask",true.into())?;
                if m.name=="submit"{self.run_after_call(task)?;}
                task
            }
            (EVENT_LOOP|EXECUTOR,"execute")=>{
                let task=self.defer(first()?,0,None)?;
                self.put(task,"pool",this)?;
                self.put(task,"channelTask",true.into())?;
                self.run_after_call(task)?;
                Null
            }
            (EVENT_LOOP|EXECUTOR,"inEventLoop")=>if self.channel_loop!=Null{(self.channel_loop==this).into()}
                else{self.active_worker().is_none_or(|task|self.field(task,"pool")==this).into()},
            (EVENT_LOOP|EXECUTOR,"isShuttingDown"|"isShutdown"|"isTerminated")=>self.vm.stopping.into(),
            (EVENT_LOOP|EXECUTOR,"next")=>this,
            (CHANNEL|PIPELINE|CONTEXT,"bind")=>self.transport_operation(this,m.name,args)?,
            (CHANNEL,"id")=>{
                let value=self.field(this,"channelId");
                if value!=Null{value}else{
                    let value=self.allocate(CHANNEL_ID,Data::Id(self.id(this)?))?;
                    self.put(this,"channelId",value)?;
                    value
                }
            }
            (CHANNEL_ID,"asShortText"|"toString")=>self.string(format!("{:08x}",self.id(this)? as u32))?,
            (CHANNEL_ID,"asLongText")=>self.string(format!("{:032x}",self.id(this)?))?,
            (CHANNEL,"closeFuture") if self.field(this,"closeFuture")!=Null=>self.field(this,"closeFuture"),
            (CHANNEL,"close"|"disconnect") if self.field(self.field(this,"closeFuture"),"done").truth()=>self.field(this,"closeFuture"),
            (CHANNEL,"closeFuture")=>self.vm.bindings.channels.channel(self.id(this)?)?.close_future,
            (CHANNEL,"close"|"disconnect") if self.field(this,"closing").truth()=>self.field(this,"closeFuture"),
            (CHANNEL|CONTEXT|PIPELINE,"close"|"disconnect")=>{
                if self.vm.bindings.channels.channel(self.id(this)?)?.transport.is_some(){
                    return self.transport_operation(this,m.name,args).map(Some);
                }
                let channel=self.vm.bindings.channels.channel(self.id(this)?)?;
                if let Some(endpoint)=&channel.endpoint{endpoint.close();}
                channel.close_future
            }
            (CHANNEL|NETWORK,"localAddress"|"remoteAddress"|"getRemoteAddress")=>{
                let id=self.id(this)?;
                let channel=self.vm.bindings.channels.channel(id)?;
                let address=if let Some(transport)=&channel.transport&&m.class!=NETWORK{
                    if m.name!="localAddress"{return Ok(Some(self.field(channel.socket,"remoteAddress")));}
                    if let Some(socket)=&transport.bound{Some(socket.local_addr()?)}else{return Ok(Some(self.field(channel.socket,"localAddress")));}
                }else if let Some(endpoint)=&channel.endpoint{
                    Some(if m.name=="localAddress"{endpoint.local}else if m.class==NETWORK{endpoint.address()}else{endpoint.remote})
                }else{self.server()?.client_address(id)};
                if let Some(address)=address{self.socket_address(address)?}else{Null}
            }
            (CONTEXT|PIPELINE|PROMISE|FUTURE,"channel") if self.field(this,"channel")!=Null=>self.field(this,"channel"),
            (CHANNEL,"pipeline") if self.field(this,"pipeline")!=Null=>self.field(this,"pipeline"),
            (CHANNEL|PIPELINE|CONTEXT|PROMISE|FUTURE,"channel"|"pipeline")=>{
                let id=self.id(this)?;
                let channel=self.vm.bindings.channels.channel(id)?;
                if m.name=="pipeline"{channel.pipeline}else{channel.socket}
            }
            (CHANNEL|NETWORK,"isOpen"|"isConnected"|"isActive"|"isWritable"|"isInputShutdown"|"isOutputShutdown"|"isShutdown")=>{
                let id=self.id(this)?;
                self.vm.bindings.channels.active.get(&id).is_some_and(|c|{
                    if let Some(t)=&c.transport{
                        if self.field(c.socket,"closing").truth(){return false;}
                        if m.name=="isWritable"&&self.field(self.field(c.socket,"outboundBuffer"),"unwritable").int().unwrap_or_default()!=0{return false;}
                        if let Some(tcp)=&t.stream{return tcp.state(m.name);}
                        match m.name{
                            "isInputShutdown"|"isOutputShutdown"|"isShutdown"=>false,
                            "isActive"=>t.bound.is_some()||self.field(c.socket,"localAddress")!=Null,
                            "isConnected"=>self.field(c.socket,"peer")!=Null||t.bound.as_ref().is_some_and(|s|s.peer_addr().is_ok()),
                            _=>true
                        }
                    }else{c.endpoint.as_ref().is_none_or(|e|!e.closed())}
                }).into()
            }
            _ if m.class==PIPELINE||class==PIPELINE=>return self.pipeline_method(m,this,args),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn outbound_packet(&mut self,id:u128,mut packet:Value)->Result<Value>{
        if !self.vm.bindings.channels.has_handlers(id){return Ok(packet);}
        let id=self.vm.bindings.channels.token(id);
        let entries=self.vm.bindings.channels.channel(id)?.packet_entries().cloned().collect::<Vec<_>>();
        let promise=self.allocate(PROMISE,Data::Id(id))?;
        for entry in entries.iter().rev(){
            let Some(owner)=entry.owner else{continue};
            packet=self.as_plugin(owner,|exec|exec.pipeline_forward(entry,false,packet,promise))?;
            if packet==Value::Null{return Ok(Value::Null);}
        }
        self.complete_future(promise,Value::Null)?;
        Ok(packet)
    }

    pub(in crate::api) fn deliver_rich(&mut self,to:Sender,message:&Message,overlay:bool)->Result<()>{
        if let Sender::Player(id)=to&&self.vm.bindings.channels.has_handlers(id){
            let component=self.allocate(super::data::COMPONENT,Data::Rich(Box::new(message.clone())))?;
            let packet=self.allocate(super::CHAT,Data::Values(vec![component,overlay.into()]))?;
            let packet=self.outbound_packet(id,packet)?;
            if packet!=Value::Null{
                let values=self.vm.heap.values(packet)?;
                let overlay=arg(&values,1)?.truth();
                let message=self.message(arg(&values,0)?)?;
                self.server_mut()?.send_rich(to,&message,overlay);
            }
        }else{self.server_mut()?.send_rich(to,message,overlay);}
        Ok(())
    }
}
