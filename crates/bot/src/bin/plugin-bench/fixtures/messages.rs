use std::path::{Path,PathBuf};
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,Code,PLUGIN,PLAYER};

const MESSENGER:&str="org/bukkit/plugin/messaging/Messenger";
const INCOMING:&str="org/bukkit/plugin/messaging/PluginMessageListener";
const OUTGOING:&str="com/google/common/io/ByteArrayDataOutput";
const BUNGEE:&str="BungeeCord";
const VELOCITY:&str="com/velocitypowered/api/event/connection/PluginMessageEvent";
const WATERFALL:&str="net/md_5/bungee/api/event/PluginMessageEvent";
const FORWARD:&str="com/velocitypowered/api/event/connection/PluginMessageEvent$ForwardResult";
const REGISTRAR:&str="com/velocitypowered/api/proxy/messages/ChannelRegistrar";
const KEY:&str="com/velocitypowered/api/proxy/messages/MinecraftChannelIdentifier";
const CHANNEL:&str="com/velocitypowered/api/proxy/messages/ChannelIdentifier";
const GATE:&str="example:gate";
const ECHO:&str="example:echo";
const REPLY:&str="example:reply";
const PUBLIC:&str="example:public";
const B_PLUGIN:&str="net/md_5/bungee/api/plugin/Plugin";
const PROXY:&str="net/md_5/bungee/api/ProxyServer";

fn send(body:&mut Code<'_>)->Build<()>{
    body.interface(PLAYER,"sendPluginMessage","(Lorg/bukkit/plugin/Plugin;Ljava/lang/String;[B)V",4)
}

fn backend(dir:&Path)->Build<PathBuf>{
    let mut class=Class::new("example/Backend",PLUGIN,&[INCOMING])?;
    class.constructor(PLUGIN)?;
    class.method("onEnable","()V",None,|body|{
        body.static_call("org/bukkit/Bukkit","getMessenger",&format!("()L{MESSENGER};"))?;
        body.op(Astore_1);
        for channel in [GATE,ECHO,BUNGEE]{
            body.op(Aload_1);
            body.op(Aload_0);
            body.text(channel)?;
            body.op(Aload_0);
            body.interface(MESSENGER,"registerIncomingPluginChannel",&format!("(Lorg/bukkit/plugin/Plugin;Ljava/lang/String;L{INCOMING};)Lorg/bukkit/plugin/messaging/PluginMessageListenerRegistration;"),4)?;
            body.op(Pop);
        }
        for channel in [REPLY,PUBLIC,BUNGEE]{
            body.op(Aload_1);
            body.op(Aload_0);
            body.text(channel)?;
            body.interface(MESSENGER,"registerOutgoingPluginChannel","(Lorg/bukkit/plugin/Plugin;Ljava/lang/String;)V",3)?;
        }
        body.op(Return);
        Ok(())
    })?;
    class.method("onPluginMessageReceived",&format!("(Ljava/lang/String;L{PLAYER};[B)V"),None,|body|{
        body.op(Aload_2);
        body.text("backend ")?;
        body.op(Aload_1);
        body.invoke("java/lang/String","concat","(Ljava/lang/String;)Ljava/lang/String;")?;
        body.interface(PLAYER,"sendMessage","(Ljava/lang/String;)V",2)?;
        for channel in [REPLY,PUBLIC]{
            body.op(Aload_2);
            body.op(Aload_0);
            body.text(channel)?;
            body.op(Aload_3);
            send(body)?;
        }
        body.op(Return);
        Ok(())
    })?;
    class.method("onCommand","(Lorg/bukkit/command/CommandSender;Lorg/bukkit/command/Command;Ljava/lang/String;[Ljava/lang/String;)Z",None,|body|{
        body.op(Aload_1);
        body.cast(PLAYER)?;
        body.op(Aload_0);
        body.text(BUNGEE)?;
        body.static_call("com/google/common/io/ByteStreams","newDataOutput",&format!("()L{OUTGOING};"))?;
        body.op(Dup);
        body.op(Aload(4));
        body.op(Iconst_0);
        body.op(Aaload);
        body.interface(OUTGOING,"writeUTF","(Ljava/lang/String;)V",2)?;
        body.op(Dup);
        body.text("ALL")?;
        body.interface(OUTGOING,"writeUTF","(Ljava/lang/String;)V",2)?;
        body.interface(OUTGOING,"toByteArray","()[B",1)?;
        send(body)?;
        body.op(Iconst_1);
        body.op(Ireturn);
        Ok(())
    })?;
    class.jar(dir,"plugin.yml","name: example\nmain: example.Backend\nversion: '1'\napi-version: '1.21'\ncommands:\n  route: {}\n")
}

