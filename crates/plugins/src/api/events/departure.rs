use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,Plugins,Sender,Server};
use super::{Change,QUIT};

pub(super) const KICK:&str="org/bukkit/event/player/PlayerKickEvent";
pub(in crate::api) const CAUSE:&str="org/bukkit/event/player/PlayerKickEvent$Cause";
pub(super) const QUIT_REASON:&str="org/bukkit/event/player/PlayerQuitEvent$QuitReason";

pub(super) struct Departure{
    pub reason:&'static str,
    pub message:Change<Message>,
}

impl Departure{
    fn kicked(cause:&str)->Self{
        let reason=if cause=="TIMEOUT"{"TIMED_OUT"}else{"KICKED"};
        Self{reason,message:Change::Keep}
    }
}

impl Plugins{
    pub fn player_kick(&mut self,server:&mut dyn Server,id:u128,reason:&Message,cause:&str)->Change<Message>{
        if !self.listens(KICK){
            if self.listens(QUIT){self.bindings.events.departures.insert(id,Departure::kicked(cause));}
            return Change::Keep;
        }
        self.event(server,KICK,|exec,event|exec.fire_kick(event,id,reason,cause))
    }
}

impl Execution<'_>{
    pub(in crate::api) fn request_kick(&mut self,id:u128,reason:&Message,cause:&str)->Result<()>{
        let result=if self.vm.listens(KICK){
            let event=self.allocate(KICK,Data::Empty)?;
            self.fire_kick(event,id,reason,cause)?
        }else{
            if self.vm.listens(QUIT){self.vm.bindings.events.departures.insert(id,Departure::kicked(cause));}
            Change::Keep
        };
        match result{
            Change::Cancel=>{}
            Change::Keep=>self.server_mut()?.kick_player(id,reason),
            Change::Replace(message)=>self.server_mut()?.kick_player(id,&message),
        }
        Ok(())
    }

    fn fire_kick(&mut self,event:Value,id:u128,reason:&Message,cause:&str)->Result<Change<Message>>{
        if self.vm.bindings.events.kicking.contains(&id){return Ok(Change::Cancel);}
        let player=self.sender(Sender::Player(id))?;
        let code=self.enum_value(CAUSE,cause)?;
        let original=self.component(reason.clone())?;
        let departure=self.server()?.quit_message(id);
        let leave=match departure{Some(message)=>self.component(message)?,None=>Value::Null};
        self.put(event,"player",player)?;
        self.put(event,"cause",code)?;
        self.put(event,"reason",original)?;
        self.put(event,"leave",leave)?;
        self.vm.bindings.events.kicking.insert(id);
        let fired=self.fire(event);
        self.vm.bindings.events.kicking.remove(&id);
        fired?;
        if self.cancelled(event){return Ok(Change::Cancel);}
        let mut notice=Departure::kicked(cause);
        let changed=self.field(event,"leave");
        if changed!=leave{
            notice.message=if changed==Value::Null{Change::Cancel}else{Change::Replace(self.message(changed)?)};
        }
        self.vm.bindings.events.departures.insert(id,notice);
        let output=self.field(event,"reason");
        Ok(if output==original{Change::Keep}else{Change::Replace(self.message(output)?)})
    }

    pub(super) fn departure_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let value=match (m.class,m.name){
            (KICK,"<init>")=>{
                let cause=match args.get(3){Some(&cause)=>cause,None=>self.enum_value(CAUSE,"UNKNOWN")?};
                self.put(this,"player",arg(args,0)?)?;
                self.put(this,"reason",arg(args,1)?)?;
                self.put(this,"leave",arg(args,2)?)?;
                self.put(this,"cause",cause)?;
                Null
            }
            (KICK,"getCause")=>self.field(this,"cause"),
            (QUIT,"getReason")=>self.field(this,"quitReason"),
            (KICK,"getLeaveMessage"|"leaveMessage"|"getReason"|"reason") if args.is_empty()=>{
                let key=if matches!(m.name,"getReason"|"reason"){"reason"}else{"leave"};
                let text=self.field(this,key);
                if text==Null{Null}
                else if m.name.starts_with("get"){let legacy=self.message(text)?.serialize_legacy('§',true,true);self.string(legacy)?}
                else if self.vm.heap.class(text)?=="java/lang/String"{self.component(Message::legacy(self.text(text)?,'§'))?}
                else{text}
            }
            (KICK,"setLeaveMessage"|"leaveMessage"|"setReason"|"reason")=>{
                let key=if matches!(m.name,"setReason"|"reason"){"reason"}else{"leave"};
                let text=arg(args,0)?;
                if key=="reason"&&text==Null{return Err(Fault::null());}
                let value=if text!=Null&&m.name.starts_with("set"){self.component(Message::legacy(self.text(text)?,'§'))?}else{text};
                self.put(this,key,value)?;
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
