use super::{arg,datagram,tcp,Data,Execution,Fault,Member,Result,Value,CHANNEL,EVENT_LOOP,
    EXECUTOR,FUTURE,INBOUND,INITIALIZER,PROMISE};

const BOOTSTRAP:&str="io/netty/bootstrap/AbstractBootstrap";
const CLIENT:&str="io/netty/bootstrap/Bootstrap";
const SERVER:&str="io/netty/bootstrap/ServerBootstrap";
pub(in crate::api) const SERVER_ACCEPTOR:&str="io/netty/bootstrap/ServerBootstrap$ServerBootstrapAcceptor";
pub(super) const LOCAL_SERVER:&str="io/netty/channel/local/LocalServerChannel";
pub(super) const LOCAL:&str="io/netty/channel/local/LocalAddress";
const GROUP:&str="io/netty/channel/EventLoopGroup";
const DEFAULT:&str="io/netty/channel/DefaultEventLoopGroup";
const MULTI:&str="io/netty/channel/MultiThreadIoEventLoopGroup";
const NIO_GROUP:&str="io/netty/channel/nio/NioEventLoopGroup";
const LOCAL_HANDLER: &str = "io/netty/channel/local/LocalIoHandler";
const IO_GROUP: &str = "io/netty/channel/IoEventLoopGroup";
const WATER_MARK: &str = "io/netty/channel/WriteBufferWaterMark";
const NIO_HANDLER:&str="io/netty/channel/nio/NioIoHandler";
const FACTORY:&str="io/netty/channel/ChannelFactory";
const REFLECT:&str="io/netty/channel/ReflectiveChannelFactory";
const OPTION:&str="io/netty/channel/ChannelOption";
const NIO_OPTION:&str="io/netty/channel/socket/nio/NioChannelOption";
const OPTIONS:&str="java/net/StandardSocketOptions";
const CONFIG:&str="io/netty/channel/ChannelConfig";
const DEFAULT_CONFIG:&str="io/netty/channel/DefaultChannelConfig";
const UDP_CONFIG:&str="io/netty/channel/socket/DatagramChannelConfig";
const EPOLL:&str="io/netty/channel/epoll/Epoll";
const KQUEUE:&str="io/netty/channel/kqueue/KQueue";
const URING:&str="io/netty/channel/uring/IoUring";
const GENERIC:&str="io/netty/util/concurrent/Future";
const IO_FACTORY:&str="io/netty/channel/IoHandlerFactory";
const CHANNEL_GROUP:&str="io/netty/channel/group/ChannelGroup";
const CHANNELS:&str="io/netty/channel/group/DefaultChannelGroup";
const GROUP_FUTURE:&str="io/netty/channel/group/ChannelGroupFuture";
pub(super) const GLOBAL:&str="io/netty/util/concurrent/GlobalEventExecutor";
const EVENT_GROUP:&str="io/netty/util/concurrent/EventExecutorGroup";

