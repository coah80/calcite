use crate::{Location,Plugins,Sender,Server};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const ENTITY_TELEPORT:&str="org/bukkit/event/entity/EntityTeleportEvent";
pub(super) const MOVE:&str="org/bukkit/event/player/PlayerMoveEvent";
pub(super) const TELEPORT:&str="org/bukkit/event/player/PlayerTeleportEvent";
pub(super) const CHANGED:&str="org/bukkit/event/player/PlayerChangedWorldEvent";
pub(super) const SPRINT:&str="org/bukkit/event/player/PlayerToggleSprintEvent";
pub(super) const FLIGHT:&str="org/bukkit/event/player/PlayerToggleFlightEvent";
pub(super) const HELD:&str="org/bukkit/event/player/PlayerItemHeldEvent";
const CAUSE:&str="org/bukkit/event/player/PlayerTeleportEvent$TeleportCause";
const RELATIVE:&str="io/papermc/paper/entity/TeleportFlag$Relative";
const FLAGS:[&str;9]=["POSITION_X","POSITION_Y","POSITION_Z","YAW","PITCH","VELOCITY_X","VELOCITY_Y","VELOCITY_Z","VELOCITY_ROTATION"];

#[derive(Default,Debug,PartialEq)]
pub enum Motion{
    #[default]
    Allow,
    Cancel(Location),
    Redirect(Location),
    Handled,
}

fn illegal()->Fault{Fault::new("java/lang/IllegalArgumentException","invalid event location")}

impl Plugins{
    pub fn cancel_sprint(&mut self,server:&mut dyn Server,id:u128,state:bool)->bool{
        self.event(server,SPRINT,|exec,event|exec.cancel_toggle(event,id,state))
    }

    pub fn cancel_flight(&mut self,server:&mut dyn Server,id:u128,state:bool)->bool{
        self.event(server,FLIGHT,|exec,event|exec.cancel_toggle(event,id,state))
    }

    pub fn cancel_held_slot(&mut self,server:&mut dyn Server,id:u128,old:i32,new:i32)->bool{
        self.event(server,HELD,|exec,event|{
            let player=exec.sender(Sender::Player(id))?;
            exec.put(event,"player",player)?;
            exec.put(event,"old",Value::Int(old))?;
            exec.put(event,"new",Value::Int(new))?;
            Ok(!exec.fire_checked(event)?||exec.cancelled(event))
        })
    }

    pub fn watches_movement(&self)->bool{self.listens(MOVE)}

    pub fn player_move(&mut self,server:&mut dyn Server,id:u128,from:Location,to:Location)->Motion{
        if !self.listens(MOVE){return Motion::Allow;}
        let previous=self.bindings.events.positions.entry(id).or_insert(from);
        if previous.world!=from.world{*previous=from;}
        let distance=previous.position.iter().zip(to.position).map(|(a,b)|(a-b)*(a-b)).sum::<f64>();
        let angle=previous.rotation.iter().zip(to.rotation).map(|(a,b)|(a-b).abs()).sum::<f32>();
        if distance<=1.0/256.0&&angle<=10.0{return Motion::Allow;}
        let origin=std::mem::replace(previous,to);
        let action=self.event(server,MOVE,|exec,event|exec.motion(event,id,origin,to,None));
        if action!=Motion::Allow{self.bindings.events.positions.remove(&id);}
        action
    }

    pub fn entity_teleport(&mut self,server:&mut dyn Server,id:u128,from:Location,to:Location)->Motion{
        self.event(server,ENTITY_TELEPORT,|exec,event|exec.motion(event,id,from,to,None))
    }

    pub fn player_teleport(&mut self,server:&mut dyn Server,id:u128,from:Location,to:Location,cause:&str,flags:i32)->Motion{
        self.bindings.events.positions.remove(&id);
        self.event(server,TELEPORT,|exec,event|exec.motion(event,id,from,to,Some((cause,flags))))
    }

