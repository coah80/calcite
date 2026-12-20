use super::Change;
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use crate::{Plugins,Sender,Server};

pub(super) const PLACE:&str="org/bukkit/event/block/BlockPlaceEvent";
pub(super) const EXP:&str="org/bukkit/event/block/BlockExpEvent";
pub(super) const BREAK:&str="org/bukkit/event/block/BlockBreakEvent";

#[derive(Clone,Copy,Default)]
pub struct BlockHooks {
    pub breaking:bool,
    pub placing:bool,
    pub interacting:bool,
}

pub struct Placement{
    pub world:usize,
    pub pos:[i32;3],
    pub against:[i32;3],
    pub partner:Option<([i32;3],crate::BlockState)>,
    pub block:crate::BlockState,
    pub offhand:bool,
}

#[derive(Clone,Copy)]
pub struct BlockDrops {
    pub items:bool,
    pub experience:i32,
}

impl Plugins{
    pub fn block_hooks(&self)->BlockHooks{
        BlockHooks{breaking:self.listens(BREAK),placing:self.listens(PLACE),interacting:self.listens(super::interact::EVENT)}
    }
    pub fn cancel_placement(&mut self,server:&mut dyn Server,id:u128,placement:Placement)->bool{
        if !self.listens(PLACE){return false;}
        let class=if placement.partner.is_some(){super::events::smp::MULTI}else{PLACE};
        let allow=self.event(server,class,|exec,event|{
            exec.set_block_event(event,id,placement.world,placement.pos)?;
            let block=exec.field(event,"block");
            let replaced=exec.snapshot(block,super::worlds::SNAPSHOT)?;
            if let Some((pos,_))=&placement.partner{exec.multi_states(event,block,replaced,*pos)?;}
            let against=exec.block_object(exec.field(block,"world"),placement.against)?;
            let (hand,item)=exec.held_item(id,placement.offhand)?;
            if item==Value::Null{return Ok(false);}
            exec.put(event,"replaced",replaced)?;
            exec.put(event,"against",against)?;
            exec.put(event,"item",item)?;
            exec.put(event,"hand",hand)?;
            exec.put(event,"build",true.into())?;
            exec.vm.bindings.placement=Some(placement);
            Ok(exec.fire_checked(event)?&&!exec.cancelled(event)&&exec.field(event,"build").truth())
        });
        self.bindings.placement=None;
        !allow
    }

    pub fn break_block(&mut self,server:&mut dyn Server,id:u128,level:usize,pos:[i32;3],experience:i32)->Change<BlockDrops>{
        if !self.listens(BREAK){return Change::Keep;}
        self.event(server,BREAK,|exec,event|{
            exec.set_block_event(event,id,level,pos)?;
            exec.put(event,"items",true.into())?;
            exec.put(event,"experience",Value::Int(experience))?;
            if !exec.fire_checked(event)?||exec.cancelled(event){return Ok(None);}
            Ok(Some(BlockDrops{
                items:exec.field(event,"items").truth(),
                experience:exec.field(event,"experience").int()?.max(0),
            }))
        }).map_or(Change::Cancel,Change::Replace)
    }
}

impl Execution<'_>{
    pub(super) fn set_block_event(&mut self,event:Value,id:u128,level:usize,pos:[i32;3])->Result<()>{
        let player=self.sender(Sender::Player(id))?;
        let world=self.world_value(level)?;
        let block=self.block_object(world,pos)?;
        self.put(event,"player",player)?;
        self.put(event,"block",block)
    }

    pub(super) fn block_event_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==super::signs::CHANGE{
            match m.name{
                "getSide"=>return Ok(Some(self.field(this,"side"))),
                "getLines"|"getLine"|"setLine"|"line"|"lines"=>return self.sign_api(m,this,args),
                _=>{}
            }
        }
        let result=match m.name{
            "<init>" if m.class==PLACE=>{
                for (i,key) in ["block","replaced","against","item","player","build"].into_iter().enumerate(){
                    self.put(this,key,arg(args,i)?)?;
                }
                let hand=if let Some(&hand)=args.get(6){hand}else{self.named("org/bukkit/inventory/EquipmentSlot","HAND")?};
                self.put(this,"hand",hand)?;
                Value::Null
            }
            "<init>" if m.class==EXP=>{
                self.put(this,"block",arg(args,0)?)?;
                self.put(this,"experience",arg(args,1)?)?;
                Value::Null
            }
            "<init>" if m.class==BREAK=>{
                self.put(this,"block",arg(args,0)?)?;
                self.put(this,"player",arg(args,1)?)?;
                self.put(this,"items",true.into())?;
                self.put(this,"experience",Value::Int(0))?;
                Value::Null
            }
            "getBlockPlaced"=>self.field(this,"block"),
            "getBlockAgainst"=>self.field(this,"against"),
            "getBlockReplacedState"=>self.field(this,"replaced"),
            "getItemInHand"=>self.field(this,"item"),
            "getHand"=>self.field(this,"hand"),
            "canBuild"=>self.field(this,"build"),
            "setBuild"=>{
                self.put(this,"build",arg(args,0)?)?;
                Value::Null
            }
            "isDropItems"=>self.field(this,"items"),
            "getExpToDrop"=>self.field(this,"experience"),
            "setDropItems"|"setExpToDrop"=>{
                self.put(this,if m.name=="setDropItems"{"items"}else{"experience"},arg(args,0)?)?;
                Value::Null
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
