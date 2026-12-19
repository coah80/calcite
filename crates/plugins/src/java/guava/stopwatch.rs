use crate::api::scheduler::time_nanos;
use crate::java::{arg,monotonic_nanos};
use crate::vm::{Execution,Fault,Member,Result,Value};

impl Execution<'_>{
    pub(super) fn stopwatch(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Long,Null};
        let create=matches!(m.name,"createStarted"|"createUnstarted");
        let watch=if create{
            let value=self.new_object(m.class)?;
            if let Some(&ticker)=args.first(){
                if ticker==Null{return Err(Fault::null());}
                self.put(value,"ticker",ticker)?;
            }
            value
        }else{this};
        let start=self.field(watch,"started");
        let running=start!=Null;
        let ticker=self.field(watch,"ticker");
        let mut elapsed=self.field(watch,"elapsed").long().unwrap_or(0);
        let mut read=||if ticker==Null{Ok(monotonic_nanos())}else{self.virtual_call(ticker,"read","()J",&[])?.long()};
        let value=match m.name{
            "isRunning"=>running.into(),
            "createUnstarted"=>watch,
            "createStarted"|"start"=>{
                if running{return Err(Fault::new("java/lang/IllegalStateException","already running"));}
                let now=read()?;
                self.put(watch,"started",Long(now))?;
                watch
            }
            "reset"=>{
                self.put(watch,"started",Null)?;
                self.put(watch,"elapsed",Long(0))?;
                watch
            }
            "stop"|"elapsed"|"toString"=>{
                if running{elapsed=elapsed.wrapping_add(read()?.wrapping_sub(start.long()?));}
                match m.name{
                    "stop"=>{
                        if !running{return Err(Fault::new("java/lang/IllegalStateException","already stopped"));}
                        self.put(watch,"started",Null)?;
                        self.put(watch,"elapsed",Long(elapsed))?;
                        watch
                    }
                    "elapsed" if args.is_empty()=>self.duration(elapsed.into())?,
                    "elapsed"=>Long((i128::from(elapsed)/time_nanos(self.text(arg(args,0)?)?,1)?) as i64),
                    _=>{
                        let (scale,unit)=[(86400_000_000_000,"d"),(3600_000_000_000,"h"),(60_000_000_000,"min"),(1_000_000_000,"s"),(1_000_000,"ms"),(1000,"μs")].into_iter().find(|&(n,_)|elapsed>=n).unwrap_or((1,"ns"));
                        let n=elapsed as f64/scale as f64;
                        let precision=3usize.saturating_sub(n.log10() as usize);
                        self.string(format!("{n:.precision$} {unit}"))?
                    }
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