pub(super) fn native(class:&str)->bool{
    matches!(class,"io/netty/util/AsciiString"|super::local::CHANNEL|BOOTSTRAP|CLIENT|SERVER|SERVER_ACCEPTOR|LOCAL_SERVER|LOCAL|GROUP|DEFAULT|MULTI|NIO_GROUP|
        LOCAL_HANDLER|IO_GROUP|WATER_MARK|NIO_HANDLER|FACTORY|REFLECT|OPTION|NIO_OPTION|OPTIONS|CONFIG|DEFAULT_CONFIG|UDP_CONFIG|EPOLL|
        KQUEUE|URING|IO_FACTORY|GLOBAL|CHANNEL_GROUP|CHANNELS|GROUP_FUTURE|EVENT_GROUP|tcp::NIO|tcp::SOCKET|tcp::CONFIG|tcp::INPUT_SHUTDOWN|"io/netty/channel/socket/DuplexChannel"|
        "io/netty/channel/ChannelFutureListener"|"io/netty/util/concurrent/GenericFutureListener")
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    matches!((class,target),(SERVER|CLIENT,BOOTSTRAP)|(REFLECT,FACTORY)|(NIO_OPTION,OPTION)|
        (DEFAULT_CONFIG|UDP_CONFIG|tcp::CONFIG,CONFIG)|(tcp::NIO,tcp::SOCKET)|(tcp::SOCKET|tcp::NIO,CHANNEL|"io/netty/channel/socket/DuplexChannel")|(LOCAL,"java/net/SocketAddress")|
        (super::local::CHANNEL,CHANNEL)|(LOCAL_SERVER,"io/netty/channel/ServerChannel"|CHANNEL)|(SERVER_ACCEPTOR,INBOUND|super::HANDLER)|
        (CHANNELS,CHANNEL_GROUP)|(CHANNELS|CHANNEL_GROUP,"java/util/Set"|"java/util/Collection"|"java/lang/Iterable")|
        (GROUP_FUTURE,"io/netty/util/concurrent/Future")|(GLOBAL,EXECUTOR|EVENT_GROUP)|(DEFAULT|MULTI|NIO_GROUP|EVENT_LOOP,GROUP)|(DEFAULT|MULTI|NIO_GROUP|EVENT_LOOP|GROUP,EVENT_GROUP)|
        (MULTI|NIO_GROUP,IO_GROUP)|(IO_GROUP,GROUP|EVENT_GROUP)|(NIO_GROUP,MULTI)|("io/netty/channel/ChannelFutureListener","io/netty/util/concurrent/GenericFutureListener"))
}

