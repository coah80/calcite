use crate::api::enums::SLOT;
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use crate::{Plugins,Sender,Server};

pub(super) const ATTACK:&str="io/papermc/paper/event/player/PrePlayerAttackEntityEvent";
pub(in crate::api) const INTERACT:&str="org/bukkit/event/player/PlayerInteractEntityEvent";
pub(in crate::api) const AT:&str="org/bukkit/event/player/PlayerInteractAtEntityEvent";
pub(super) const MANIPULATE:&str="org/bukkit/event/player/PlayerArmorStandManipulateEvent";

impl Plugins{
    pub fn pre_attack(&mut self,server:&mut dyn Server,player:u128,target:u128,will_attack:bool)->bool{
        self.event(server,ATTACK,|exec,event|{
            let player=exec.sender(Sender::Player(player))?;
            let target=exec.entity_value(target)?;
            if target==Value::Null{return Ok(true);}
            exec.init_attack(event,player,target,will_attack)?;
            exec.fire(event)?;
            Ok(exec.cancelled(event))
        })
    }

    pub fn interact_entity(&mut self,server:&mut dyn Server,player:u128,target:u128,offhand:bool,point:[f64;3])->bool{
        self.event(server,AT,|exec,event|{
            let player=exec.sender(Sender::Player(player))?;
            let target=exec.entity_value(target)?;
            if target==Value::Null{return Ok(true);}
            let position=exec.vector(point)?;
            let hand=exec.enum_value(SLOT,if offhand{"OFF_HAND"}else{"HAND"})?;
            exec.init_interaction(event,player,target,hand,position)?;
            Ok(!exec.fire_checked(event)?||exec.cancelled(event))
        })
    }
}

impl Execution<'_>{
    fn init_attack(&mut self,event:Value,player:Value,target:Value,will_attack:bool)->Result<()>{
        self.put(event,"player",player)?;
        self.put(event,"target",target)?;
        self.put(event,"willAttack",will_attack.into())?;
        self.put(event,"cancelled",(!will_attack).into())
    }

    fn init_interaction(&mut self,event:Value,player:Value,target:Value,hand:Value,position:Value)->Result<()>{
        self.put(event,"player",player)?;
        self.put(event,"target",target)?;
        self.put(event,"hand",hand)?;
        self.put(event,"clicked",position)
    }

    pub(super) fn entity_interaction_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let result=match (m.class,m.name){
            (ATTACK,"<init>")=>{
                self.init_attack(this,arg(args,0)?,arg(args,1)?,arg(args,2)?.truth())?;
                Value::Null
            }
            (INTERACT|AT,"<init>")=>{
                let at=m.class==AT;
                let hand=if let Some(&v)=args.get(if at{3}else{2}){v}else{self.enum_value(SLOT,"HAND")?};
                let position=if at{arg(args,2)?}else{Value::Null};
                self.init_interaction(this,arg(args,0)?,arg(args,1)?,hand,position)?;
                Value::Null
            }
            (ATTACK,"getAttacked")|(INTERACT|AT|MANIPULATE,"getRightClicked")=>self.field(this,"target"),
            (ATTACK,"willAttack")=>self.field(this,"willAttack"),
            (INTERACT|AT|MANIPULATE,"getHand")=>self.field(this,"hand"),
            (AT,"getClickedPosition")=>self.field(this,"clicked"),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
