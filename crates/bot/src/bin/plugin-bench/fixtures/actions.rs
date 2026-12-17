use std::path::Path;

use ristretto_classfile::attributes::Instruction::*;

use super::class::{Build,Class,Code};

const MOVE:&str="org/bukkit/event/player/PlayerMoveEvent";
const TELEPORT:&str="org/bukkit/event/player/PlayerTeleportEvent";
const KICK:&str="org/bukkit/event/player/PlayerKickEvent";
const QUIT:&str="org/bukkit/event/player/PlayerQuitEvent";
const RESPAWN:&str="org/bukkit/event/player/PlayerRespawnEvent";
const POST:&str="com/destroystokyo/paper/event/player/PlayerPostRespawnEvent";
const CHANGE:&str="org/bukkit/event/player/PlayerChangedWorldEvent";
const SPRINT:&str="org/bukkit/event/player/PlayerToggleSprintEvent";
const FLIGHT:&str="org/bukkit/event/player/PlayerToggleFlightEvent";
const SLOT:&str="org/bukkit/event/player/PlayerItemHeldEvent";
const LOCATION:&str="org/bukkit/Location";

fn log_reason(body:&mut Code<'_>,class:&str,get:&str,kind:&str)->Build<()>{
    body.console(|body|{
        body.op(Aload_1);
        body.invoke(class,get,&format!("()L{class}${kind};"))?;
        body.invoke("java/lang/Enum","name","()Ljava/lang/String;")
    })
}

fn move_handlers(class:&mut Class)->Build<()>{
    class.handler(MOVE,|body|{
        body.op(Aload_1);
        body.invoke(MOVE,"hasChangedBlock","()Z")?;
        body.op(Iconst_1);
        body.if_equal(|body|{
            body.log("crossed a block")?;
            body.cancel()
        })
    })?;
    class.handler(TELEPORT,|body|{
        log_reason(body,TELEPORT,"getCause","TeleportCause")?;
        for x in [35,36]{
            body.op(Aload_1);
            body.invoke(TELEPORT,"getTo","()Lorg/bukkit/Location;")?;
            body.invoke(LOCATION,"getBlockX","()I")?;
            body.op(Bipush(x));
            body.if_equal(|body|{
                if x==35{return body.cancel();}
                body.op(Aload_1);
                body.invoke(TELEPORT,"getTo","()Lorg/bukkit/Location;")?;
                body.op(Bipush(11));
                body.op(I2d);
                body.invoke(LOCATION,"setX","(D)V")
            })?;
        }
        Ok(())
    })?;
    class.handler(CHANGE,|body|{
        body.console(|body|{
            body.op(Aload_1);
            body.invoke(CHANGE,"getFrom","()Lorg/bukkit/World;")?;
            body.interface("org/bukkit/World","getName","()Ljava/lang/String;",1)
        })
    })?;
    for (event,get,want,log) in [(FLIGHT,"isFlying",1,"flight attempt"),(SPRINT,"isSprinting",1,"started sprint"),(SLOT,"getNewSlot",3,"slot change")]{
        class.handler(event,|body|{
            body.op(Aload_1);
            body.invoke(event,get,if event==SLOT{"()I"}else{"()Z"})?;
            body.op(Bipush(want));
            body.if_equal(|body|{
                body.log(log)?;
                body.cancel()
            })
        })?;
    }
    Ok(())
}

fn session_handlers(class:&mut Class)->Build<()>{
    class.handler(RESPAWN,|body|{
        log_reason(body,RESPAWN,"getRespawnReason","RespawnReason")?;
        body.op(Aload_1);
        body.op(Aload_1);
        body.invoke(RESPAWN,"getRespawnLocation","()Lorg/bukkit/Location;")?;
        for (axis,value) in [("setX",13),("setY",-60),("setZ",14)]{
            body.op(Dup);
            body.op(Bipush(value));
            body.op(I2d);
            body.invoke(LOCATION,axis,"(D)V")?;
        }
        body.invoke(RESPAWN,"setRespawnLocation","(Lorg/bukkit/Location;)V")
    })?;
    class.handler(POST,|body|body.log("finished respawning"))?;
    class.handler(KICK,|body|{
        log_reason(body,KICK,"getCause","Cause")?;
        body.op(Aload_1);
        body.invoke(KICK,"getReason","()Ljava/lang/String;")?;
        body.text("hold")?;
        body.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")?;
        body.op(Iconst_1);
        body.if_equal(|body|body.cancel())?;
        for (name,text) in [("setReason","return later"),("setLeaveMessage","took a break")]{
            body.op(Aload_1);
            body.text(text)?;
            body.invoke(KICK,name,"(Ljava/lang/String;)V")?;
        }
        Ok(())
    })?;
    class.handler(QUIT,|body|log_reason(body,QUIT,"getReason","QuitReason"))
}

pub fn run(dir:&Path)->Build<()>{
    let mut class=Class::listener("example/Actions")?;
    move_handlers(&mut class)?;
    session_handlers(&mut class)?;
    let jar=class.jar(dir,"plugin.yml","name: Actions\nmain: example.Actions\nversion: '1'\napi-version: '1.21'\n")?;
    super::super::play(&[jar],&[],&[
        "join Sam",
        "console gamemode creative Sam",
        "console tp Sam 10.5 -60 10.5",
        "expect Sam position 10.50 -60.00 10.50",
        "expect console COMMAND",
        "Sam move 11.5 -60 10.5",
        "expect console crossed a block",
        "expect Sam position 10.50 -60.00 10.50",
        "Sam slot 3",
        "expect console slot change",
        "expect Sam held slot 0",
        "Sam sprint",
        "expect console started sprint",
        "Sam fly",
        "expect console flight attempt",
        "expect Sam flying false allowed true",
        "console tp Sam 35 -60 9",
        "expect Sam position 10.50 -60.00 10.50",
        "reject Sam position 35.00",
        "console tp Sam 36 -60 9",
        "expect Sam position 11.00 -60.00 9.50",
        "console execute in minecraft:the_nether run tp Sam 1 110 3",
        "expect console world",
        "expect Sam position 1.50 110.00 3.50",
        "console kill Sam",
        "expect Sam health 0",
        "Sam respawn",
        "expect console DEATH",
        "expect console finished respawning",
        "expect Sam position 13.00 -60.00 14.00",
        "console kick Sam hold",
        "expect console KICK_COMMAND",
        "Sam /list",
        "expect Sam Sam",
        "join Alex",
        "kick Sam leave",
        "expect status return later",
        "expect console KICKED",
        "expect Alex took a break",
        "quit Alex",
        "expect console DISCONNECTED",
    ])?;
    println!("fixture\tactions\tpass");
    Ok(())
}
