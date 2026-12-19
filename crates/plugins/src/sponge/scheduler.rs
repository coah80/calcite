use crate::api::scheduler::time_ticks;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const TASK:&str="org/spongepowered/api/scheduler/Task";
const BUILDER:&str="org/spongepowered/api/scheduler/Task$Builder";
const SCHEDULER:&str="org/spongepowered/api/scheduler/Scheduler";
pub(crate) const SCHEDULED:&str="org/spongepowered/api/scheduler/ScheduledTask";
const EXECUTOR:&str="org/spongepowered/api/scheduler/TaskExecutorService";
const FUTURE:&str="org/spongepowered/api/scheduler/ScheduledTaskFuture";
const TICKS:&str="org/spongepowered/api/util/Ticks";

fn owner(exec:&Execution<'_>,value:Value)->Result<()>{
    let plugin=&exec.vm.plugins[exec.principal];
    if value==Value::Null||value!=plugin.instance&&value!=plugin.context{
        return Err(Fault::new("java/lang/IllegalArgumentException","invalid Sponge task owner"));
    }
    Ok(())
}

fn ticks(exec:&mut Execution<'_>,args:&[Value])->Result<i64>{
    let first=arg(args,0)?;
    let (unit,n)=if args.len()==2{
        (exec.text(arg(args,1)?)?,first.long()?)
    }else if let Value::Long(n)=first{
        ("TICKS",n)
    }else if exec.vm.heap.class(first)?==TICKS{
        ("TICKS",exec.field(first,"ticks").long()?)
    }else{
        ("NANOSECONDS",exec.virtual_call(first,"toNanos","()J",&[])?.long()?)
    };
    if n<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative task duration"));}
    if unit=="TICKS"{Ok(n)}else{Ok(time_ticks(unit,n)?.min(i64::MAX as u64) as i64)}
}

pub(super) fn dispatch(exec:&mut Execution<'_>,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
    use Value::{Null,Long};
    let first=||arg(args,0);
    let result=match (m.class,m.name){
        (TICKS,"zero"|"single"|"of")=>{
            let count=match m.name{"zero"=>0,"single"=>1,_=>ticks(exec,args)?};
            let value=exec.new_object(TICKS)?;
            exec.put(value,"ticks",Long(count))?;
            value
        }
        (TICKS,"ticks")=>exec.field(this,"ticks"),
        (TASK,"builder")|(SCHEDULER,"createTaskBuilder")=>exec.new_object(BUILDER)?,
        (BUILDER,"execute")=>{
            exec.object(first()?)?;
            exec.put(this,"action",first()?)?;
            exec.put(this,"consumer",m.descriptor.contains("Ljava/util/function/Consumer;").into())?;
            this
        }
        (BUILDER,"async")=>{exec.put(this,"async",true.into())?;this}
        (BUILDER,"name"|"plugin")=>{
            if m.name=="plugin"{owner(exec,first()?)?;}
            exec.put(this,m.name,first()?)?;
            this
        }
        (BUILDER,"delay"|"interval"|"delayTicks"|"intervalTicks")=>{
            let amount=ticks(exec,args)?;
            exec.put(this,m.name.trim_end_matches("Ticks"),Long(amount))?;
            this
        }
        (BUILDER,"build")=>{
            owner(exec,exec.field(this,"plugin"))?;
            exec.object(exec.field(this,"action"))?;
            exec.copy_object(this,TASK)?
        }
        (BUILDER|SCHEDULER,"submit")=>{
            let legacy=m.class==BUILDER;
            let task=if legacy{this}else{first()?};
            owner(exec,if legacy{first()?}else{exec.field(task,"plugin")})?;
            let sync=if legacy{!exec.field(this,"async").truth()}else{exec.text(this)?!="async"};
            let delay=exec.field(task,"delay").long().unwrap_or_default() as u64;
            let period=exec.field(task,"interval").long().ok().filter(|&n|n>0).map(|n|n as u64);
            let kind=if legacy{TASK}else{SCHEDULED};
            let scheduled=exec.schedule(exec.field(task,"action"),delay,period,sync,exec.field(task,"consumer").truth(),kind)?;
            exec.put(scheduled,"task",task)?;
            let mut name=args.get(1).copied().unwrap_or_else(||exec.field(task,"name"));
            if name==Null{name=exec.string(format!("{}-{}",exec.vm.plugins[exec.principal].info.name,exec.field(scheduled,"id").int()?))?;}
            exec.put(scheduled,"name",name)?;
            scheduled
        }
        (SCHEDULER,"executor")=>{
            owner(exec,first()?)?;
            let executor=exec.new_object(EXECUTOR)?;
            exec.put(executor,"scheduler",this)?;
            exec.put(executor,"plugin",first()?)?;
            executor
        }
        (EXECUTOR,"schedule"|"scheduleAtFixedRate") if m.descriptor.starts_with("(Ljava/lang/Runnable;")=>{
            let scheduler=exec.field(this,"scheduler");
            let task=exec.new_object(TASK)?;
            let unit=arg(args,args.len()-1)?;
            let delay=ticks(exec,&[arg(args,1)?,unit])?;
            exec.put(task,"plugin",exec.field(this,"plugin"))?;
            exec.put(task,"action",first()?)?;
            exec.put(task,"delay",Long(delay))?;
            if m.name=="scheduleAtFixedRate"{
                let period=ticks(exec,&[arg(args,2)?,unit])?;
                if period==0{return Err(Fault::new("java/lang/IllegalArgumentException","zero task period"));}
                exec.put(task,"interval",Long(period))?;
            }
            let scheduled=exec.virtual_call(scheduler,"submit","(Lorg/spongepowered/api/scheduler/Task;)Lorg/spongepowered/api/scheduler/ScheduledTask;",&[task])?;
            let future=exec.new_object(FUTURE)?;
            exec.put(future,"task",scheduled)?;
            future
        }
        (FUTURE,"task")=>exec.field(this,"task"),
        (FUTURE,"cancel"|"isCancelled")=>exec.virtual_call(exec.field(this,"task"),m.name,"()Z",&[])?,
        (SCHEDULER,"tasks")=>{
            if let Some(&plugin)=args.first(){owner(exec,plugin)?;}
            exec.set(exec.sponge_tasks(exec.principal,exec.text(this)?!="async"))?
        }
        (TASK|SCHEDULED,"cancel")=>exec.cancel_task(exec.field(this,"id").int()?)?.into(),
        (TASK|SCHEDULED,"isCancelled")=>exec.field(this,"cancelled").truth().into(),
        (SCHEDULED,"task"|"name")|(TASK,"plugin")=>exec.field(this,m.name),
        (TASK,"getOwner"|"getName"|"isAsynchronous")=>match m.name{
            "getOwner"=>exec.field(this,"owner"),"getName"=>exec.field(this,"name"),_=>(!exec.field(this,"sync").truth()).into()
        },
        _=>return Ok(None)
    };
    Ok(Some(result))
}