impl Execution<'_>{
    pub(in crate::api::packets) fn transport_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        match (m.class,m.name){
            (GLOBAL|tcp::INPUT_SHUTDOWN,"INSTANCE")=>self.named(m.class,m.name).map(Some),
            (LOCAL,"ANY")=>self.named(LOCAL,"ANY").map(Some),
            (OPTIONS,"SO_REUSEPORT"|"SO_BROADCAST"|"SO_REUSEADDR"|"SO_RCVBUF"|"SO_SNDBUF")=>
                self.named("java/net/SocketOption",m.name).map(Some),
            (OPTION,"TCP_FASTOPEN_CONNECT"|"TCP_NODELAY"|"SO_KEEPALIVE"|"ALLOW_HALF_CLOSURE"|"SO_REUSEADDR"|"SO_BROADCAST"|"SO_RCVBUF"|"SO_SNDBUF"|"AUTO_READ"|"ALLOCATOR"|
                "WRITE_BUFFER_WATER_MARK"|"CONNECT_TIMEOUT_MILLIS"|"IP_TOS"|"RCVBUF_ALLOCATOR")=>
                self.named(OPTION,m.name).map(Some),
            _=>Ok(None)
        }
    }

    pub(in crate::api) fn proxy_workers(&mut self, manager: Value) -> Result<Value> {
        let existing = self.field(manager, "workers");
        if existing != Value::Null { return Ok(existing); }
        let group = self.new_object(MULTI)?;
        self.initialize_group(group)?;
        self.put(manager, "workers", group)?;
        Ok(group)
    }

    fn initialize_group(&mut self, group: Value) -> Result<()> {
        let event_loop = self.new_object(EVENT_LOOP)?;
        self.put(group, "loop", event_loop)?;
        self.put(event_loop, "group", group)
    }

    fn channel_options(&mut self,this:Value,name:&str)->Result<Value>{
        let current=self.field(this,name);
        if current!=Value::Null{return Ok(current);}
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
        self.put(this,name,map)?;
        Ok(map)
    }

    fn create_channel(&mut self,factory:Value)->Result<Value>{
        let class=self.field(factory,"type");
        if self.vm.heap.class(factory)?!=REFLECT{return self.virtual_call(factory,"newChannel","()Lio/netty/channel/Channel;",&[]);}
        let name=self.text(class)?.to_owned();
        let channel=self.new_object(&name)?;
        self.invoke(Member::new(&name,"<init>","()V"),Some(channel),&[],true)?;
        Ok(channel)
    }

    pub(super) fn bootstrap_address(&mut self,bootstrap:Value,args:&[Value])->Result<Value>{
        let signature=match args{
            []=>{
                let address=self.field(bootstrap,"localAddress");
                if address==Value::Null{return Err(Fault::new("java/lang/IllegalStateException","local address not set"));}
                return Ok(address);
            }
            [Value::Int(_)]=>"(I)V",
            [address]=>return Ok(*address),
            [host,Value::Int(_)] if self.vm.heap.class(*host).ok()==Some("java/lang/String")=>"(Ljava/lang/String;I)V",
            [_,Value::Int(_)]=>"(Ljava/net/InetAddress;I)V",
            _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid socket address"))
        };
        let class="java/net/InetSocketAddress";
        let address=self.new_object(class)?;
        self.address_api(Member::new(class,"<init>",signature),address,args)?;
        Ok(address)
    }

    pub(super) fn initialize_bootstrap(&mut self,bootstrap:Value,socket:Value,child:bool)->Result<u128>{
        let group=self.field(bootstrap,if child{"childGroup"}else{"group"});
        let config=self.virtual_call(socket,"config","()Lio/netty/channel/ChannelConfig;",&[])?;
        let options=self.channel_options(bootstrap,if child{"childOption"}else{"option"})?;
        for (option,value) in self.pairs(options)?.to_vec(){
            self.virtual_call(config,"setOption","(Lio/netty/channel/ChannelOption;Ljava/lang/Object;)Z",&[option,value])?;
        }
        let pipeline=self.virtual_call(socket,"pipeline","()Lio/netty/channel/ChannelPipeline;",&[])?;
        let id=self.id(pipeline)?;
        self.put(pipeline,"bootstrap",bootstrap)?;
        self.put(socket,"group",group)?;
        let attrs = self.field(bootstrap, if child { "childAttr" } else { "attr" });
        if attrs != Value::Null {
            for (key, value) in self.pairs(attrs)?.to_vec() {
                let attr = self.invoke(Member::new(CHANNEL, "attr", "(Lio/netty/util/AttributeKey;)Lio/netty/util/Attribute;"), Some(socket), &[key], false)?;
                self.virtual_call(attr, "set", "(Ljava/lang/Object;)V", &[value])?;
            }
        }
        let handler=self.field(bootstrap,if child{"childHandler"}else{"handler"});
        if handler!=Value::Null{
            if self.is_instance(handler,INITIALIZER)?{
                let channel=self.field(pipeline,"channel");
                self.virtual_call(handler,"initChannel","(Lio/netty/channel/Channel;)V",&[channel])?;
            }else{
                self.virtual_call(pipeline,"addLast","(Ljava/lang/String;Lio/netty/channel/ChannelHandler;)Lio/netty/channel/ChannelPipeline;",&[Value::Null,handler])?;
            }
        }
        Ok(id)
    }

    pub(super) fn register_server(&mut self,bootstrap:Value)->Result<Value>{
        let factory=self.field(bootstrap,"factory");
        let group=self.field(bootstrap,"group");
        if factory==Value::Null||group==Value::Null||self.field(group,"shutdown").truth(){
            return Err(Fault::new("java/lang/IllegalStateException","missing channel factory or active event loop group"));
        }
        let socket=self.create_channel(factory)?;
        let id=self.initialize_bootstrap(bootstrap,socket,false)?;
        let parent=self.virtual_call(socket,"parent","()Lio/netty/channel/Channel;",&[])?;
        let root=if parent==Value::Null{socket}else{parent};
        self.put(root,"group",group)?;
        self.put(root,"registered",true.into())?;
        self.put(socket,"registered",true.into())?;
        self.transport_event(self.id(root)?,"channelRegistered")?;
        let future=self.allocate(FUTURE,Data::Id(id))?;
        self.put(future,"channel",socket)?;
        self.complete_future(future,Value::Null)?;
        Ok(future)
    }

    pub(super) fn transport_operation(&mut self,this:Value,operation:&str,args:&[Value])->Result<Value>{
        let id=self.id(this)?;
        let binding=operation=="bind";
        let promise=if let Some(&value)=args.get(usize::from(binding)){value}else{self.allocate(PROMISE,Data::Id(id))?};
        let channel=self.vm.bindings.channels.channel(id)?;
        let socket=channel.socket;
        let handlers=channel.entries.clone();
        let pipeline=channel.pipeline;
        self.put(promise,"channel",socket)?;
        for entry in handlers.iter().rev().skip_while(|entry|this!=pipeline&&this!=socket&&entry.context!=this)
            .filter(|entry|entry.outbound&&entry.context!=this){
            let dispatched=if binding{
                self.override_call(entry.object,operation,"(Lio/netty/channel/ChannelHandlerContext;Ljava/net/SocketAddress;Lio/netty/channel/ChannelPromise;)V",
                    &[entry.context,arg(args,0)?,promise])?
            }else{
                self.override_call(entry.object,operation,"(Lio/netty/channel/ChannelHandlerContext;Lio/netty/channel/ChannelPromise;)V",
                    &[entry.context,promise])?
            };
            if dispatched.is_some(){return Ok(promise);}
        }
        if !binding{
            self.close_transport(id)?;
            self.complete_future(promise,Value::Null)?;
            return Ok(promise);
        }
        let address=arg(args,0)?;
        if self.is_instance(socket,LOCAL_SERVER)?{
            let local=if self.text(address)?=="ANY"{self.named(LOCAL,&format!("local:E{id:x}"))?}else{address};
            if self.vm.bindings.channels.active.values().any(|c|self.field(c.socket,"localAddress")==local){
                return Err(Fault::new("java/net/BindException","local address already bound"));
            }
            self.put(socket,"localAddress",local)?;
            self.transport_event(id,"channelActive")?;
            self.complete_future(promise,Value::Null)?;
            return Ok(promise);
        }
        if self.is_instance(socket,super::child::SERVER)?{
            self.virtual_call(socket,"doBind","(Ljava/net/SocketAddress;)V",&[address])?;
            self.transport_event(id,"channelActive")?;
            self.complete_future(promise,Value::Null)?;
            return Ok(promise);
        }
        self.bind_datagram(id,address,promise)
    }

    pub(super) fn bootstrap_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==GROUP_FUTURE{return self.future_method(m,this,args);}
        if matches!(m.class,CHANNEL_GROUP|CHANNELS){
            return Ok(Some(match m.name{
                "<init>"=>{
                    self.object_mut(this)?.data=crate::vm::Data::Values(Vec::new());
                    let executor=arg(args,usize::from(m.descriptor.starts_with("(Ljava/lang/String;")))?;
                    self.put(this,"executor",executor)?;
                    Value::Null
                }
                "add"=>{
                    let channel=arg(args,0)?;
                    if !self.is_instance(channel,CHANNEL)?{return Err(Fault::new("java/lang/ClassCastException","expected a channel"));}
                    self.add_element(this,channel,true)?.into()
                }
                "close" if args.is_empty()=>{
                    let future=self.new_object(GROUP_FUTURE)?;
                    let channels=std::mem::take(self.vm.heap.values_mut(this)?);
                    let mut failure=Value::Null;
                    for channel in channels{
                        if self.field(channel,"closing").truth(){continue;}
                        let closed=self.virtual_call(channel,"close","()Lio/netty/channel/ChannelFuture;",&[])?;
                        if failure==Value::Null{failure=self.field(closed,"cause");}
                    }
                    self.complete_future(future,failure)?;
                    future
                }
                _=>return self.library(Member::new("java/util/Set",m.name,m.descriptor),this,args),
            }));
        }
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            ("io/netty/util/AsciiString","cached"|"of")=>arg(args,0)?,
            (EPOLL|KQUEUE|URING,"isAvailable")=>false.into(),
            (EPOLL|KQUEUE|URING,"unavailabilityCause")=>self.exception_object(Fault::new("java/lang/UnsatisfiedLinkError","native event loop unavailable"))?,
            (NIO_HANDLER|LOCAL_HANDLER,"newFactory")=>self.named(IO_FACTORY,m.class)?,
            (WATER_MARK,"<init>")=>{
                let low=first()?.int()?;
                let high=arg(args,1)?.int()?;
                if low<0||high<low{return Err(Fault::new("java/lang/IllegalArgumentException","invalid water marks"));}
                self.put(this,"low",Value::Int(low))?;
                self.put(this,"high",Value::Int(high))?;
                Null
            }
            (WATER_MARK,"low"|"high")=>self.field(this,m.name),
            (DEFAULT|MULTI|NIO_GROUP,"<init>")=>{
                if let Some(Value::Int(n))=args.first()&&*n<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative thread count"));}
                self.initialize_group(this)?;
                Null
            }
            (EVENT_LOOP,"parent")=>self.field(this,"group"),
            (DEFAULT|MULTI|NIO_GROUP|GROUP|EVENT_GROUP,"next")=>self.field(this,"loop"),
            (DEFAULT|MULTI|NIO_GROUP|GROUP|EVENT_GROUP,"isShutdown"|"isShuttingDown"|"isTerminated")=>self.field(this,"shutdown").truth().into(),
            (DEFAULT|MULTI|NIO_GROUP|GROUP|EVENT_GROUP,"shutdownGracefully"|"shutdown")=>{
                self.put(this,"shutdown",true.into())?;
                let mut ids=self.vm.bindings.channels.active.iter().filter_map(|(&id,c)|
                    (c.transport.is_some()&&self.field(c.socket,"group")==this).then_some(id)).collect::<Vec<_>>();
                ids.sort_by_key(|id|self.vm.bindings.channels.active[id].transport.as_ref().is_none_or(|t|t.bound.is_none()));
                for id in ids{
                    if self.vm.bindings.channels.active.contains_key(&id){self.close_transport(id)?;}
                }
                let future=self.new_object(GENERIC)?;
                self.complete_future(future,Null)?;
                future
            }
            (DEFAULT|MULTI|NIO_GROUP|GROUP|EVENT_GROUP,"execute"|"submit"|"schedule"|"scheduleAtFixedRate"|"scheduleWithFixedDelay")=>{
                return self.channel_api(Member::new(EXECUTOR,m.name,m.descriptor),self.field(this,"loop"),args)
            }
            (CLIENT|SERVER|BOOTSTRAP,"<init>")=>{self.channel_options(this,"option")?;Null}
            (CLIENT|SERVER|BOOTSTRAP,"channelFactory"|"channel")=>{
                let factory=if m.name=="channel"{
                    let factory=self.new_object(REFLECT)?;
                    self.put(factory,"type",first()?)?;
                    factory
                }else{first()?};
                self.put(this,"factory",factory)?;
                this
            }
            (REFLECT,"<init>")=>{self.put(this,"type",first()?)?;Null}
            (REFLECT,"newChannel")=>self.create_channel(this)?,
            (CLIENT|SERVER|BOOTSTRAP,"localAddress")|(CLIENT,"remoteAddress")=>{
                let address=self.bootstrap_address(this,args)?;
                self.put(this,m.name,address)?;
                this
            }
            (CLIENT|SERVER|BOOTSTRAP,"group"|"handler"|"childHandler")=>{
                self.put(this,m.name,first()?)?;
                if m.name=="group"{self.put(this,"childGroup",args.last().copied().unwrap_or(Null))?;}
                this
            }
            (CLIENT|SERVER|BOOTSTRAP,"option"|"childOption"|"attr"|"childAttr")=>{
                let options=self.channel_options(this,m.name)?;
                self.map_put(options,first()?,arg(args,1)?)?;
                this
            }
            (CLIENT|SERVER|BOOTSTRAP,"register")=>self.register_server(this)?,
            (CLIENT|SERVER|BOOTSTRAP,"bind")=>{
                let address=self.bootstrap_address(this,args)?;
                let future=self.register_server(this)?;
                let socket=self.field(future,"channel");
                self.virtual_call(socket,"bind","(Ljava/net/SocketAddress;)Lio/netty/channel/ChannelFuture;",&[address])?
            }
            (CLIENT,"connect")=>self.connect_client(this,args)?,
            (LOCAL_SERVER|super::local::CHANNEL|tcp::NIO,"<init>")=>{
                if let Some(&parent)=args.first(){self.put(this,"parent",parent)?;}
                self.create_transport_pipeline(this)?;
                Null
            }
            (CHANNEL|LOCAL_SERVER|super::local::CHANNEL|datagram::NIO|datagram::DATAGRAM|tcp::NIO|tcp::SOCKET,"parent")=>self.field(this,"parent"),
            (CHANNEL|LOCAL_SERVER|super::local::CHANNEL|datagram::NIO|datagram::DATAGRAM|tcp::NIO|tcp::SOCKET,"isRegistered")=>self.field(this,"registered").truth().into(),
            (CHANNEL|LOCAL_SERVER|super::local::CHANNEL|datagram::NIO|datagram::DATAGRAM|tcp::NIO|tcp::SOCKET,"config")=>{
                let config=self.field(this,"config");
                if config!=Null{config}else{
                    let config=self.new_object(match self.vm.heap.class(this)?{datagram::NIO=>UDP_CONFIG,tcp::NIO=>tcp::CONFIG,_=>DEFAULT_CONFIG})?;
                    self.put(config,"channel",this)?;
                    self.put(this,"config",config)?;
                    config
                }
            }
            (DEFAULT_CONFIG,"<init>")=>{self.put(this,"channel",first()?)?;Null}
            (DEFAULT_CONFIG,"validate")=>{
                self.virtual_call(first()?,"validate","(Ljava/lang/Object;)V",&[arg(args,1)?])?;
                Null
            }
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"getAllocator")=>{
                let allocator=self.field(this,"ALLOCATOR");
                if allocator==Null{self.named("io/netty/buffer/PooledByteBufAllocator","DEFAULT")?}else{allocator}
            }
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"isAutoRead")=>(self.field(this,"AUTO_READ")!=Value::Int(0)).into(),
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"setAutoRead")=>{self.auto_read(this,first()?)?;this}
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"setRecvByteBufAllocator")=>{
                let allocator=first()?;
                if allocator==Null{return Err(Fault::null());}
                self.put(this,"RCVBUF_ALLOCATOR",allocator)?;
                this
            }
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"getRecvByteBufAllocator")=>self.field(this,"RCVBUF_ALLOCATOR"),
            (tcp::CONFIG|CONFIG|DEFAULT_CONFIG,"setTcpNoDelay"|"setKeepAlive"|"setSendBufferSize"|"setReceiveBufferSize"|"setReuseAddress"|"setConnectTimeoutMillis"|"setAllowHalfClosure"|
                "isTcpNoDelay"|"isKeepAlive"|"getSendBufferSize"|"getReceiveBufferSize"|"isReuseAddress"|"getConnectTimeoutMillis"|"isAllowHalfClosure")=>{
                let option=match m.name.trim_start_matches("set").trim_start_matches("get").trim_start_matches("is"){
                    "TcpNoDelay"=>"TCP_NODELAY","KeepAlive"=>"SO_KEEPALIVE","SendBufferSize"=>"SO_SNDBUF","ReceiveBufferSize"=>"SO_RCVBUF",
                    "ReuseAddress"=>"SO_REUSEADDR","AllowHalfClosure"=>"ALLOW_HALF_CLOSURE",_=>"CONNECT_TIMEOUT_MILLIS"
                };
                if m.name.starts_with("set"){self.tcp_option(this,option,first()?)?;this}
                else{self.tcp_setting(this,option)?}
            }
            (UDP_CONFIG,"isBroadcast"|"isReuseAddress")=>self.field(this,if m.name=="isBroadcast"{"SO_BROADCAST"}else{"SO_REUSEADDR"}).truth().into(),
            (UDP_CONFIG,"getReceiveBufferSize"|"getSendBufferSize")=>{
                let size=self.field(this,if m.name=="getSendBufferSize"{"SO_SNDBUF"}else{"SO_RCVBUF"});
                if size==Null{Value::Int(0)}else{size}
            }
            (UDP_CONFIG,"setBroadcast"|"setReuseAddress"|"setReceiveBufferSize"|"setSendBufferSize")=>{
                let name=match m.name{"setBroadcast"=>"SO_BROADCAST","setReuseAddress"=>"SO_REUSEADDR","setSendBufferSize"=>"SO_SNDBUF",_=>"SO_RCVBUF"};
                let setting=first()?;
                self.update_datagram_option(this,name,setting)?;
                self.put(this,name,setting)?;
                this
            }
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"getOptions")=>self.channel_options(this,"options")?,
            (DEFAULT_CONFIG|CONFIG|UDP_CONFIG|tcp::CONFIG,"setOption"|"getOption")=>{
                let option=first()?;
                let name=self.text(option)?.to_owned();
                let tcp=self.vm.heap.class(this)?==tcp::CONFIG&&tcp::OPTIONS.contains(&name.as_str());
                let supported=tcp||matches!(name.as_str(),"AUTO_READ"|"ALLOCATOR"|"RCVBUF_ALLOCATOR"|"WRITE_BUFFER_WATER_MARK")||
                    datagram::OPTIONS.contains(&name.as_str())&&self.vm.heap.class(this)?==UDP_CONFIG;
                if m.name=="setOption"{
                    if supported{
                        let value=arg(args,1)?;
                        if value==Null{return Err(Fault::null());}
                        let setting=if matches!(name.as_str(),"ALLOCATOR"|"RCVBUF_ALLOCATOR"|"WRITE_BUFFER_WATER_MARK"){value}else{self.field(value,"value")};
                        if tcp{self.tcp_option(this,&name,setting)?;}
                        else if name=="AUTO_READ"{self.auto_read(this,setting)?;}
                        else{
                            if datagram::OPTIONS.contains(&name.as_str()){self.update_datagram_option(this,&name,setting)?;}
                            self.put(this,&name,setting)?;
                        }
                        let options=self.channel_options(this,"options")?;
                        self.map_put(options,option,value)?;
                    }
                    supported.into()
                }else if tcp{
                    let setting=self.tcp_setting(this,&name)?;
                    let class=match name.as_str(){
                        "SO_SNDBUF"|"SO_RCVBUF"|"CONNECT_TIMEOUT_MILLIS"|"IP_TOS"=>"java/lang/Integer",
                        _=>"java/lang/Boolean"
                    };
                    self.boxed(class,setting)?
                }else if name=="AUTO_READ"{
                    self.boxed("java/lang/Boolean",(self.field(this,"AUTO_READ")!=Value::Int(0)).into())?
                }else if name=="RCVBUF_ALLOCATOR"{
                    self.field(this,"RCVBUF_ALLOCATOR")
                }else if name=="ALLOCATOR"{
                    self.virtual_call(this,"getAllocator","()Lio/netty/buffer/ByteBufAllocator;",&[])?
                }else{
                    let options=self.channel_options(this,"options")?;
                    self.pairs(options)?.iter().find(|(key,_)|*key==option).map_or(Null,|(_,v)|*v)
                }
            }
            (NIO_OPTION,"of")=>self.named(NIO_OPTION,&self.text(first()?)?.to_owned())?,
            (OPTION,"valueOf"|"newInstance")=>{
                let key=if args.len()==2{format!("{}#{}",self.text(first()?)?.replace('/',"."),self.text(args[1])?)}
                    else{self.text(first()?)?.to_owned()};
                self.named(OPTION,&key)?
            }
            (OPTION|NIO_OPTION,"name"|"toString")=>self.string(self.text(this)?.to_owned())?,
            (OPTION|NIO_OPTION,"validate")=>{if first()?==Null{return Err(Fault::null());}Null}
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
