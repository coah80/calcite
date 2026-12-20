use super::arg;
use crate::api::scheduler::time_ticks;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const SCHEDULED:&str="java/util/concurrent/ScheduledThreadPoolExecutor$ScheduledFutureTask";
pub(super) const TASK:&str="java/util/concurrent/FutureTask";
pub(super) const FUTURE: &str = "java/util/concurrent/CompletableFuture";
pub(super) const STAGE: &str = "java/util/concurrent/CompletionStage";
const ACTION: &str = "java/util/concurrent/CompletableFuture$Completion";
const FAILED: &str = "java/util/concurrent/CompletionException";

impl Execution<'_> {
    pub(crate) fn future_task(&mut self,action:Value,default:Option<Value>,listening:bool)->Result<Value>{
        self.object(action)?;
        self.future_task_as(action,default,if listening{super::guava::LISTENABLE}else{TASK})
    }

    pub(super) fn future_task_as(&mut self,action:Value,default:Option<Value>,class:&str)->Result<Value>{
        let future=self.allocate(class,Data::Values(Vec::new()))?;
        self.put(future,"callable",action)?;
        if let Some(value)=default{self.put(future,"default",value)?;}
        Ok(future)
    }

    pub(crate) fn future(&mut self) -> Result<Value> {
        self.allocate(FUTURE,Data::Values(Vec::new()))
    }

    pub(crate) fn completed_future(&mut self, value: Value) -> Result<Value> {
        let future = self.future()?;
        self.finish_future(future, value, Value::Null)?;
        Ok(future)
    }

    pub(crate) fn finish_future(&mut self, future: Value, result: Value, error: Value) -> Result<bool> {
        if self.field(future,"done").truth() { return Ok(false); }
        self.put(future,"done",true.into())?;
        let timers=self.field(future,"timers");
        if timers!=Value::Null{
            self.put(future,"timers",Value::Null)?;
            for timer in self.vm.heap.values(timers)?.to_vec(){
                if let Value::Int(id)=self.field(timer,"id"){self.cancel_task(id)?;}
            }
        }
        self.put(future,"result",result)?;
        self.put(future,"error",error)?;
        let queue=self.field(future,"completionQueue");
        if queue!=Value::Null{
            self.put(future,"completionQueue",Value::Null)?;
            self.virtual_call(queue,"add","(Ljava/lang/Object;)Z",&[future])?;
        }
        let pending = std::mem::take(self.vm.heap.values_mut(future)?);
        let scope = self.vm.heap.scope();
        self.vm.heap.retain(&pending);
        let resumed = pending.into_iter().try_for_each(|action| self.resume_future(action));
        self.vm.heap.leave(scope);
        resumed.map(|()| true)
    }

    fn resume_future(&mut self, action: Value) -> Result<()> {
        let executor = self.field(action,"executor");
        if executor != Value::Null {
            self.virtual_call(executor,"execute","(Ljava/lang/Runnable;)V",&[action])?;
        } else if self.field(action,"async").truth() {
            self.defer(action, 1, None)?;
        } else if self.chunk_slice.is_some() && self.frames.is_empty() {
            self.queue_chunk_action(action)?;
        } else {
            self.virtual_call(action,"run","()V",&[])?;
        }
        Ok(())
    }

    pub(crate) fn chain_future(&mut self, source: Value, destination: Value, op: &str, callback: Value, executor: Value) -> Result<()> {
        if source == destination { return Err(Fault::new("java/lang/IllegalStateException","circular completion")); }
        let action = self.allocate(ACTION,Data::Text(op.trim_end_matches("Async").into()))?;
        self.put(action,"source",source)?;
        self.put(action,"destination",destination)?;
        self.put(action,"callback",callback)?;
        self.put(action,"async",op.ends_with("Async").into())?;
        self.put(action,"executor",executor)?;
        if source == Value::Null || self.field(source,"done").truth() {
            self.resume_future(action)?;
        } else {
            self.vm.heap.reserve(size_of::<Value>())?;
            self.vm.heap.values_mut(source)?.push(action);
        }
        Ok(())
    }

    fn join_futures(&mut self,all:&[Value],any:bool)->Result<Value>{
        use Value::Null;
        if all.contains(&Null){return Err(Fault::null());}
        let future=self.future()?;
        self.put(future,"remaining",Value::Int(all.len() as i32))?;
        if all.is_empty()&&!any{self.finish_future(future,Null,Null)?;}
        for &previous in all{
            self.chain_future(previous,future,if any{"anyOf"}else{"allOf"},Null,Null)?;
        }
        Ok(future)
    }

    fn complete_action(&mut self, action: Value) -> Result<()> {
        use Value::Null;
        let target = self.field(action,"destination");
        if self.field(target,"done").truth() { return Ok(()); }
        let source = self.field(action,"source");
        let callback = self.field(action,"callback");
        let op = self.text(action)?.to_owned();
        let result = self.field(source,"result");
        let error = self.field(source,"error");
        if matches!(op.as_str(),"orTimeout"|"completeOnTimeout"){
            let timeout=if op=="orTimeout"{self.new_object("java/util/concurrent/TimeoutException")?}else{Null};
            self.finish_future(target,callback,timeout)?;
            return Ok(());
        }
        if op=="listen"{
            self.virtual_call(callback,"run","()V",&[])?;
            return Ok(());
        }
        if op=="callback"{
            if error!=Null{self.virtual_call(callback,"onFailure","(Ljava/lang/Throwable;)V",&[error])?;}
            else{self.virtual_call(callback,"onSuccess","(Ljava/lang/Object;)V",&[result])?;}
            return Ok(());
        }
        if op == "allOf" {
            let n = self.field(target,"remaining").int()? - 1;
            self.put(target,"remaining",Value::Int(n))?;
            if error != Null { self.put(target,"failure",error)?; }
            if n == 0 { self.finish_future(target, Null, self.field(target,"failure"))?; }
            return Ok(());
        }
        if error != Null && !matches!(op.as_str(),"exceptionally" | "whenComplete" | "handle" | "exceptionallyCompose") {
            self.finish_future(target,Null,error)?;
            return Ok(());
        }
        let v = match op.as_str() {
            "supply" => self.virtual_call(callback,"get","()Ljava/lang/Object;",&[]),
            "run" | "thenRun" => self.virtual_call(callback,"run","()V",&[]),
            "thenCombine"|"thenAcceptBoth"=>{
                let left=self.field(self.field(source,"left"),"result");
                let right=self.field(self.field(source,"right"),"result");
                if op=="thenCombine"{self.virtual_call(callback,"apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[left,right])}
                else{self.virtual_call(callback,"accept","(Ljava/lang/Object;Ljava/lang/Object;)V",&[left,right])}
            }
            "thenApply" | "thenCompose" => self.apply_fn(callback,result),
            "thenAccept" => self.virtual_call(callback,"accept","(Ljava/lang/Object;)V",&[result]),
            "whenComplete" => self.virtual_call(callback,"accept","(Ljava/lang/Object;Ljava/lang/Object;)V",&[result,error]),
            "handle" => self.virtual_call(callback,"apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[result,error]),
            "exceptionally" | "exceptionallyCompose" if error != Null => self.apply_fn(callback,error),
            "forward" | "anyOf" | "exceptionally" | "exceptionallyCompose" => Ok(result),
            _ => return Err(Fault::invalid("unknown completion operation")),
        };
        if self.suspended.is_some(){return Ok(());}
        match v {
            Err(e) => {
                let cause=self.exception_object(e)?;
                let failure=if self.is_instance(cause,FAILED)?{cause}else{self.caused_by(FAILED,cause)?.object};
                self.finish_future(target,Null,if op=="whenComplete"&&error!=Null{error}else{failure})?;
            }
            Ok(_) if op == "whenComplete" => { self.finish_future(target,result,error)?; }
            Ok(next) if op == "thenCompose" || op == "exceptionallyCompose" && error != Null =>
                self.chain_future(next,target,"forward",Null,Null)?,
            Ok(value) => { self.finish_future(target,value,Null)?; }
        }
        Ok(())
    }

    pub(super) fn future_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args,0);
        let done = self.field(this,"done").truth();
        let result = match m.name {
            "addListener"=>{
                self.chain_future(this,Null,"listen",first()?,arg(args,1)?)?;
                Null
            }
            "<init>" if m.class==TASK=>{
                self.object_mut(this)?.data=Data::Values(Vec::new());
                self.put(this,"callable",first()?)?;
                if let Some(&value)=args.get(1){self.put(this,"default",value)?;}
                Null
            }
            "run" if m.class != ACTION => {
                let task = self.field(this, "callable");
                if !done && task != Null && (!self.field(this, "running").truth() || self.resuming.is_resuming()) {
                    self.put(this, "running", true.into())?;
                    let result = if let Some(value) = self.object(this)?.get("default") {
                        self.virtual_call(task, "run", "()V", &[]).map(|_| value)
                    } else {
                        self.virtual_call(task, "call", "()Ljava/lang/Object;", &[])
                    };
                    if self.suspended.is_some() {
                        return Ok(Some(Null));
                    }
                    self.put(this, "callable", Null)?;
                    self.put(this, "running", false.into())?;
                    match result {
                        Ok(value) => { self.finish_future(this, value, Null)?; }
                        Err(e) => {
                            let cause = self.exception_object(e)?;
                            self.finish_future(this, Null, cause)?;
                        }
                    }
                }
                Null
            }
            "run" if m.class == ACTION => { self.complete_action(this)?; Null }
            "<init>" => { self.object_mut(this)?.data = Data::Values(Vec::new()); Null }
            "completedFuture" | "completedStage" => self.completed_future(first()?)?,
            "failedFuture" | "failedStage" => {
                let future = self.future()?;
                self.finish_future(future,Null,first()?)?;
                future
            }
            "supplyAsync" | "runAsync" | "thenCompose" | "thenComposeAsync" | "thenApply" | "thenApplyAsync" |
            "whenComplete" | "whenCompleteAsync" | "handle" | "handleAsync" | "exceptionally" | "exceptionallyAsync" |
            "exceptionallyCompose" | "exceptionallyComposeAsync" | "thenAccept" | "thenAcceptAsync" | "thenRun" | "thenRunAsync" => {
                let future = self.future()?;
                self.chain_future(this,future,m.name,first()?,args.get(1).copied().unwrap_or_default())?;
                future
            }
            "thenCombine"|"thenCombineAsync"|"thenAcceptBoth"|"thenAcceptBothAsync"|
            "runAfterBoth"|"runAfterBothAsync"|"applyToEither"|"applyToEitherAsync"|"acceptEither"|"acceptEitherAsync"|
            "runAfterEither"|"runAfterEitherAsync"=>{
                let other=first()?;
                let callback=arg(args,1)?;
                self.object(callback)?;
                let source=self.join_futures(&[this,other],m.name.contains("Either"))?;
                if m.name.starts_with("then"){
                    self.put(source,"left",this)?;
                    self.put(source,"right",other)?;
                }
                let future=self.future()?;
                let op=match m.name.trim_end_matches("Async"){
                    "applyToEither"=>"thenApply",
                    "acceptEither"=>"thenAccept",
                    "runAfterBoth"|"runAfterEither"=>"thenRun",
                    name=>name
                };
                let operation=if m.name.ends_with("Async"){format!("{op}Async")}else{op.to_owned()};
                self.chain_future(source,future,&operation,callback,args.get(2).copied().unwrap_or_default())?;
                future
            }
            "allOf" | "anyOf" => {
                let all=self.vm.heap.values(first()?)?.to_vec();
                self.join_futures(&all,m.name=="anyOf")?
            }
            "orTimeout"|"completeOnTimeout"=>{
                let arg_index=usize::from(m.name=="completeOnTimeout");
                let duration=time_ticks(self.text(arg(args,arg_index+1)?)?,arg(args,arg_index)?.long()?)?;
                if !done{
                    let timer=self.allocate(ACTION,Data::Text(m.name.into()))?;
                    self.put(timer,"destination",this)?;
                    if arg_index==1{self.put(timer,"callback",first()?)?;}
                    let task=self.defer(timer,duration,None)?;
                    let timers=self.field(this,"timers");
                    if timers==Null{
                        let timers=self.list(vec![task])?;
                        self.put(this,"timers",timers)?;
                    }else{self.vm.heap.append_element(timers,task)?;}
                }
                this
            }
            "complete" => self.finish_future(this,first()?,Null)?.into(),
            "completeExceptionally" => self.finish_future(this,Null,first()?)?.into(),
            "cancel" if !done => {
                let error = self.new_object("java/util/concurrent/CancellationException")?;
                self.put(this,"cancelled",true.into())?;
                if let Value::Int(id)=self.field(self.field(this,"scheduled"),"id"){self.cancel_task(id)?;}
                self.finish_future(this,Null,error)?.into()
            }
            "cancel" | "isCancelled" => self.field(this,"cancelled").truth().into(),
            "isDone" => done.into(),
            "isCompletedExceptionally" => (self.field(this,"error") != Null).into(),
            "getNow" if !done => first()?,
            "get" | "getNow" | "join" => {
                while !self.field(this,"done").truth(){
                    if !self.step_worker(0)?{return Err(self.pause_worker(1,true));}
                }
                let error = self.field(this,"error");
                if error != Null {
                    if self.is_instance(error,"java/util/concurrent/CancellationException")?{return Err(self.throwable(error)?);}
                    let cause=if self.is_instance(error,FAILED)?{
                        if m.name!="get"{return Err(self.throwable(error)?);}
                        match self.field(error,"cause"){Null=>error,value=>value}
                    }else{error};
                    return Err(self.caused_by(if m.name=="get"{"java/util/concurrent/ExecutionException"}else{FAILED},cause)?);
                }
                self.field(this,"result")
            }
            "minimalCompletionStage"|"copy"=>{
                let target=self.future()?;
                self.chain_future(this,target,"forward",Null,Null)?;
                target
            }
            "toCompletableFuture" => this,
            "getNumberOfDependents" => Value::Int(self.vm.heap.values(this)?.len() as i32),
            "defaultExecutor"=>self.named(super::concurrent::FORK,"commonPool")?,
            "delayedExecutor" => {
                let delay = time_ticks(self.text(arg(args,1)?)?, first()?.long()?)?;
                let executor = self.new_object("java/util/concurrent/Executor")?;
                self.put(executor,"delay",Value::Long(delay.min(i64::MAX as u64) as i64))?;
                executor
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
