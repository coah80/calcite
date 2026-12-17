use std::path::Path;
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,Code};

const INTERACT:&str="org/bukkit/event/player/PlayerInteractEntityEvent";
const AT:&str="org/bukkit/event/player/PlayerInteractAtEntityEvent";
const ATTACK:&str="io/papermc/paper/event/player/PrePlayerAttackEntityEvent";
const DEATH:&str="org/bukkit/event/entity/EntityDeathEvent";
const DAMAGE:&str="org/bukkit/event/entity/EntityDamageByEntityEvent";
const LIVING:&str="org/bukkit/entity/LivingEntity";
const DAMAGEABLE:&str="org/bukkit/entity/Damageable";
const ENTITY:&str="org/bukkit/entity/Entity";
const LIST:&str="java/util/List";
const ITEM:&str="org/bukkit/inventory/ItemStack";

fn kind(body:&mut Code<'_>)->Build<()>{
    body.op(Aload_1);
    body.invoke(DEATH,"getEntity",&format!("()L{LIVING};"))?;
    body.interface(ENTITY,"getType","()Lorg/bukkit/entity/EntityType;",1)?;
    body.invoke("java/lang/Enum","name","()Ljava/lang/String;")
}

fn clicks(class:&mut Class)->Build<()>{
    class.handler(INTERACT,|body|{
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(INTERACT,"getHand","()Lorg/bukkit/inventory/EquipmentSlot;")?;
            body.invoke("java/lang/Enum","name","()Ljava/lang/String;")
        })?;
        body.cancel()
    })?;
    class.handler(AT,|body|{
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(AT,"getClickedPosition","()Lorg/bukkit/util/Vector;")?;
            body.invoke("org/bukkit/util/Vector","getY","()D")?;
            body.static_call("java/lang/Double","toString","(D)Ljava/lang/String;")
        })?;
        body.op(Aload_1);
        body.invoke(INTERACT,"getRightClicked",&format!("()L{ENTITY};"))?;
        body.cast(LIVING)?;
        body.op(Bipush(8));
        body.op(I2d);
        body.interface(DAMAGEABLE,"setHealth","(D)V",3)?;
        body.log("touched a living entity")
    })?;
    class.handler(ATTACK,|body|{
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(ATTACK,"getAttacked",&format!("()L{ENTITY};"))?;
            body.cast(LIVING)?;
            body.interface(DAMAGEABLE,"getHealth","()D",1)?;
            body.static_call("java/lang/Double","toString","(D)Ljava/lang/String;")
        })?;
        body.cancel()?;
        body.log("blocked melee")
    })?;
    class.handler(DAMAGE,|body|body.log("damage from entity"))
}

fn drops(class:&mut Class)->Build<()>{
    class.handler(DEATH,|body|{
        body.console(kind)?;
        kind(body)?;
        body.text("COW")?;
        body.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")?;
        body.op(Iconst_1);
        body.if_equal(|body|{
            body.op(Aload_1);
            body.op(Bipush(6));
            body.op(I2d);
            body.invoke(DEATH,"setReviveHealth","(D)V")?;
            body.cancel()?;
            body.log("revived cow")?;
            body.op(Return);
            Ok(())
        })?;
        body.op(Aload_1);
        body.invoke(DEATH,"getDrops",&format!("()L{LIST};"))?;
        body.op(Dup);
        body.interface(LIST,"clear","()V",1)?;
        body.new_object(ITEM)?;
        body.get_static("org/bukkit/Material","GOLD_INGOT","Lorg/bukkit/Material;")?;
        body.op(Iconst_3);
        body.init(ITEM,"(Lorg/bukkit/Material;I)V")?;
        body.interface(LIST,"add","(Ljava/lang/Object;)Z",2)?;
        body.op(Pop);
        body.op(Aload_1);
        body.op(Bipush(9));
        body.invoke(DEATH,"setDroppedExp","(I)V")?;
        body.op(Aload_1);
        body.op(Iconst_0);
        body.invoke(DEATH,"setShouldPlayDeathSound","(Z)V")?;
        body.log("replaced loot")
    })
}

pub fn run(dir:&Path)->Build<()>{
    let mut class=Class::listener("example/Mobs")?;
    clicks(&mut class)?;
    drops(&mut class)?;
    let jar=class.jar(dir,"paper-plugin.yml","name: Mobs\nmain: example.Mobs\nversion: '1'\napi-version: '1.21'\n")?;
    super::super::play(&[jar],&[],&[
        "join Sam",
        "console tp Sam 10.5 -60 10.5",
        "console summon minecraft:cow 10.5 -60 12.5 {NoAI:1b}",
        "expect Sam entity added minecraft:cow",
        "Sam interact minecraft:cow",
        "expect console [Mobs] HAND",
        "expect console touched a living entity",
        "Sam offhand minecraft:cow",
        "expect console [Mobs] OFF_HAND",
        "Sam attack minecraft:cow",
        "expect console blocked melee",
        "expect console [Mobs] 8.0",
        "reject console damage from entity",
        "console damage @e[type=cow,limit=1] 30 minecraft:player_attack by Sam",
        "expect console damage from entity",
        "expect console revived cow",
        "wait 1100",
        "reject Sam entity removed minecraft:cow",
        "Sam attack minecraft:cow",
        "expect console [Mobs] 6.0",
        "console summon minecraft:pig 10.5 -60 14.5 {NoAI:1b}",
        "expect Sam entity added minecraft:pig",
        "console damage @e[type=pig,limit=1] 30 minecraft:player_attack by Sam",
        "expect console [Mobs] PIG",
        "expect console replaced loot",
        "expect Sam entity added minecraft:item",
        "expect Sam entity added minecraft:experience_orb",
        "reject Sam sound minecraft:entity.pig.death",
        "expect Sam entity removed minecraft:pig",
        "console data get entity @e[type=item,limit=1] Item",
        "expect console minecraft:gold_ingot",
        "expect console count: 3",
        "quit Sam",
    ])?;
    println!("fixture\tmobs\tpass");
    Ok(())
}
