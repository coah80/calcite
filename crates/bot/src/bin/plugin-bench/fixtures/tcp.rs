use super::super::Server;
use super::class::{Build, Class, Code, PLUGIN};
use calcite_protocol::{
    handshake::{Intent, Intention},
    status::Serverbound,
    write_varint,
};
use ristretto_classfile::attributes::Instruction::*;
use std::path::Path;
use std::time::{Duration, Instant};

const ADAPTER: &str = "io/netty/channel/ChannelInboundHandlerAdapter";
const RECEIVER: &str = "example/StatusReceiver";
const CTX: &str = "io/netty/channel/ChannelHandlerContext";
const BUF: &str = "io/netty/buffer/ByteBuf";
const BOOTSTRAP: &str = "io/netty/bootstrap/Bootstrap";
const BASE: &str = "io/netty/bootstrap/AbstractBootstrap";
const GROUP: &str = "io/netty/channel/nio/NioEventLoopGroup";

fn auto_read(b: &mut Code<'_>, enabled: bool) -> Build<()> {
    let channel = "io/netty/channel/Channel";
    let config = "io/netty/channel/ChannelConfig";
    b.console(|b| {
        b.text("TCP auto-read ")?;
        b.op(Aload_1);
        b.interface(CTX, "channel", &format!("()L{channel};"), 1)?;
        b.interface(channel, "config", &format!("()L{config};"), 1)?;
        b.op(if enabled { Iconst_1 } else { Iconst_0 });
        b.interface(config, "setAutoRead", &format!("(Z)L{config};"), 2)?;
        b.interface(config, "isAutoRead", "()Z", 1)?;
        b.static_call("java/lang/Boolean", "toString", "(Z)Ljava/lang/String;")?;
        b.invoke(
            "java/lang/String",
            "concat",
            "(Ljava/lang/String;)Ljava/lang/String;",
        )
    })
}

fn receiver() -> Build<Class> {
    let mut receiver = Class::new(RECEIVER, ADAPTER, &[])?;
    receiver.constructor(ADAPTER)?;
    let handshake = Intention {
        host: "localhost".into(),
        intent: Intent::Status,
        protocol_version: calcite_data::PROTOCOL_VERSION,
        port: 25565,
    };
    let packets = [
        handshake.encode().map_err(|e| format!("{e:?}"))?,
        Serverbound::StatusRequest.encode(),
        Serverbound::PingRequest(101).encode(),
    ];
    receiver.method("channelActive", &format!("(L{CTX};)V"), None, |b| {
        auto_read(b, false)?;
        b.op(Aload_1);
        b.interface(CTX, "read", &format!("()L{CTX};"), 1)?;
        b.op(Pop);
        for (index, packet) in packets.iter().enumerate() {
            let mut bytes = Vec::new();
            write_varint(&mut bytes, packet.len() as i32);
            bytes.extend(packet);
            b.op(Aload_1);
            b.static_call("io/netty/buffer/Unpooled", "buffer", &format!("()L{BUF};"))?;
            for byte in bytes {
                b.op(Bipush(byte as i8));
                b.invoke(BUF, "writeByte", &format!("(I)L{BUF};"))?;
            }
            let method = if index + 1 == packets.len() {
                "writeAndFlush"
            } else {
                "write"
            };
            b.interface(
                CTX,
                method,
                "(Ljava/lang/Object;)Lio/netty/channel/ChannelFuture;",
                2,
            )?;
            b.op(Pop);
        }
        b.op(Return);
        Ok(())
    })?;
    receiver.method(
        "channelRead",
        &format!("(L{CTX};Ljava/lang/Object;)V"),
        None,
        |b| {
            auto_read(b, true)?;
            b.console(|b| {
                b.op(Aload_2);
                b.cast(BUF)?;
                b.static_call(
                    "io/netty/buffer/ByteBufUtil",
                    "hexDump",
                    "(Lio/netty/buffer/ByteBuf;)Ljava/lang/String;",
                )
            })?;
            b.op(Aload_2);
            b.cast(BUF)?;
            b.invoke(BUF, "release", "()Z")?;
            b.op(Pop);
            b.op(Return);
            Ok(())
        },
    )?;
    for event in [
        "channelReadComplete",
        "channelInactive",
        "channelUnregistered",
    ] {
        receiver.method(event, &format!("(L{CTX};)V"), None, |b| {
            b.log(&format!("TCP {event}"))?;
            b.op(Return);
            Ok(())
        })?;
    }
    Ok(receiver)
}

pub fn run(dir: &Path) -> Build<()> {
    let mut plugin = Class::new("example/StatusClient", PLUGIN, &[])?;
    plugin.constructor(PLUGIN)?;
    plugin.method("onEnable", "()V", None, |b| {
        b.new_object(BOOTSTRAP)?;
        b.init(BOOTSTRAP, "()V")?;
        b.new_object(GROUP)?;
        b.init(GROUP, "()V")?;
        b.invoke(
            BASE,
            "group",
            &format!("(Lio/netty/channel/EventLoopGroup;)L{BASE};"),
        )?;
        b.text("io.netty.channel.socket.nio.NioSocketChannel")?;
        b.static_call(
            "java/lang/Class",
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
        )?;
        b.invoke(BASE, "channel", &format!("(Ljava/lang/Class;)L{BASE};"))?;
        b.new_object(RECEIVER)?;
        b.init(RECEIVER, "()V")?;
        b.invoke(
            BASE,
            "handler",
            &format!("(Lio/netty/channel/ChannelHandler;)L{BASE};"),
        )?;
        b.cast(BOOTSTRAP)?;
        b.text("127.0.0.1")?;
        b.static_call("org/bukkit/Bukkit", "getPort", "()I")?;
        b.invoke(
            BOOTSTRAP,
            "connect",
            "(Ljava/lang/String;I)Lio/netty/channel/ChannelFuture;",
        )?;
        b.op(Pop);
        b.op(Return);
        Ok(())
    })?;
    let jar = plugin.jar_with(
        dir,
        "paper-plugin.yml",
        "name: StatusClient\nmain: example.StatusClient\nversion: '1'\napi-version: '1.21'\n",
        vec![receiver()?],
    )?;
    let mut server = Server::start(&[jar], &[], &[])?;
    server.validate()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !server.has("TCP channelUnregistered") && Instant::now() < deadline {
        server.wait(Duration::from_millis(25))?;
    }
    server.stop()?;
    server.validate()?;
    for expected in [
        "TCP auto-read false",
        "TCP auto-read true",
        "2270726f746f636f6c223a",
        "TCP channelReadComplete",
        "TCP channelInactive",
        "TCP channelUnregistered",
    ] {
        if !server.has(expected) {
            return Err(format!("TCP client did not receive {expected}").into());
        }
    }
    println!("fixture\ttcp\tpass");
    Ok(())
}
