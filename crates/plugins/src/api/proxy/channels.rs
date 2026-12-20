use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

const TRANSPORT: &str = "com/velocitypowered/proxy/network/TransportType";
const PIPELINE_UTILS:&str="net/md_5/bungee/netty/PipelineUtils";
const DATAGRAM:&str="io/netty/channel/socket/nio/NioDatagramChannel";
const CM:&str="com/velocitypowered/proxy/network/ConnectionManager";
const FRONT:&str="com/velocitypowered/proxy/network/ServerChannelInitializerHolder";
const BACK:&str="com/velocitypowered/proxy/network/BackendChannelInitializerHolder";
const SERVER_INIT:&str="com/velocitypowered/proxy/network/ServerChannelInitializer";
const BACKEND_INIT:&str="com/velocitypowered/proxy/network/BackendChannelInitializer";
const INIT:&str="io/netty/channel/ChannelInitializer";
const B_ACCESS:&str="net/md_5/bungee/api/ProxyServer$Unsafe";
const B_INIT:&str="net/md_5/bungee/protocol/channel/BungeeChannelInitializer";
const B_ACCEPT:&str="net/md_5/bungee/protocol/channel/ChannelAcceptor";
const B_BOSS:&str="net/md_5/bungee/netty/HandlerBoss";
const B_PENDING:&str="net/md_5/bungee/connection/InitialHandler";
const B_WRAPPER:&str="net/md_5/bungee/netty/ChannelWrapper";
pub(super) const V_CONNECTION:&str="com/velocitypowered/proxy/connection/MinecraftConnection";
const V_INITIAL:&str="com/velocitypowered/proxy/connection/client/InitialInboundConnection";
pub(in crate::api) const LOGIN_INBOUND:&str="com/velocitypowered/proxy/connection/client/LoginInboundConnection";
const LOGIN_DELEGATE:&str="com/velocitypowered/proxy/connection/client/LoginInboundConnection.delegate";
const LOGIN_PHASE:&str="com/velocitypowered/api/proxy/LoginPhaseConnection";
pub(super) const V_HANDSHAKE_SESSION:&str="com/velocitypowered/proxy/connection/client/HandshakeSessionHandler";
pub(super) const V_LOGIN:&str="com/velocitypowered/proxy/connection/client/InitialLoginSessionHandler";
pub(super) const V_AUTH:&str="com/velocitypowered/proxy/connection/client/AuthSessionHandler";
pub(super) const V_PLAY:&str="com/velocitypowered/proxy/connection/client/ClientPlaySessionHandler";
pub(super) const V_HANDSHAKE:&str="com/velocitypowered/proxy/protocol/packet/HandshakePacket";
pub(super) const V_HELLO:&str="com/velocitypowered/proxy/protocol/packet/ServerLoginPacket";

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(V_INITIAL|LOGIN_INBOUND|LOGIN_PHASE,super::players::INBOUND)|(LOGIN_INBOUND,LOGIN_PHASE)
        |(FRONT|BACK,"java/util/function/Supplier"))
        ||matches!(name,SERVER_INIT|BACKEND_INIT)&&matches!(target,INIT|"io/netty/channel/ChannelInboundHandlerAdapter"|"io/netty/channel/ChannelInboundHandler"|"io/netty/channel/ChannelHandler")
}

pub(super) fn native(class:&str)->bool{
    matches!(class,SERVER_INIT|BACKEND_INIT|TRANSPORT|PIPELINE_UTILS|CM|FRONT|BACK|B_ACCESS|B_INIT|B_ACCEPT|B_BOSS|B_PENDING|B_WRAPPER|B_PACKET|B_HANDSHAKE|B_HELLO|V_CONNECTION|V_INITIAL|LOGIN_INBOUND|LOGIN_PHASE|V_HANDSHAKE_SESSION|V_LOGIN|V_AUTH|V_PLAY|V_HANDSHAKE|V_HELLO)
}

