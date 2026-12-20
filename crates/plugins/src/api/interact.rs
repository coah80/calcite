use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{Location,Plugins,Sender,Server};
use super::{enums::SLOT,events::RESULT};

pub(super) const EVENT:&str="org/bukkit/event/player/PlayerInteractEvent";
pub(super) const ACTION:&str="org/bukkit/event/block/Action";

#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub enum Use{
    Deny,
    #[default]
    Default,
    Allow,
}

#[derive(Clone,Copy,Default,Debug)]
pub struct Interaction{
    pub block:Use,
    pub item:Use,
}

impl Interaction{
    pub const CANCELLED:Self=Self{block:Use::Deny,item:Use::Deny};
}

#[derive(Clone,Copy)]
pub struct BlockHit{
    pub world:usize,
    pub block:[i32;3],
    pub face:[i32;3],
    pub cursor:Option<[f64;3]>,
}

pub struct Interact{
    pub left:bool,
    pub offhand:bool,
    pub hit:Option<BlockHit>,
}

impl Plugins{
    pub fn interact(&mut self,server:&mut dyn Server,id:u128,input:Interact)->Interaction{
        if !self.listens(EVENT){return Interaction::default();}
        self.event(server,EVENT,|exec,event|{
            let player=exec.sender(Sender::Player(id))?;
            let (hand,item)=exec.held_item(id,input.offhand)?;
            let (block,face,cursor)=if let Some(hit)=input.hit{
                let world=exec.world_value(hit.world)?;
                let block=exec.block_object(world,hit.block)?;
                let cursor=match hit.cursor{Some(location)=>exec.vector(location)?,None=>Value::Null};
                (block,exec.face(hit.face)?,cursor)
            }else{(Value::Null,exec.face([0;3])?,Value::Null)};
            let action=exec.enum_value(ACTION,match (input.left,input.hit.is_some()){
                (true,true)=>"LEFT_CLICK_BLOCK",
                (false,true)=>"RIGHT_CLICK_BLOCK",
                (true,false)=>"LEFT_CLICK_AIR",
                (false,false)=>"RIGHT_CLICK_AIR",
            })?;
            exec.prepare_interact(event,&[player,action,item,block,face,hand,cursor])?;
            if !exec.fire_checked(event)?{return Ok(None);}
            Ok(Some(Interaction{block:exec.event_use(event,"blockUse")?,item:exec.event_use(event,"itemUse")?}))
        }).unwrap_or(Interaction::CANCELLED)
    }
}

impl Execution<'_>{
    pub(super) fn held_item(&mut self,id:u128,offhand:bool)->Result<(Value,Value)>{
        let slot=if offhand{40}else{self.server()?.selected_slot(id)};
        let hand=self.enum_value(SLOT,if offhand{"OFF_HAND"}else{"HAND"})?;
        let item=match self.server()?.item(id,slot){
            Some(stack) if !stack.is_empty()=>self.item_value(stack)?,
            _=>Value::Null,
        };
        Ok((hand,item))
    }

    pub(super) fn prepare_interact(&mut self,event:Value,args:&[Value])->Result<()>{
        for (i,key) in ["player","action","item","block","face","hand","cursor"].into_iter().enumerate(){
            let value=if let Some(&value)=args.get(i){value}else if key=="hand"{self.enum_value(SLOT,"HAND")?}else{Value::Null};
            self.put(event,key,value)?;
        }
        let block=if self.field(event,"block")==Value::Null{"DENY"}else{"ALLOW"};
        let block=self.enum_value(RESULT,block)?;
        let item=self.enum_value(RESULT,"DEFAULT")?;
        self.put(event,"blockUse",block)?;
        self.put(event,"itemUse",item)
    }

    pub(in crate::api) fn event_use(&self,event:Value,key:&str)->Result<Use>{
        match self.text(self.field(event,key))?{
            "ALLOW"=>Ok(Use::Allow),
            "DEFAULT"=>Ok(Use::Default),
            "DENY"=>Ok(Use::Deny),
            _=>Err(Fault::new("java/lang/IllegalArgumentException","invalid interaction result")),
        }
    }

    pub(super) fn interact_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match m.name{
            "<init>"=>{self.prepare_interact(this,args)?;Null}
            "getAction"=>self.field(this,"action"),
            "getClickedBlock"=>self.field(this,"block"),
            "getBlockFace"=>self.field(this,"face"),
            "getHand"=>self.field(this,"hand"),
            "getItem"=>self.field(this,"item"),
            "hasBlock"=>(self.field(this,"block")!=Null).into(),
            "hasItem"=>(self.field(this,"item")!=Null).into(),
            "getMaterial"|"isBlockInHand"=>{
                let item=self.field(this,"item");
                let key=if item==Null{"minecraft:air"}else{self.item_data(item)?.kind.as_str()};
                if m.name=="getMaterial"{self.material(&key.to_owned())?}else{(item!=Null&&(self.vm.environment.entry_id)("minecraft:block",key).is_some()).into()}
            }
            "getClickedPosition"=>self.field(this,"cursor"),
            "getInteractionPoint"=>{
                let block=self.field(this,"block");
                let cursor=self.field(this,"cursor");
                if block==Null||cursor==Null{Null}else{
                    let world=self.level_index(self.field(block,"world"))?;
                    let pos=self.coordinates(block)?;
                    let cursor=self.coordinates(cursor)?;
                    let position=std::array::from_fn(|axis|pos[axis]+cursor[axis]);
                    self.location_object(Location{world,position,rotation:[0.;2]},None)?
                }
            }
            "useInteractedBlock"=>self.field(this,"blockUse"),
            "useItemInHand"=>self.field(this,"itemUse"),
            "setUseInteractedBlock"|"setUseItemInHand"=>{
                let key=if m.name=="setUseInteractedBlock"{"blockUse"}else{"itemUse"};
                let result=first()?;
                if self.vm.heap.class(result)?!=RESULT{return Err(Fault::new("java/lang/IllegalArgumentException","invalid result"));}
                self.put(this,key,result)?;
                Null
            }
            "isCancelled"=>(self.event_use(this,"blockUse")?==Use::Deny).into(),
            "setCancelled"=>{
                let cancel=first()?.truth();
                let result=self.enum_value(RESULT,if cancel{"DENY"}else{"DEFAULT"})?;
                for key in ["blockUse","itemUse"]{
                    if cancel||self.event_use(this,key)?==Use::Deny{self.put(this,key,result)?;}
                }
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
