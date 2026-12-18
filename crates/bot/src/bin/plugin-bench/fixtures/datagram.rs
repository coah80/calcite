use std::net::{Ipv4Addr,UdpSocket};
use std::path::Path;
use std::time::Duration;
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,PLUGIN};
use super::super::Server;

const HANDLER:&str="example/DatagramReceiver";
const ADAPTER:&str="io/netty/channel/ChannelInboundHandlerAdapter";
const GROUP:&str="io/netty/channel/nio/NioEventLoopGroup";
const BOOTSTRAP:&str="io/netty/bootstrap/Bootstrap";
const ABSTRACT:&str="io/netty/bootstrap/AbstractBootstrap";
const CHANNEL:&str="io/netty/channel/Channel";
const FUTURE:&str="io/netty/channel/ChannelFuture";
const DATAGRAM:&str="io/netty/channel/socket/DatagramPacket";
const CTX:&str="io/netty/channel/ChannelHandlerContext";
const ADDRESS:&str="java/net/InetSocketAddress";

pub(super) fn receiver(connected:bool)->Build<Class>{
    let mut class=Class::new(HANDLER,ADAPTER,&[])?;
    class.constructor(ADAPTER)?;
    class.method("channelRead",&format!("(L{CTX};Ljava/lang/Object;)V"),None,|b|{
        b.op(Aload_1);
        if connected{
            b.op(Aload_2);
        }else{
            b.new_object(DATAGRAM)?;
            b.op(Aload_2);
            b.cast(DATAGRAM)?;
            b.invoke(DATAGRAM,"content","()Lio/netty/buffer/ByteBuf;")?;
            b.op(Aload_2);
            b.cast(DATAGRAM)?;
            b.invoke(DATAGRAM,"sender",&format!("()L{ADDRESS};"))?;
            b.init(DATAGRAM,&format!("(Lio/netty/buffer/ByteBuf;L{ADDRESS};)V"))?;
        }
        b.interface(CTX,"writeAndFlush",&format!("(Ljava/lang/Object;)L{FUTURE};"),2)?;
        b.op(Pop);
        b.op(Return);
        Ok(())
    })?;
    Ok(class)
}

pub(super) fn include_transport(jar:&Path,source:&Path,nethernet:bool)->Build<()>{
    let file=std::fs::OpenOptions::new().read(true).write(true).open(jar)?;
    let mut archive=zip::ZipWriter::new_append(file)?;
    let mut library=zip::ZipArchive::new(std::fs::File::open(source)?)?;
    for i in 0..library.len(){
        let entry=library.by_index(i)?;
        let name=entry.name()?;
        if (name.starts_with("org/cloudburstmc/netty/")||nethernet&&["tel/schich/libdatachannel/","org/jose4j/","com/google/gson/","io/netty/handler/codec/http/"].iter().any(|p|name.starts_with(p)))&&name.ends_with(".class"){
            archive.raw_copy_file(entry)?;
        }
    }
    archive.finish()?;
    Ok(())
}