impl Execution<'_>{
    pub(super) fn login_connection(&mut self,inbound:Value)->Result<Value>{
        let login=self.new_object(LOGIN_INBOUND)?;
        self.put(login,LOGIN_DELEGATE,inbound)?;
        Ok(login)
    }

    pub(in crate::api) fn server_write_mark(&mut self) -> Result<Value> {
        let class = "io/netty/channel/WriteBufferWaterMark";
        let mark = self.named(class, CM)?;
        if self.field(mark, "low") == Value::Null {
            self.invoke(Member::new(class, "<init>", "(II)V"), Some(mark), &[Value::Int(1 << 20), Value::Int(1 << 21)], true)?;
        }
        Ok(mark)
    }

    pub(in crate::api) fn velocity_connections(&mut self)->Result<Value>{
        let manager=self.named(CM,"Calcite")?;
        if self.field(manager,"transportType")!=Value::Null{return Ok(manager);}
        let transport=self.enum_value(TRANSPORT,"NIO")?;
        let factory=self.new_object("io/netty/channel/ReflectiveChannelFactory")?;
        let channel=self.vm.heap.class_object(self.owner,DATAGRAM)?;
        self.virtual_call(factory,"<init>","(Ljava/lang/Class;)V",&[channel])?;
        self.put(transport,"datagramChannelFactory",factory)?;
        let boss=self.proxy_workers(transport)?;
        self.put(manager,"bossGroup",boss)?;
        let server=self.named(super::V_SERVER,super::network::LOCAL)?;
        for (name,ty,initializer) in [("serverChannelInitializer",FRONT,SERVER_INIT),("backendChannelInitializer",BACK,BACKEND_INIT)]{
            let holder=self.new_object(ty)?;
            let initial=self.new_object(initializer)?;
            self.virtual_call(initial,"<init>","(Lcom/velocitypowered/proxy/VelocityServer;)V",&[server])?;
            self.put(holder,"initializer",initial)?;
            self.put(manager,&format!("{CM}.{name}"),holder)?;
        }
        self.put(manager,"transportType",transport)?;
        Ok(manager)
    }

    pub(in crate::api) fn accept_proxy_socket(&mut self, acceptor: Value, socket: Value) -> Result<Value> {
        if !self.virtual_call(acceptor, "accept", "(Lio/netty/channel/Channel;)Z", &[socket])?.truth() {
            self.virtual_call(socket, "close", "()Lio/netty/channel/ChannelFuture;", &[])?;
        }
        Ok(Value::Null)
    }

    pub(in crate::api) fn initialize_proxy_socket(&mut self,handler:Value,socket:Value)->Result<Value>{
        if self.vm.heap.class(handler)?==B_INIT{
            self.accept_proxy_socket(self.field(handler,"acceptor"),socket)
        }else{
            self.virtual_call(handler,"initChannel","(Lio/netty/channel/Channel;)V",&[socket])
        }
    }

    pub(in crate::api) fn proxy_pipeline_handler(&mut self,socket:Value,network:Value,velocity:bool)->Result<(&'static str,Value)>{
        if velocity{
            let connection=self.new_object(V_CONNECTION)?;
            self.put(connection,&format!("{V_CONNECTION}.channel"),socket)?;
            self.put(connection,"network",network)?;
            self.put(network,"velocity",connection)?;
            let session=self.new_object(V_HANDSHAKE_SESSION)?;
            self.put(session,"connection",connection)?;
            self.put(connection,"session",session)?;
            Ok(("handler",connection))
        }else{
            let boss=self.new_object(B_BOSS)?;
            let pending=self.new_object(B_PENDING)?;
            let wrapper=self.new_object(B_WRAPPER)?;
            self.put(wrapper,"channel",socket)?;
            self.put(wrapper,"network",network)?;
            self.put(pending,&format!("{B_PENDING}.ch"),wrapper)?;
            self.put(boss,&format!("{B_BOSS}.handler"),pending)?;
            self.put(network,"bungee",pending)?;
            Ok(("inbound-boss",boss))
        }
    }

    pub(crate) fn velocity_initializer(&mut self,holder:Value,write:Option<Value>)->Result<Value>{
        if let Some(initializer)=write{
            self.object(initializer)?;
            self.put(holder,"initializer",initializer)?;
            if self.vm.heap.class(holder)?==FRONT{
                let key=self.vm.heap.intern(FRONT)?;
                self.proxy_initializer(key,initializer)?;
            }
        }
        Ok(self.field(holder,"initializer"))
    }

    pub(super) fn proxy_channels(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (SERVER_INIT|BACKEND_INIT,"<init>")=>{
                self.put(this,"server",first()?)?;
                self.put(this,"proxy",true.into())?;
                Null
            }
            (SERVER_INIT|BACKEND_INIT,"initChannel")=>{
                self.attach_proxy_pipeline(first()?,true)?;
                Null
            }
            (TRANSPORT,"bestType")=>self.enum_value(TRANSPORT,"NIO")?,
            (PIPELINE_UTILS,"getDatagramChannel")=>self.vm.heap.class_object(self.owner,DATAGRAM)?,
            (CM,"getServerChannelInitializer"|"getBackendChannelInitializer")=>{
                let field=if m.name=="getServerChannelInitializer"{"serverChannelInitializer"}else{"backendChannelInitializer"};
                self.field(this,&format!("{CM}.{field}"))
            }
            (FRONT|BACK,"get")=>self.velocity_initializer(this,None)?,
            (FRONT|BACK,"set")=>{self.velocity_initializer(this,Some(first()?))?;Null}
            (super::B_SERVER,_) if m.result()=="Lnet/md_5/bungee/api/ProxyServer$Unsafe;"=>self.named(B_ACCESS,"Calcite")?,
            (B_ACCESS,"getFrontendChannelInitializer"|"getBackendChannelInitializer")=>{
                let existing=self.field(this,&m.name[3..]);
                if existing!=Null{existing}else{
                    let init=self.new_object(B_INIT)?;
                    let acceptor=self.new_object(B_ACCEPT)?;
                    self.put(init,"acceptor",acceptor)?;
                    self.put(this,&m.name[3..],init)?;
                    init
                }
            }
            (B_ACCESS,"setFrontendChannelInitializer"|"setBackendChannelInitializer")=>{
                self.put(this,&m.name[3..],first()?)?;
                if m.name=="setFrontendChannelInitializer"{
                    let key=self.vm.heap.intern(B_INIT)?;
                    self.proxy_initializer(key,first()?)?;
                }
                Null
            }
            (B_INIT,"create")=>{
                let init=self.new_object(B_INIT)?;
                self.put(init,"acceptor",first()?)?;
                init
            }
            (B_INIT,"getChannelInitializer")=>{
                let init=self.new_object(INIT)?;
                self.put(init,"acceptor",self.field(this,"acceptor"))?;
                init
            }
            (B_INIT,"getChannelAcceptor")=>self.field(this,"acceptor"),
            (B_ACCEPT,"accept")=>{
                self.attach_proxy_pipeline(first()?,false)?;
                true.into()
            }
            (B_WRAPPER,"setRemoteAddress")=>{
                self.connection_address(self.field(this,"network"),Some(first()?))?;
                Null
            }
            (B_HANDSHAKE,"getHost")=>self.field(this,"host"),
            (B_HANDSHAKE,"setHost")=>{self.put(this,"host",first()?)?;Null}
            (B_WRAPPER,"getHandle")=>self.field(this,"channel"),
            (LOGIN_INBOUND|LOGIN_PHASE|super::players::INBOUND,"getVirtualHost"|"getRawVirtualHost"|"getHandshakeIntent"|"getRemoteAddress"|"isActive"|"getProtocolVersion")
                if self.vm.heap.class(this)?==LOGIN_INBOUND=>{
                self.virtual_call(self.field(this,LOGIN_DELEGATE),m.name,m.descriptor,args)?
            }
            (LOGIN_INBOUND,"delegatedConnection")=>{
                self.virtual_call(self.field(this,LOGIN_DELEGATE),"getConnection","()Lcom/velocitypowered/proxy/connection/MinecraftConnection;",&[])?
            }
            (LOGIN_INBOUND|LOGIN_PHASE,"getIdentifiedKey")=>self.field(this,"identifiedKey"),
            (V_INITIAL,"getConnection")=>self.field(this,&format!("{V_INITIAL}.connection")),
            (V_INITIAL,"getRawVirtualHost"|"getHandshakeIntent")=>{
                let handshake=self.field(this,&format!("{V_INITIAL}.handshake"));
                if m.name=="getRawVirtualHost"{
                    self.boxed("java/util/Optional",self.field(handshake,&format!("{V_HANDSHAKE}.serverAddress")))?
                }else{self.virtual_call(handshake,"getIntent","()Lcom/velocitypowered/api/network/HandshakeIntent;",&[])?}
            }
            (V_INITIAL,"getVirtualHost")=>self.boxed("java/util/Optional",self.field(this,"host"))?,
            (V_INITIAL,"getProtocolVersion")=>self.field(this,"protocolVersion"),
            (V_INITIAL|super::players::INBOUND,"getRemoteAddress"|"isActive") if self.vm.heap.class(this)?==V_INITIAL=>{
                let connection=self.field(this,&format!("{V_INITIAL}.connection"));
                if m.name=="isActive"{(!self.virtual_call(connection,"isClosed","()Z",&[])?.truth()).into()}
                else{self.virtual_call(connection,m.name,m.descriptor,args)?}
            }
            (V_CONNECTION,"<init>")=>{self.put(this,&format!("{V_CONNECTION}.channel"),first()?)?;Null}
            (V_CONNECTION,"channelRead")=>{
                let packet=arg(args,1)?;
                let handler=self.field(this,"session");
                let descriptor=format!("(L{};)Z",self.vm.heap.class(packet)?);
                if handler!=Null{
                    if self.is_instance(packet,"com/velocitypowered/proxy/protocol/MinecraftPacket")?{
                        if self.override_call(handler,"handle",&descriptor,&[packet])?.is_some_and(Value::truth)
                            ||self.override_call(handler,"handleGeneric","(Lcom/velocitypowered/proxy/protocol/MinecraftPacket;)V",&[packet])?.is_some(){
                            return Ok(Some(Null));
                        }
                    }else if self.is_instance(packet,"io/netty/buffer/ByteBuf")?&&self.override_call(handler,"handleUnknown","(Lio/netty/buffer/ByteBuf;)V",&[packet])?.is_some(){
                        return Ok(Some(Null));
                    }
                }
                self.virtual_call(first()?,"fireChannelRead","(Ljava/lang/Object;)Lio/netty/channel/ChannelHandlerContext;",&[packet])?;
                Null
            }
            (V_HANDSHAKE_SESSION,"getStateForProtocol")=>match first()?.int()?{
                1=>self.velocity_constant(super::protocol::STATE,"STATUS")?,
                2|3=>self.velocity_constant(super::protocol::STATE,"LOGIN")?,
                _=>Null,
            },
            (V_PLAY,"<init>")=>{
                self.put(this,"server",first()?)?;
                self.put(this,"player",arg(args,1)?)?;
                self.put(this,"spawned",false.into())?;
                Null
            }
            (V_HANDSHAKE|V_HELLO,"<init>")=>Null,
            (V_HANDSHAKE|V_HELLO|super::encryption::RESPONSE|super::registry::RESPAWN|super::protocol::STATUS_REQUEST|super::protocol::STATUS_RESPONSE|super::protocol::STATUS_PING|super::codecs::MESSAGE|super::codecs::LOGIN_MESSAGE,"handle")=>{
                let descriptor=format!("(L{};)Z",m.class);
                self.override_call(first()?,"handle",&descriptor,&[this])?.unwrap_or(false.into())
            }
            (V_HANDSHAKE,"setServerAddress")=>{self.put(this,&format!("{V_HANDSHAKE}.serverAddress"),first()?)?;Null}
            (V_HELLO,"getUsername")=>self.field(this,"username"),
            (V_CONNECTION,"getChannel")=>self.field(this,&format!("{V_CONNECTION}.channel")),
            (V_CONNECTION,"eventLoop"|"flush"|"close"|"isClosed"|"write"|"delayedWrite"|"closeWith")=>{
                let channel=self.field(this,&format!("{V_CONNECTION}.channel"));
                match m.name{
                    "eventLoop"=>self.virtual_call(channel,"eventLoop","()Lio/netty/channel/EventLoop;",&[])?,
                    "isClosed"=>(!self.virtual_call(channel,"isOpen","()Z",&[])?.truth()).into(),
                    "flush"=>{self.virtual_call(channel,"flush","()Lio/netty/channel/Channel;",&[])?;Null}
                    name=>{
                        let mut result=Null;
                        if name!="close"{
                            let write=if name=="delayedWrite"{"write"}else{"writeAndFlush"};
                            result=self.virtual_call(channel,write,"(Ljava/lang/Object;)Lio/netty/channel/ChannelFuture;",&[first()?])?;
                        }
                        if matches!(name,"close"|"closeWith"){self.virtual_call(channel,"close","()Lio/netty/channel/ChannelFuture;",&[])?;}
                        if m.result()=="V"{Null}else{result}
                    }
                }
            }
            (V_CONNECTION,"getRemoteAddress")=>{
                let network=self.field(this,"network");
                if network==Null{self.virtual_call(self.field(this,&format!("{V_CONNECTION}.channel")),"remoteAddress","()Ljava/net/SocketAddress;",&[])?}
                else{self.connection_address(network,None)?}
            }
            (V_CONNECTION,"getState")=>{
                let state=self.field(this,"state");
                if state==Null{self.velocity_constant(super::protocol::STATE,"HANDSHAKE")?}else{state}
            }
            (V_CONNECTION,"setState"|"setType"|"setAssociation"|"setProtocolVersion")|(V_HANDSHAKE,"setProtocolVersion")=>{
                let key=match m.name{"setState"=>"state","setType"=>"type","setAssociation"=>"association",_=>"protocolVersion"};
                self.put(this,key,first()?)?;
                Null
            }
            (V_CONNECTION,"getAssociation"|"getType")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (V_CONNECTION,"setActiveSessionHandler"|"addSessionHandler")=>{
                let state=first()?;
                let key=format!("handler.{}",self.text(state)?);
                if let Some(&handler)=args.get(1){self.put(this,&key,handler)?;}
                let handler=self.field(this,&key);
                if handler!=Null&&m.name=="setActiveSessionHandler"{
                    let old=self.field(this,"session");
                    if old!=Null{self.override_call(old,"deactivated","()V",&[])?;}
                    self.put(this,"state",state)?;
                    self.put(this,"session",handler)?;
                    self.override_call(handler,"activated","()V",&[])?;
                }
                if m.result()=="Z"{(handler!=Null).into()}else{Null}
            }
            (V_HANDSHAKE,"getServerAddress")=>self.field(this,&format!("{V_HANDSHAKE}.serverAddress")),
            (V_HANDSHAKE,"getPort")=>self.field(this,"port"),
            (V_HANDSHAKE,"getNextStatus"|"getNextState")=>self.field(this,"next"),
            (V_CONNECTION,"getActiveSessionHandler")=>self.field(this,"session"),
            _=>return Ok(None)
        }))
    }
}

