use super::super::Server;
use super::{
    class::{Build, Class, PLUGIN},
    datagram,
};
use ristretto_classfile::attributes::Instruction::*;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;

pub fn run(dir: &Path, source: &Path) -> Build<()> {
    let mut class = Class::new("example/Nether", PLUGIN, &[])?;
    class.constructor(PLUGIN)?;
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port();
    class.method("onEnable","()V",None,|b|{
        let bootstrap="io/netty/bootstrap/ServerBootstrap";
        let group="io/netty/channel/nio/NioEventLoopGroup";
        let builder="org/cloudburstmc/netty/channel/nethernet/signaling/NetherNetHTTPServerSignaling$Builder";
        let identity="org/cloudburstmc/netty/util/nethernet/OperatorIdentity";
        let trust="org/cloudburstmc/netty/util/nethernet/TokenTrust";
        let handler="example/DatagramReceiver";
        let address="java/net/InetSocketAddress";
        let future="io/netty/channel/ChannelFuture";
        b.static_call("org/cloudburstmc/netty/channel/nethernet/NetherNetNative","initialize","()V")?;
        b.new_object(bootstrap)?;
        b.init(bootstrap,"()V")?;
        b.new_object(group)?;
        b.init(group,"()V")?;
        b.invoke(bootstrap,"group",&format!("(Lio/netty/channel/EventLoopGroup;)L{bootstrap};"))?;
        b.new_object(builder)?;
        b.init(builder,"()V")?;
        b.new_object("java/io/File")?;
        b.op(Aload_0);
        b.invoke(PLUGIN,"getDataFolder","()Ljava/io/File;")?;
        b.text("identity.pem")?;
        b.init("java/io/File","(Ljava/io/File;Ljava/lang/String;)V")?;
        b.text("localhost")?;
        b.static_call(identity,"fromPemOrCreate",&format!("(Ljava/io/File;Ljava/lang/String;)L{identity};"))?;
        b.invoke(builder,"setIdentity",&format!("(L{identity};)L{builder};"))?;
        b.get_static(trust,"ANY",&format!("L{trust};"))?;
        b.invoke(builder,"setTokenTrust",&format!("(L{trust};)L{builder};"))?;
        b.op(Iconst_0);
        b.invoke(builder,"setRequiresTls",&format!("(Z)L{builder};"))?;
        b.op(Iconst_1);
        b.invoke(builder,"setIceOnLocalPort",&format!("(Z)L{builder};"))?;
        let pong="org/cloudburstmc/netty/channel/nethernet/signaling/PongData";
        let settings=format!("{pong}$Builder");
        b.new_object(&settings)?;
        b.init(&settings,"()V")?;
        b.text("2259")?;
        b.static_call("java/lang/Integer","parseInt","(Ljava/lang/String;)I")?;
        b.invoke(&settings,"setProtocol",&format!("(I)L{settings};"))?;
        b.invoke(&settings,"build",&format!("()L{pong};"))?;
        b.invoke(builder,"setMotd",&format!("(L{pong};)L{builder};"))?;
        b.invoke(builder,"build","()Lorg/cloudburstmc/netty/channel/nethernet/signaling/NetherNetHTTPServerSignaling;")?;
        b.static_call("org/cloudburstmc/netty/channel/nethernet/NetherNetChannelFactory","server","(Lorg/cloudburstmc/netty/channel/nethernet/signaling/NetherNetServerSignaling;)Lio/netty/channel/ChannelFactory;")?;
        b.invoke(bootstrap,"channelFactory",&format!("(Lio/netty/channel/ChannelFactory;)L{bootstrap};"))?;
        b.new_object(handler)?;
        b.init(handler,"()V")?;
        b.invoke(bootstrap,"childHandler",&format!("(Lio/netty/channel/ChannelHandler;)L{bootstrap};"))?;
        b.new_object(address)?;
        b.text("127.0.0.1")?;
        b.text(&port.to_string())?;
        b.static_call("java/lang/Integer","parseInt","(Ljava/lang/String;)I")?;
        b.init(address,"(Ljava/lang/String;I)V")?;
        b.invoke(bootstrap,"bind",&format!("(Ljava/net/SocketAddress;)L{future};"))?;
        b.interface(future,"syncUninterruptibly",&format!("()L{future};"),1)?;
        b.op(Pop);
        b.log("NetherNet bound")?;
        b.op(Return);
        Ok(())
    })?;
    let jar = class.jar_with(
        dir,
        "paper-plugin.yml",
        "name: Nether\nmain: example.Nether\nversion: '1'\napi-version: '1.21'\n",
        vec![datagram::receiver(true)?],
    )?;
    datagram::include_transport(&jar, source, true)?;
    let mut server = Server::start(&[jar], &[], &[])?;
    server.validate()?;
    if !server.has("NetherNet bound") {
        return Err("NetherNet did not bind".into());
    }
    let key = super::super::bedrock::crypto::generate()?;
    let mut conn = server.with_connection(|_| {
        super::super::nethernet::Connection::connect(port, "Sam", &key, port)
            .map_err(|e| e.to_string())
    })?;
    let mut data = vec![0; 32768];
    getrandom::fill(&mut data)?;
    conn.send(&data)?;
    let reply = server.with_connection(|_| {
        conn.receive(std::time::Instant::now() + std::time::Duration::from_secs(8))
            .map_err(|e| e.to_string())
    })?;
    if reply.as_deref() != Some(&data[..]) {
        return Err("NetherNet echo changed".into());
    }
    conn.close()?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, port)) {
            Ok(_) => break,
            Err(e)
                if e.kind() == std::io::ErrorKind::AddrInUse
                    && std::time::Instant::now() < until =>
            {
                server.wait(std::time::Duration::from_millis(25))?
            }
            Err(e) => return Err(e.into()),
        }
    }
    server.stop()?;
    server.validate()?;
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    println!("fixture\tnethernet\tpass");
    Ok(())
}
