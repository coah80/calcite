use std::path::Path;
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,Code};

const DAMAGE:&str="org/bukkit/event/entity/EntityDamageEvent";
const ATTACK:&str="org/bukkit/event/entity/EntityDamageByEntityEvent";
const SOURCE:&str="org/bukkit/damage/DamageSource";
const DEATH:&str="org/bukkit/event/entity/EntityDeathEvent";
const LOSS:&str="org/bukkit/event/entity/PlayerDeathEvent";
const LIST:&str="java/util/List";
const PLAYER:&str="org/bukkit/entity/Player";
const COMPONENT:&str="net/kyori/adventure/text/Component";

fn source_name(body:&mut Code<'_>,event:&str)->Build<()>{
    body.console(|body|{
        body.op(Aload_1);
        body.invoke(event,"getDamageSource",&format!("()L{SOURCE};"))?;
        body.interface(SOURCE,"getDamageType","()Lorg/bukkit/damage/DamageType;",1)?;
        body.interface("org/bukkit/damage/DamageType","getKey","()Lorg/bukkit/NamespacedKey;",1)?;
        body.invoke("org/bukkit/NamespacedKey","toString","()Ljava/lang/String;")
    })
}

fn projectile(body: &mut Code<'_>) -> Build<()> {
    let projectile = "org/bukkit/entity/Projectile";
    let source = "org/bukkit/projectiles/ProjectileSource";
    body.op(Aload_1);
    body.invoke(DAMAGE, "getCause", "()Lorg/bukkit/event/entity/EntityDamageEvent$DamageCause;")?;
    body.invoke("java/lang/Enum", "name", "()Ljava/lang/String;")?;
    body.text("PROJECTILE")?;
    body.invoke("java/lang/String", "equals", "(Ljava/lang/Object;)Z")?;
    body.op(Iconst_1);
    body.if_equal(|body| {
        body.op(Aload_1);
        body.invoke(ATTACK, "getDamager", "()Lorg/bukkit/entity/Entity;")?;
        body.cast(projectile)?;
        body.op(Astore_2);
        body.console(|body| {
            body.op(Aload_2);
            body.interface(projectile, "getShooter", &format!("()L{source};"), 1)?;
            body.cast(PLAYER)?;
            body.interface(PLAYER, "getName", "()Ljava/lang/String;", 1)
        })?;
        body.op(Aload_2);
        body.op(Aload_1);
        body.invoke(DAMAGE, "getEntity", "()Lorg/bukkit/entity/Entity;")?;
        body.cast(source)?;
        body.interface(projectile, "setShooter", &format!("(L{source};)V"), 2)?;
        body.console(|body| {
            body.op(Aload_2);
            body.interface(projectile, "getOwnerUniqueId", "()Ljava/util/UUID;", 1)?;
            body.invoke("java/util/UUID", "toString", "()Ljava/lang/String;")
        })?;
        body.op(Aload_2);
        body.op(Aconst_null);
        body.interface(projectile, "setShooter", &format!("(L{source};)V"), 2)?;
        body.console(|body| {
            body.op(Aload_2);
            body.interface(projectile, "getShooter", &format!("()L{source};"), 1)?;
            body.static_call("java/lang/String", "valueOf", "(Ljava/lang/Object;)Ljava/lang/String;")
        })
    })
}

fn player_status(class: &mut Class) -> Build<()> {
    class.handler("org/bukkit/event/player/PlayerCommandPreprocessEvent", |body| {
        body.text("Sam")?;
        body.static_call("org/bukkit/Bukkit", "getPlayerExact", &format!("(Ljava/lang/String;)L{PLAYER};"))?;
        body.op(Astore_2);
        body.console(|body| {
            body.op(Aload_2);
            body.interface(PLAYER, "getWorld", "()Lorg/bukkit/World;", 1)?;
            body.interface("org/bukkit/World", "getName", "()Ljava/lang/String;", 1)
        })?;
        body.console(|body| {
            body.op(Aload_2);
            body.interface(PLAYER, "getLocation", "()Lorg/bukkit/Location;", 1)?;
            body.invoke("org/bukkit/Location", "getX", "()D")?;
            body.static_call("java/lang/Double", "toString", "(D)Ljava/lang/String;")
        })?;
        body.console(|body| {
            body.op(Aload_2);
            body.interface(PLAYER, "isDead", "()Z", 1)?;
            body.static_call("java/lang/Boolean", "toString", "(Z)Ljava/lang/String;")
        })?;
        body.console(|body| {
            body.op(Aload_2);
            body.interface(PLAYER, "getHealth", "()D", 1)?;
            body.static_call("java/lang/Double", "toString", "(D)Ljava/lang/String;")
        })
    })
}

fn hits(class:&mut Class)->Build<()>{
    class.handler(DAMAGE,|body|{
        source_name(body,DAMAGE)?;
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(DAMAGE,"getCause","()Lorg/bukkit/event/entity/EntityDamageEvent$DamageCause;")?;
            body.invoke("java/lang/Enum","name","()Ljava/lang/String;")
        })?;
        body.op(Aload_1);
        body.invoke(DAMAGE,"getDamage","()D")?;
        body.op(D2i);
        body.op(Iconst_4);
        body.if_equal(|body|body.cancel())
    })?;
    class.handler(ATTACK,|body|{
        projectile(body)?;
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(ATTACK,"getDamager","()Lorg/bukkit/entity/Entity;")?;
            body.interface("org/bukkit/entity/Entity","getName","()Ljava/lang/String;",1)
        })?;
        body.op(Aload_1);
        body.op(Iconst_2);
        body.op(I2d);
        body.invoke(DAMAGE,"setDamage","(D)V")?;
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(DAMAGE,"getFinalDamage","()D")?;
            body.static_call("java/lang/Double","toString","(D)Ljava/lang/String;")
        })
    })
}