pub fn run(dir:&Path,transport:Option<&Path>)->Build<()>{
    let bootstrap=if transport.is_some(){"io/netty/bootstrap/ServerBootstrap"}else{BOOTSTRAP};
    let mut class=Class::new("example/Datagrams",PLUGIN,&[])?;
    class.constructor(PLUGIN)?;
    class.method("onEnable","()V",None,|b|{
        b.new_object(bootstrap)?;
        b.init(bootstrap,"()V")?;
        b.new_object(GROUP)?;
        b.init(GROUP,"()V")?;
        b.invoke(ABSTRACT,"group",&format!("(Lio/netty/channel/EventLoopGroup;)L{ABSTRACT};"))?;
        b.text("io.netty.channel.socket.nio.NioDatagramChannel")?;
        b.static_call("java/lang/Class","forName","(Ljava/lang/String;)Ljava/lang/Class;")?;
        if transport.is_some(){
            let factory="org/cloudburstmc/netty/channel/raknet/RakChannelFactory";
            b.static_call(factory,"server",&format!("(Ljava/lang/Class;)L{factory};"))?;
            b.invoke(ABSTRACT,"channelFactory",&format!("(Lio/netty/channel/ChannelFactory;)L{ABSTRACT};"))?;
        }else{
            b.invoke(ABSTRACT,"channel",&format!("(Ljava/lang/Class;)L{ABSTRACT};"))?;
        }
        b.new_object(HANDLER)?;
        b.init(HANDLER,"()V")?;
        if transport.is_some(){
            b.invoke(bootstrap,"childHandler",&format!("(Lio/netty/channel/ChannelHandler;)L{bootstrap};"))?;
        }else{
            b.invoke(ABSTRACT,"handler",&format!("(Lio/netty/channel/ChannelHandler;)L{ABSTRACT};"))?;
        }
        b.op(Dup);
        b.invoke(ABSTRACT,"register",&format!("()L{FUTURE};"))?;
        b.interface(FUTURE,"syncUninterruptibly",&format!("()L{FUTURE};"),1)?;
        b.interface(FUTURE,"channel",&format!("()L{CHANNEL};"),1)?;
        b.op(Dup);
        b.op(Astore_2);
        b.op(Dup);
        b.interface(CHANNEL,"close",&format!("()L{FUTURE};"),1)?;
        b.op(Pop);
        b.interface(CHANNEL,"closeFuture",&format!("()L{FUTURE};"),1)?;
        b.interface(FUTURE,"syncUninterruptibly",&format!("()L{FUTURE};"),1)?;
        b.op(Pop);
        if transport.is_none(){
            b.console(|b|{
                b.op(Aload_2);
                b.static_call("io/netty/buffer/Unpooled","buffer","()Lio/netty/buffer/ByteBuf;")?;
                b.interface(CHANNEL,"write",&format!("(Ljava/lang/Object;)L{FUTURE};"),2)?;
                b.interface(FUTURE,"cause","()Ljava/lang/Throwable;",1)?;
                b.invoke("java/lang/Object","getClass","()Ljava/lang/Class;")?;
                b.invoke("java/lang/Class","getName","()Ljava/lang/String;")
            })?;
        }
        b.new_object(ADDRESS)?;
        b.text("127.0.0.1")?;
        b.op(Iconst_0);
        b.init(ADDRESS,"(Ljava/lang/String;I)V")?;
        b.invoke(ABSTRACT,"bind",&format!("(Ljava/net/SocketAddress;)L{FUTURE};"))?;
        b.interface(FUTURE,"syncUninterruptibly",&format!("()L{FUTURE};"),1)?;
        b.interface(FUTURE,"channel",&format!("()L{CHANNEL};"),1)?;
        b.interface(CHANNEL,"localAddress","()Ljava/net/SocketAddress;",1)?;
        b.cast(ADDRESS)?;
        b.invoke(ADDRESS,"getPort","()I")?;
        b.op(Istore_1);
        b.console(|b|{
            b.text("Bound UDP port ")?;
            b.op(Iload_1);
            b.static_call("java/lang/Integer","toString","(I)Ljava/lang/String;")?;
            b.invoke("java/lang/String","concat","(Ljava/lang/String;)Ljava/lang/String;")
        })?;
        b.op(Return);
        Ok(())
    })?;
    let jar=class.jar_with(dir,"paper-plugin.yml","name: Datagrams\nmain: example.Datagrams\nversion: '1'\napi-version: '1.21'\n",vec![receiver(transport.is_some())?])?;
    if let Some(source)=transport{include_transport(&jar,source,false)?;}
    let mut server=Server::start(&[jar],&[],&[])?;
    server.validate()?;
    if transport.is_none()&&!server.has("java.nio.channels.ClosedChannelException"){return Err("missing closed write failure".into());}
    let port=server.message_suffix("Bound UDP port ").ok_or("missing bound port")?.parse::<u16>()?;
    if port==0{return Err("ephemeral UDP port not assigned".into());}
    let exchange=if transport.is_some(){
        use super::super::raknet;
        raknet::transport_ping(port)?;
        let mut client=server.with_connection(|_|raknet::connected::Connection::connect(port).map_err(|e|e.to_string()))?;
        for len in [32,4096]{
            let mut data=vec![254;len];
            getrandom::fill(&mut data[1..]).map_err(|e|e.to_string())?;
            client.send(&data)?;
            let reply=server.with_connection(|_|client.receive(std::time::Instant::now()+Duration::from_secs(5)).map_err(|e|e.to_string()))?;
            if reply.as_deref()!=Some(&data[..]){return Err("RakNet echo payload changed or timed out".into());}
        }
        client.send(&[21])?;
        server.wait(Duration::from_millis(250))?;
        Ok(())
    }else{echo(port)};
    server.stop()?;
    server.validate()?;
    exchange?;
    UdpSocket::bind((Ipv4Addr::LOCALHOST,port))?;
    let mode=if transport.is_some(){"cloudburst"}else{"datagram"};
    println!("fixture\t{mode}\tpass");
    Ok(())
}

fn echo(port:u16)->Build<()>{
    let socket=UdpSocket::bind((Ipv4Addr::LOCALHOST,0))?;
    socket.connect((Ipv4Addr::LOCALHOST,port))?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    for n in [1,32,4096]{
        let mut payload=vec![0;n];
        getrandom::fill(&mut payload).map_err(|e|e.to_string())?;
        socket.send(&payload)?;
        let mut reply=vec![0;n+1];
        let received=socket.recv(&mut reply)?;
        if reply[..received]!=payload{return Err("UDP payload changed".into());}
    }
    Ok(())
}