const B_PACKET:&str="net/md_5/bungee/protocol/PacketWrapper";
const B_HANDSHAKE:&str="net/md_5/bungee/protocol/packet/Handshake";
const B_HELLO:&str="net/md_5/bungee/protocol/packet/LoginRequest";

impl Execution<'_>{
    pub(in crate::api) fn proxy_packet(&mut self,network:Value,packet:Value)->Result<Value>{
        let handshake=self.vm.heap.class(packet)?==crate::api::packets::channel::INTENTION;
        let velocity=self.vm.plugins[self.owner].info.platform==crate::Platform::Velocity;
        let ty=match (velocity,handshake){
            (true,true)=>V_HANDSHAKE,(true,false)=>V_HELLO,
            (false,true)=>B_HANDSHAKE,(false,false)=>B_HELLO,
        };
        let value=self.new_object(ty)?;
        if handshake{
            let host=self.field(packet,"hostName");
            if velocity{self.put(value,&format!("{V_HANDSHAKE}.serverAddress"),host)?;}else{self.put(value,"host",host)?;}
            if velocity{
                let inbound=self.new_object(V_INITIAL)?;
                self.put(inbound,&format!("{V_INITIAL}.connection"),self.field(network,"velocity"))?;
                self.put(inbound,&format!("{V_INITIAL}.handshake"),value)?;
                self.put(network,"inbound",inbound)?;
                let version=self.velocity_version(self.field(packet,"protocolVersion").int()?)?;
                let connection=self.field(network,"velocity");
                for object in [inbound,value,connection]{
                    if object!=Value::Null{self.put(object,"protocolVersion",version)?;}
                }
                let port=self.field(packet,"port");
                self.put(value,"port",port)?;
                let next=match self.text(self.field(packet,"intention"))?{"STATUS"=>1,"TRANSFER"=>3,_=>2};
                self.put(value,"next",Value::Int(next))?;
                let address=self.unresolved_socket(host,port)?;
                self.put(inbound,"host",address)?;
            }
        }else{
            self.put(value,"username",self.field(packet,"name"))?;
            let connection=self.field(network,"velocity");
            if velocity&&connection!=Value::Null&&matches!(self.vm.heap.class(self.field(connection,"session")).ok(),None|Some(V_HANDSHAKE_SESSION)){
                let session=self.new_object(V_LOGIN)?;
                self.put(session,&format!("{V_LOGIN}.forceKeyAuthentication"),self.server()?.settings().enforce_secure_profile.into())?;
                let state=self.velocity_constant(super::protocol::STATE,"LOGIN")?;
                self.put(connection,"state",state)?;
                self.put(connection,"session",session)?;
            }
        }
        let wrapper=if velocity{value}else{
            let wrapper=self.new_object(B_PACKET)?;
            self.put(wrapper,&format!("{B_PACKET}.packet"),value)?;
            wrapper
        };
        self.put(wrapper,"sourcePacket",packet)?;
        Ok(wrapper)
    }

    pub(in crate::api) fn unwrap_proxy_packet(&mut self,wrapper:Value)->Result<Value>{
        let source=self.field(wrapper,"sourcePacket");
        if source==Value::Null{return Ok(wrapper);}
        if self.vm.heap.class(source)?==crate::api::packets::channel::INTENTION{
            let host=if self.vm.heap.class(wrapper)?==B_PACKET{
                self.field(self.field(wrapper,&format!("{B_PACKET}.packet")),"host")
            }else{self.field(wrapper,&format!("{V_HANDSHAKE}.serverAddress"))};
            self.put(source,"hostName",host)?;
            let version=self.field(wrapper,"protocolVersion");
            if version!=Value::Null&&self.text(version)?!="UNKNOWN"{
                let protocol=self.virtual_call(version,"getProtocol","()I",&[])?;
                self.put(source,"protocolVersion",protocol)?;
            }
        }
        Ok(source)
    }
}