fn deaths(class:&mut Class)->Build<()>{
    class.handler(DEATH,|body|body.log("entity death"))?;
    class.handler(LOSS,|body|{
        source_name(body,LOSS)?;
        body.op(Aload_1);
        body.invoke(LOSS,"getEntity",&format!("()L{PLAYER};"))?;
        body.interface(PLAYER,"getName","()Ljava/lang/String;",1)?;
        body.text("Alex")?;
        body.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")?;
        body.op(Iconst_1);
        body.if_equal(|body|{
            body.op(Aload_1);
            body.op(Bipush(11));
            body.op(I2d);
            body.invoke(DEATH,"setReviveHealth","(D)V")?;
            body.cancel()?;
            body.log("revived Alex")?;
            body.op(Return);
            Ok(())
        })?;
        body.op(Aload_1);
        body.invoke(LOSS,"getItemsToKeep",&format!("()L{LIST};"))?;
        body.op(Aload_1);
        body.invoke(DEATH,"getDrops",&format!("()L{LIST};"))?;
        body.op(Iconst_0);
        body.interface(LIST,"remove","(I)Ljava/lang/Object;",2)?;
        body.interface(LIST,"add","(Ljava/lang/Object;)Z",2)?;
        body.op(Pop);
        body.op(Aload_1);
        body.op(Bipush(7));
        body.invoke(LOSS,"setNewLevel","(I)V")?;
        body.op(Aload_1);
        body.op(Iconst_0);
        body.invoke(DEATH,"setDroppedExp","(I)V")?;
        body.op(Aload_1);
        body.text("Sam lost a round")?;
        body.invoke(LOSS,"setDeathMessage","(Ljava/lang/String;)V")?;
        body.op(Aload_1);
        body.text("Try again")?;
        body.static_interface(COMPONENT,"text","(Ljava/lang/String;)Lnet/kyori/adventure/text/TextComponent;")?;
        body.invoke(LOSS,"deathScreenMessageOverride",&format!("(L{COMPONENT};)V"))
    })
}

pub fn run(dir:&Path)->Build<()>{
    let mut class=Class::listener("example/Combat")?;
    hits(&mut class)?;
    deaths(&mut class)?;
    player_status(&mut class)?;
    let jar=class.jar(dir,"plugin.yml","name: Combat\nmain: example.Combat\nversion: '1'\napi-version: '1.21'\n")?;
    super::super::play(&[jar],&[],&[
        "join Sam",
        "join Alex",
        "console give Sam diamond 3",
        "expect Sam inventory 36 minecraft:diamond x3",
        "console give Sam emerald 2",
        "expect Sam inventory 37 minecraft:emerald x2",
        "console experience set Sam 13 levels",
        "expect Sam experience level 13",
        "wait 3200",
        "console damage Sam 4",
        "expect console minecraft:generic",
        "expect console Target is invulnerable to the given damage type",
        "console data get entity Sam Health",
        "expect console Sam has the following entity data: 20.0f",
        "console damage Sam 5 minecraft:player_attack by Alex",
        "expect console minecraft:player_attack",
        "expect console ENTITY_ATTACK",
        "expect console [Combat] Alex",
        "expect console [Combat] 2.0",
        "expect Sam health 18",
        "console kill Alex",
        "expect console entity death",
        "expect console revived Alex",
        "expect Alex health 11",
        "reject Alex death screen",
        "console tp Sam 0.5 -60 0.5",
        "console tp Alex 6.5 -60 1.5",
        "wait 1200",
        "console summon arrow 2 -59 0.5 {Motion:[-2.0d,0.0d,0.0d],Owner:[I;911420254,-1002291781,-1572026395,1561302938]}",
        "expect console [Combat] Alex",
        "expect console [Combat] f532bcd7-7c7f-3a67-b540-4530d9614222",
        "expect console [Combat] null",
        "console kill Sam",
        "expect console [Combat] KILL",
        "expect console [Combat] minecraft:generic_kill",
        "expect console entity death",
        "expect Sam death screen Try again",
        "expect Alex Sam lost a round",
        "expect Sam health 0",
        "wait 1800",
        "Alex /list",
        "expect console [Combat] world",
        "expect console [Combat] 0.5",
        "expect console [Combat] true",
        "expect console [Combat] 0.0",
        "Sam respawn",
        "await Sam experience level 7",
        "expect Sam inventory 36 minecraft:diamond x3",
        "reject Sam inventory 37 minecraft:emerald",
        "Alex /list",
        "expect console [Combat] world",
        "expect console [Combat] false",
        "expect console [Combat] 20.0",
        "quit Sam",
        "quit Alex",
    ])?;
    println!("fixture\tcombat\tpass");
    Ok(())
}