fn intercept(class:&mut Class,event:&str,annotation:&str)->Build<()>{
    class.method("route",&format!("(L{event};)V"),Some(annotation),|body|{
        body.op(Aload_1);
        if event==VELOCITY{
            body.static_call(FORWARD,"handled",&format!("()L{FORWARD};"))?;
            body.invoke(event,"setResult",&format!("(L{FORWARD};)V"))?;
        }else{
            body.op(Iconst_1);
            body.invoke(event,"setCancelled","(Z)V")?;
        }
        body.get_static("java/lang/System","out","Ljava/io/PrintStream;")?;
        body.text("intercepted ")?;
        body.new_object("java/lang/String")?;
        body.op(Aload_1);
        body.invoke(event,"getData","()[B")?;
        body.init("java/lang/String","([B)V")?;
        body.invoke("java/lang/String","concat","(Ljava/lang/String;)Ljava/lang/String;")?;
        body.invoke("java/io/PrintStream","println","(Ljava/lang/String;)V")?;
        body.op(Return);
        Ok(())
    })
}

fn velocity(dir:&Path)->Build<PathBuf>{
    let mut class=Class::new("example/Velocity","java/lang/Object",&[])?;
    class.method("<init>",&format!("(L{REGISTRAR};)V"),Some("com/google/inject/Inject"),|body|{
        body.op(Aload_0);
        body.init("java/lang/Object","()V")?;
        body.op(Aload_1);
        body.op(Iconst_2);
        body.array(CHANNEL)?;
        for (slot,key) in [(Iconst_0,GATE),(Iconst_1,REPLY)]{
            body.op(Dup);
            body.op(slot);
            body.text(key)?;
            body.static_call(KEY,"from",&format!("(Ljava/lang/String;)L{KEY};"))?;
            body.op(Aastore);
        }
        body.interface(REGISTRAR,"register",&format!("([L{CHANNEL};)V"),2)?;
        body.op(Return);
        Ok(())
    })?;
    intercept(&mut class,VELOCITY,"com/velocitypowered/api/event/Subscribe")?;
    class.jar(dir,"velocity-plugin.json",r#"{"id":"example","name":"Example","main":"example.Velocity","version":"1"}"#)
}

fn waterfall(dir:&Path)->Build<PathBuf>{
    let mut class=Class::new("example/Waterfall",B_PLUGIN,&["net/md_5/bungee/api/plugin/Listener"])?;
    class.constructor(B_PLUGIN)?;
    class.method("onEnable","()V",None,|body|{
        body.op(Aload_0);
        body.invoke(B_PLUGIN,"getProxy",&format!("()L{PROXY};"))?;
        for key in [GATE,REPLY]{
            body.op(Dup);
            body.text(key)?;
            body.invoke(PROXY,"registerChannel","(Ljava/lang/String;)V")?;
        }
        let manager="net/md_5/bungee/api/plugin/PluginManager";
        body.invoke(PROXY,"getPluginManager",&format!("()L{manager};"))?;
        body.op(Aload_0);
        body.op(Aload_0);
        body.invoke(manager,"registerListener",&format!("(L{B_PLUGIN};Lnet/md_5/bungee/api/plugin/Listener;)V"))?;
        body.op(Return);
        Ok(())
    })?;
    intercept(&mut class,WATERFALL,"net/md_5/bungee/event/EventHandler")?;
    class.jar(dir,"bungee.yml","name: example\nmain: example.Waterfall\nversion: '1'\n")
}

pub fn run(dir:&Path)->Build<()>{
    let backend=backend(dir)?;
    let velocity=velocity(dir)?;
    let waterfall=waterfall(dir)?;
    for proxy in [None,Some(velocity),Some(waterfall)]{
        let mut plugins=vec![backend.clone()];
        let mut steps=vec![
            "join Sam",
            "Sam payload minecraft:register example:reply",
            "Sam payload minecraft:register example:public",
            "Sam payload example:gate client",
        ];
        if let Some(jar)=proxy{
            plugins.push(jar);
            steps.extend(["expect console intercepted client","reject Sam backend example:gate"]);
        }else{
            steps.extend(["expect Sam backend example:gate","expect Sam payload example:reply 6 bytes client"]);
        }
        steps.extend(["Sam payload example:echo server","expect Sam backend example:echo","expect Sam payload example:public 6 bytes server"]);
        if plugins.len()==2{
            steps.extend(["expect console intercepted server","reject Sam payload example:reply"]);
        }
        steps.extend([
            "Sam payload bungeecord:main untrusted",
            "reject Sam backend BungeeCord",
            "Sam /route GetServer",
            "expect Sam backend BungeeCord",
            r"expect Sam payload example:public 20 bytes \0\tGetServer\0\u{7}Calcite",
            "join Alex",
            "Sam /route PlayerCount",
            r"expect Sam payload example:public 22 bytes \0\u{b}PlayerCount\0\u{3}ALL\0\0\0\u{2}",
            "quit Alex",
            "Sam /route PlayerCount",
            r"expect Sam payload example:public 22 bytes \0\u{b}PlayerCount\0\u{3}ALL\0\0\0\u{1}",
            "quit Sam",
        ]);
        super::super::play(&plugins,&[],&steps)?;
        println!("fixture\tmessages\tpass\t{}",plugins.last().and_then(|path|path.file_stem()).and_then(|s|s.to_str()).unwrap_or_default());
    }
    Ok(())
}
