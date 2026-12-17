use std::path::Path;

use ristretto_classfile::attributes::Instruction::*;

use super::class::{Build,Class,Code};

const JOIN:&str="org/bukkit/event/player/PlayerJoinEvent";
const BUKKIT:&str="org/bukkit/Bukkit";
const BAR:&str="org/bukkit/boss/BossBar";
const BOSS:&str="net/kyori/adventure/bossbar/BossBar";
const AUDIENCE:&str="net/kyori/adventure/audience/Audience";

fn key(body:&mut Code<'_>)->Build<()>{
    body.text("example:goal")?;
    body.static_call("org/bukkit/NamespacedKey","fromString","(Ljava/lang/String;)Lorg/bukkit/NamespacedKey;")
}

fn get(body:&mut Code<'_>)->Build<()>{
    key(body)?;
    body.static_call(BUKKIT,"getBossBar","(Lorg/bukkit/NamespacedKey;)Lorg/bukkit/boss/KeyedBossBar;")
}

fn player(body:&mut Code<'_>)->Build<()>{
    body.op(Aload_1);
    body.invoke(JOIN,"getPlayer","()Lorg/bukkit/entity/Player;")
}

fn keyed(body:&mut Code<'_>)->Build<()>{
    get(body)?;
    body.static_call("java/util/Objects","isNull","(Ljava/lang/Object;)Z")?;
    body.op(Iconst_1);
    body.if_equal(|body|{
        key(body)?;
        body.text("Build")?;
        body.get_static("org/bukkit/boss/BarColor","GREEN","Lorg/bukkit/boss/BarColor;")?;
        body.get_static("org/bukkit/boss/BarStyle","SEGMENTED_10","Lorg/bukkit/boss/BarStyle;")?;
        body.op(Iconst_1);
        body.array("org/bukkit/boss/BarFlag")?;
        body.op(Dup);
        body.op(Iconst_0);
        body.get_static("org/bukkit/boss/BarFlag","CREATE_FOG","Lorg/bukkit/boss/BarFlag;")?;
        body.op(Aastore);
        body.static_call(BUKKIT,"createBossBar","(Lorg/bukkit/NamespacedKey;Ljava/lang/String;Lorg/bukkit/boss/BarColor;Lorg/bukkit/boss/BarStyle;[Lorg/bukkit/boss/BarFlag;)Lorg/bukkit/boss/KeyedBossBar;")?;
        body.op(Dconst_1);
        body.op(Iconst_2);
        body.op(I2d);
        body.op(Ddiv);
        body.interface(BAR,"setProgress","(D)V",3)
    })?;
    get(body)?;
    player(body)?;
    body.interface(BAR,"addPlayer","(Lorg/bukkit/entity/Player;)V",2)
}

fn transient(body:&mut Code<'_>)->Build<()>{
    body.text("Welcome")?;
    body.static_interface("net/kyori/adventure/text/Component","text","(Ljava/lang/String;)Lnet/kyori/adventure/text/TextComponent;")?;
    body.op(Fconst_1);
    body.get_static("net/kyori/adventure/bossbar/BossBar$Color","BLUE","Lnet/kyori/adventure/bossbar/BossBar$Color;")?;
    body.get_static("net/kyori/adventure/bossbar/BossBar$Overlay","PROGRESS","Lnet/kyori/adventure/bossbar/BossBar$Overlay;")?;
    body.static_interface(BOSS,"bossBar","(Lnet/kyori/adventure/text/Component;FLnet/kyori/adventure/bossbar/BossBar$Color;Lnet/kyori/adventure/bossbar/BossBar$Overlay;)Lnet/kyori/adventure/bossbar/BossBar;")?;
    body.op(Astore_2);
    player(body)?;
    body.op(Aload_2);
    body.interface(AUDIENCE,"showBossBar","(Lnet/kyori/adventure/bossbar/BossBar;)V",2)?;
    body.op(Aload_2);
    body.op(Fconst_0);
    body.interface(BOSS,"progress","(F)Lnet/kyori/adventure/bossbar/BossBar;",2)?;
    body.get_static("net/kyori/adventure/bossbar/BossBar$Flag","PLAY_BOSS_MUSIC","Lnet/kyori/adventure/bossbar/BossBar$Flag;")?;
    body.interface(BOSS,"addFlag","(Lnet/kyori/adventure/bossbar/BossBar$Flag;)Lnet/kyori/adventure/bossbar/BossBar;",2)?;
    body.op(Pop);
    player(body)?;
    body.op(Aload_2);
    body.interface(AUDIENCE,"hideBossBar","(Lnet/kyori/adventure/bossbar/BossBar;)V",2)
}

pub fn run(dir:&Path)->Build<()>{
    let mut class=Class::listener("example/Bars")?;
    class.handler(JOIN,|body|{
        keyed(body)?;
        transient(body)
    })?;
    let jar=class.jar(dir,"plugin.yml","name: Bars\nmain: example.Bars\nversion: '1'\napi-version: '1.21'\n")?;
    super::super::play(&[jar],&[],&[
        "join Sam",
        "expect Sam boss bar added Build progress 0.5 color 3 overlay 2 flags 4",
        "expect Sam boss bar added Welcome progress 1 color 1 overlay 0 flags 0",
        "expect Sam boss bar progress 0",
        "expect Sam boss bar flags 2",
        "expect Sam boss bar removed",
        "console bossbar set example:goal value 75",
        "expect Sam boss bar progress 0.75",
        "console bossbar set example:goal color yellow",
        "expect Sam boss bar style 4 2",
        "join Alex",
        "expect Alex boss bar added Build progress 0.75 color 4 overlay 2 flags 4",
        "reject Sam boss bar added Welcome",
        "quit Sam",
        "quit Alex",
        "restart",
        "join Alex",
        "expect Alex boss bar added Build progress 0.75 color 4 overlay 2 flags 4",
        "console bossbar remove example:goal",
        "expect Alex boss bar removed",
        "quit Alex",
    ])?;
    println!("fixture\tbars\tpass");
    Ok(())
}