    pub fn changed_world(&mut self,server:&mut dyn Server,id:u128,old:usize){
        self.bindings.events.positions.remove(&id);
        self.event(server,CHANGED,|exec,event|exec.world_change(event,id,old));
        self.sponge_changed_world(server,id,old);
    }
}

impl Execution<'_>{
    fn world_change(&mut self,event:Value,id:u128,old:usize)->Result<()>{
        let player=self.sender(Sender::Player(id))?;
        let from=self.world_value(old)?;
        self.put(event,"player",player)?;
        self.put(event,"from",from)?;
        self.fire(event)
    }

    fn relative_flags(&mut self,flags:i32)->Result<Value>{
        let values=FLAGS.iter().enumerate().filter(|(i,_)|flags&(1<<i)!=0)
            .map(|(_,key)|self.enum_value(RELATIVE,key)).collect::<Result<_>>()?;
        self.set(values)
    }

    fn motion(&mut self,event:Value,id:u128,from:Location,to:Location,reason:Option<(&str,i32)>)->Result<Motion>{
        let original=self.server()?.location(id);
        if self.vm.heap.class(event)?==ENTITY_TELEPORT{
            let entity=self.entity_value(id)?;
            self.put(event,"entity",entity)?;
        }else{
            let player=self.sender(Sender::Player(id))?;
            self.put(event,"player",player)?;
        }
        let start=self.location_object(from,None)?;
        let end=self.location_object(to,None)?;
        self.put(event,"from",start)?;
        self.put(event,"to",end)?;
        if let Some((cause,bits))=reason{
            let cause=self.enum_value(CAUSE,cause)?;
            let flags=self.relative_flags(bits)?;
            self.put(event,"cause",cause)?;
            self.put(event,"flags",flags)?;
            self.put(event,"dismount",true.into())?;
        }
        let success=self.fire_checked(event)?;
        if original!=self.server()?.location(id){return Ok(Motion::Handled);}
        if !success||self.cancelled(event){
            return Ok(Motion::Cancel(self.event_location(self.field(event,"from")).unwrap_or(from)));
        }
        Ok(match self.event_location(self.field(event,"to")){
            Ok(target) if target==to=>Motion::Allow,
            Ok(target)=>Motion::Redirect(target),
            Err(_)=>Motion::Cancel(from),
        })
    }

    pub(in crate::api) fn teleport_bukkit_entity(&mut self,id:u128,destination:Location,args:&[Value])->Result<bool>{
        let Some(from)=self.server()?.location(id)else{return Ok(false)};
        let mut flags=0;
        let mut cause="PLUGIN".to_owned();
        for &argument in args{
            let class=self.vm.heap.class(argument)?;
            if class==CAUSE{cause=self.text(argument)?.to_owned();}
            else if class.starts_with('['){
                for &value in self.vm.heap.values(argument)?.iter(){
                    let key=self.text(value)?;
                    let axis=match key{"X"=>"VELOCITY_X","Y"=>"VELOCITY_Y","Z"=>"VELOCITY_Z",other=>other};
                    if let Some(i)=FLAGS.iter().position(|&v|v==axis){flags|=1<<i;}
                }
            }
        }
        self.vm.bindings.events.positions.remove(&id);
        let player=self.server()?.entity(id).is_some_and(|entity|entity.kind=="minecraft:player");
        let class=if player{TELEPORT}else{ENTITY_TELEPORT};
        let action=if self.vm.listens(class){
            let event=self.allocate(class,Data::Empty)?;
            self.motion(event,id,from,destination,player.then_some((&cause,flags)))?
        }else{Motion::Allow};
        let (to,success)=match action{
            Motion::Allow=>(destination,true),
            Motion::Cancel(loc) if loc!=from=>(loc,false),
            Motion::Cancel(_)|Motion::Handled=>return Ok(false),
            Motion::Redirect(loc)=>{flags=0;(loc,true)}
        };
        if from.world != to.world && self.vm.bindings.windows.contains_key(&id) {
            self.close_window(id, "TELEPORT", true)?;
        }
        let moved=self.server_mut()?.teleport(id,to,flags);
        if player&&moved&&from.world!=to.world&&self.vm.listens(CHANGED){
            let event=self.allocate(CHANGED,Data::Empty)?;
            self.world_change(event,id,from.world)?;
        }
        Ok(moved&&success)
    }

    pub(super) fn event_location(&mut self,value:Value)->Result<Location>{
        if value==Value::Null{return Err(illegal());}
        let location=self.location(value).map_err(|_|illegal())?;
        if !location.position.into_iter().all(f64::is_finite)||!location.rotation.into_iter().all(f32::is_finite){
            return Err(illegal());
        }
        Ok(location)
    }

    pub(super) fn move_event_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match (m.class,m.name){
            (MOVE|TELEPORT,"validateLocation")=>{
                self.event_location(arg(args,0)?)?;
                Null
            }
            (MOVE|TELEPORT|ENTITY_TELEPORT,"<init>")=>{
                self.put(this,if m.class==ENTITY_TELEPORT{"entity"}else{"player"},arg(args,0)?)?;
                self.put(this,"from",arg(args,1)?)?;
                self.put(this,"to",arg(args,2)?)?;
                if m.class==TELEPORT{
                    let cause=match args.get(3){Some(&cause)=>cause,None=>self.enum_value(CAUSE,"UNKNOWN")?};
                    let flags=match args.get(4){Some(&set)=>set,None=>self.relative_flags(0)?};
                    self.put(this,"cause",cause)?;
                    self.put(this,"flags",flags)?;
                    self.put(this,"dismount",args.get(5).copied().unwrap_or(true.into()))?;
                }
                Null
            }
            (CHANGED,"<init>")=>{
                self.put(this,"player",arg(args,0)?)?;
                self.put(this,"from",arg(args,1)?)?;
                Null
            }
            (HELD,"<init>")=>{
                self.put(this,"player",arg(args,0)?)?;
                self.put(this,"old",arg(args,1)?)?;
                self.put(this,"new",arg(args,2)?)?;
                Null
            }
            (HELD,"getPreviousSlot")=>self.field(this,"old"),
            (HELD,"getNewSlot")=>self.field(this,"new"),
            (MOVE|TELEPORT|ENTITY_TELEPORT|CHANGED,"getFrom")=>self.field(this,"from"),
            (MOVE|TELEPORT|ENTITY_TELEPORT,"getTo")=>self.field(this,"to"),
            (MOVE|TELEPORT|ENTITY_TELEPORT,"setFrom"|"setTo")=>{
                let value=arg(args,0)?;
                let location = self.event_location(value)?;
                let copy = self.location_object(location, None)?;
                self.put(this,if m.name=="setFrom"{"from"}else{"to"},copy)?;
                Null
            }
            (TELEPORT,"getCause")=>self.field(this,"cause"),
            (TELEPORT,"getRelativeTeleportationFlags")=>self.field(this,"flags"),
            (TELEPORT,"willDismountPlayer")=>self.field(this,"dismount"),
            (MOVE|TELEPORT,"hasChangedPosition"|"hasExplicitlyChangedPosition"|"hasChangedBlock"|"hasExplicitlyChangedBlock"|"hasChangedOrientation")=>{
                let a=self.event_location(self.field(this,"from"))?;
                let b=self.event_location(self.field(this,"to"))?;
                let world=!m.name.starts_with("hasExplicitly")&&a.world!=b.world;
                if m.name=="hasChangedOrientation"{(a.rotation!=b.rotation).into()}
                else if m.name.ends_with("Block"){(world||a.position.map(f64::floor)!=b.position.map(f64::floor)).into()}
                else{(world||a.position!=b.position).into()}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
