use super::{B_SERVER,V_SERVER};
use crate::api::scheduler::time_ticks;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const V_SCHEDULER:&str="com/velocitypowered/api/scheduler/Scheduler";
const V_TASK:&str="com/velocitypowered/api/scheduler/ScheduledTask";
const BUILDER:&str="com/velocitypowered/api/scheduler/Scheduler$TaskBuilder";
pub(in crate::api) const STATUS:&str="com/velocitypowered/api/scheduler/TaskStatus";
pub(super) const B_SCHEDULER:&str="net/md_5/bungee/api/scheduler/TaskScheduler";
const B_TASK:&str="net/md_5/bungee/api/scheduler/ScheduledTask";

pub(super) fn native(class:&str)->bool{
    matches!(class,V_SCHEDULER|V_TASK|BUILDER|B_SCHEDULER|super::bungee::SCHEDULER|B_TASK)
}

impl Execution<'_>{
    pub(crate) fn sponge_tasks(&self,owner:usize,sync:bool)->Vec<Value>{
        self.plugin_tasks(owner,crate::sponge::SCHEDULED).into_iter().filter(|&task|self.field(task,"sync").truth()==sync).collect()
    }

    fn check_task_owner(&self,plugin:Value)->Result<()>{
        if plugin!=self.vm.plugins[self.principal].instance{
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid scheduling plugin"));
        }
        Ok(())
    }

    pub(super) fn proxy_scheduler(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (V_SERVER,"getScheduler")=>self.named(V_SCHEDULER,"Calcite")?,
            (B_SERVER,"getScheduler")=>self.named(super::bungee::SCHEDULER,super::network::LOCAL)?,
            (B_SCHEDULER,"runAsync"|"schedule")=>{
                self.check_task_owner(first()?)?;
                let action=arg(args,1)?;
                let (delay,period)=if args.len()==2{(0,None)}else{
                    let unit=self.text(*args.last().ok_or_else(Fault::null)?)?;
                    let delay=time_ticks(unit,arg(args,2)?.long()?)?;
                    let period=if args.len()==5{
                        let n=arg(args,3)?.long()?;
                        if n>0{Some(time_ticks(unit,n)?)}else{None}
                    }else{None};
                    (delay,period)
                };
                let task=self.schedule(action,delay,period,false,false,B_TASK)?;
                self.put(task,"runnable",action)?;
                task
            }
            (V_SCHEDULER,"buildTask")=>{
                self.check_task_owner(first()?)?;
                let builder=self.new_object(BUILDER)?;
                self.put(builder,"action",arg(args,1)?)?;
                self.put(builder,"consumer",m.descriptor.contains("Ljava/util/function/Consumer;").into())?;
                self.put(builder,"owner",first()?)?;
                builder
            }
            (BUILDER,"delay"|"repeat"|"clearDelay"|"clearRepeat")=>{
                let name=if matches!(m.name,"delay"|"clearDelay"){"delay"}else{"period"};
                let time=if args.is_empty(){Null}else{
                    let (unit,amount)=if args.len()==1{
                        ("NANOSECONDS",self.virtual_call(first()?,"toNanos","()J",&[])?.long()?)
                    }else{(self.text(arg(args,1)?)?,first()?.long()?)};
                    if amount<0{return Err(Fault::new("java/lang/IllegalArgumentException","time must be non-negative"));}
                    Long(time_ticks(unit,amount)? as i64)
                };
                self.put(this,name,time)?;
                this
            }
            (BUILDER,"schedule")=>{
                self.check_task_owner(self.field(this,"owner"))?;
                let delay=self.field(this,"delay").long().unwrap_or_default() as u64;
                let period=self.field(this,"period").long().ok().map(|n|n as u64);
                self.schedule(self.field(this,"action"),delay,period,false,self.field(this,"consumer").truth(),V_TASK)?
            }
            (V_SCHEDULER,"tasksByPlugin")=>self.list(self.plugin_tasks(self.module(first()?),V_TASK))?,
            (B_SCHEDULER,"cancel") if m.result()=="I"=>{
                self.check_task_owner(first()?)?;
                Int(self.cancel_scheduled_tasks(Some(self.principal))? as i32)
            }
            (B_SCHEDULER|B_TASK|V_TASK,"cancel")=>{
                let target=if m.class==B_SCHEDULER{first()?}else{this};
                let id=if let Int(id)=target{id}else{self.field(target,"id").int()?};
                self.cancel_task(id)?;
                Null
            }
            (B_TASK,"getId")=>self.field(this,"id"),
            (B_TASK,"getTask")=>self.field(this,"runnable"),
            (B_TASK,"getOwner")|(V_TASK,"plugin")=>self.field(this,"owner"),
            (V_TASK,"status")=>{
                let name=if self.field(this,"cancelled").truth(){"CANCELLED"}else if self.task_pending(this){"SCHEDULED"}else{"FINISHED"};
                self.enum_value(STATUS,name)?
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
