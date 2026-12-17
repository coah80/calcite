use super::class::{Build, Code};
use ristretto_classfile::attributes::Instruction::*;

const CHANNEL: &str = "io/netty/channel/Channel";
const FUTURE: &str = "io/netty/channel/ChannelFuture";
const PIPELINE: &str = "io/netty/channel/ChannelPipeline";
const LISTENER: &str = "net/minecraft/server/network/ServerConnectionListener";
const SERVER: &str = "net/minecraft/server/MinecraftServer";
const BOOTSTRAP: &str = "io/netty/bootstrap/ServerBootstrap";
const FIELD: &str = "java/lang/reflect/Field";

fn field(b: &mut Code<'_>, name: &str) -> Build<()> {
    b.op(Dup);
    b.invoke("java/lang/Object", "getClass", "()Ljava/lang/Class;")?;
    b.text(name)?;
    b.invoke(
        "java/lang/Class",
        "getDeclaredField",
        &format!("(Ljava/lang/String;)L{FIELD};"),
    )?;
    b.op(Dup);
    b.op(Iconst_1);
    b.invoke(FIELD, "setAccessible", "(Z)V")?;
    b.op(Swap);
    b.invoke(FIELD, "get", "(Ljava/lang/Object;)Ljava/lang/Object;")
}

pub(super) fn bind(b: &mut Code<'_>) -> Build<()> {
    super::tcp::bootstrap(b, BOOTSTRAP, "io.netty.channel.local.LocalServerChannel")?;
    b.static_call(SERVER, "getServer", &format!("()L{SERVER};"))?;
    b.invoke(SERVER, "getConnection", &format!("()L{LISTENER};"))?;
    field(b, "channels")?;
    b.cast("java/util/List")?;
    b.op(Iconst_0);
    b.interface("java/util/List", "get", "(I)Ljava/lang/Object;", 2)?;
    b.cast(FUTURE)?;
    b.interface(FUTURE, "channel", &format!("()L{CHANNEL};"), 1)?;
    b.interface(CHANNEL, "pipeline", &format!("()L{PIPELINE};"), 1)?;
    b.interface(PIPELINE, "last", "()Lio/netty/channel/ChannelHandler;", 1)?;
    field(b, "childHandler")?;
    b.cast("io/netty/channel/ChannelInitializer")?;
    b.invoke(
        BOOTSTRAP,
        "childHandler",
        &format!("(Lio/netty/channel/ChannelHandler;)L{BOOTSTRAP};"),
    )?;
    b.get_static(
        "io/netty/channel/local/LocalAddress",
        "ANY",
        "Lio/netty/channel/local/LocalAddress;",
    )?;
    b.invoke(
        "io/netty/bootstrap/AbstractBootstrap",
        "bind",
        &format!("(Ljava/net/SocketAddress;)L{FUTURE};"),
    )?;
    b.interface(FUTURE, "channel", &format!("()L{CHANNEL};"), 1)?;
    b.interface(CHANNEL, "localAddress", "()Ljava/net/SocketAddress;", 1)?;
    b.op(Astore_1);
    Ok(())
}
