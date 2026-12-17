use crate::{Location,Plugins,Sender,Server};
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

pub(super) const BASE:&str="io/papermc/paper/event/player/AbstractRespawnEvent";
pub(super) const BEFORE:&str="org/bukkit/event/player/PlayerRespawnEvent";
pub(super) const AFTER:&str="com/destroystokyo/paper/event/player/PlayerPostRespawnEvent";
const REASON:&str="org/bukkit/event/player/PlayerRespawnEvent$RespawnReason";
const FLAG:&str="org/bukkit/event/player/PlayerRespawnEvent$RespawnFlag";

#[derive(Clone,Copy)]
pub struct Respawn{
    pub destination:Location,
    pub bed:bool,
    pub anchor:bool,
    pub missing:bool,
    pub credits:bool,
}

impl Plugins{
    pub fn player_respawn(&mut self,server:&mut dyn Server,id:u128,spawn:Respawn,post:bool)->Location{
        self.bindings.events.positions.remove(&id);
        self.event(server,if post{AFTER}else{BEFORE},|exec,event|{
            let player=exec.sender(Sender::Player(id))?;
            let destination=exec.location_object(spawn.destination,None)?;
            let reason=exec.enum_value(REASON,if spawn.credits{"END_PORTAL"}else{"DEATH"})?;
            exec.initialize_respawn(event,&[player,destination,spawn.bed.into(),spawn.anchor.into(),spawn.missing.into(),reason])?;
            exec.fire(event)?;
            exec.event_location(exec.field(event,"respawnLocation")).map(Some)
        }).unwrap_or(spawn.destination)
    }
}

impl Execution<'_>{
    fn initialize_respawn(&mut self,event:Value,args:&[Value])->Result<()>{
        self.put(event,"player",arg(args,0)?)?;
        self.put(event,"respawnLocation",arg(args,1)?)?;
        self.put(event,"bed",arg(args,2)?)?;
        self.put(event,"anchor",args.get(3).copied().unwrap_or(false.into()))?;
        self.put(event,"missing",args.get(4).copied().unwrap_or(false.into()))?;
        let reason=match args.get(5){Some(&reason)=>reason,None=>self.enum_value(REASON,"PLUGIN")?};
        self.put(event,"reason",reason)
    }

    pub(super) fn respawn_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "<init>"=>{self.initialize_respawn(this,args)?;Value::Null}
            "getRespawnLocation"|"getRespawnedLocation"=>self.field(this,"respawnLocation"),
            "setRespawnLocation" if m.class==BEFORE=>{
                let target=arg(args,0)?;
                self.event_location(target)?;
                self.put(this,"respawnLocation",target)?;
                Value::Null
            }
            "isBedSpawn"=>self.field(this,"bed"),
            "isAnchorSpawn"=>self.field(this,"anchor"),
            "isMissingRespawnBlock"=>self.field(this,"missing"),
            "getRespawnReason"=>self.field(this,"reason"),
            "getRespawnFlags"=>{
                let end=self.text(self.field(this,"reason"))?=="END_PORTAL";
                let mut flags=Vec::new();
                for (enabled,name) in [(self.field(this,"bed").truth(),"BED_SPAWN"),(self.field(this,"anchor").truth(),"ANCHOR_SPAWN"),(end,"END_PORTAL")]{
                    if enabled{flags.push(self.enum_value(FLAG,name)?);}
                }
                self.set(flags)?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
