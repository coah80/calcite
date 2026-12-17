use super::{Execution,Member,Value,Result,Fault,PROMISE,FUTURE,arg};

pub(super) const SCHEDULED:&str="io/netty/util/concurrent/ScheduledFuture";
const GENERIC:&str="io/netty/util/concurrent/Future";
const COMBINER:&str="io/netty/util/concurrent/PromiseCombiner";
pub(super) const GENERIC_PROMISE:&str="io/netty/util/concurrent/Promise";

pub(super) fn native(name:&str)->bool{
    matches!(name,COMBINER|GENERIC|SCHEDULED|GENERIC_PROMISE|PROMISE|FUTURE)
}

impl Execution<'_>{
    fn notify_channel_listener(&mut self,future:Value,listener:Value)->Result<()>{
        if self.vm.heap.class(listener)?==COMBINER{
            let pending=self.field(listener,"pending").int()?;
            self.put(listener,"pending",Value::Int(pending-1))?;
            if self.field(listener,"cause")==Value::Null{self.put(listener,"cause",self.field(future,"cause"))?;}
            return self.finish_combiner(listener);
        }
        let owner=self.object(listener)?.owner;
        self.as_plugin(owner,|exec|exec.virtual_call(listener,"operationComplete","(Lio/netty/util/concurrent/Future;)V",&[future]))?;
        Ok(())
    }

    pub(in crate::api) fn complete_future(&mut self,future:Value,cause:Value)->Result<bool>{
        if self.field(future,"done").truth(){return Ok(false);}
        self.put(future,"cause",cause)?;
        self.put(future,"done",true.into())?;
        let listeners=self.field(future,"listeners");
        if listeners!=Value::Null{
            self.put(future,"listeners",Value::Null)?;
            for listener in self.vm.heap.values(listeners)?.to_vec(){
                self.notify_channel_listener(future,listener)?;
            }
        }
        Ok(true)
    }

    fn finish_combiner(&mut self,combiner:Value)->Result<()>{
        let aggregate=self.field(combiner,"aggregate");
        if aggregate!=Value::Null&&self.field(combiner,"pending")==Value::Int(0){
            self.complete_future(aggregate,self.field(combiner,"cause"))?;
        }
        Ok(())
    }

    fn combine_promises(&mut self,m:Member<'_>,combiner:Value,args:&[Value])->Result<Option<Value>>{
        if self.field(combiner,"aggregate")!=Value::Null{
            return Err(Fault::new("java/lang/IllegalStateException","combiner already finished"));
        }
        match m.name{
            "<init>"=>self.put(combiner,"pending",Value::Int(0))?,
            "add"|"addAll"=>{
                let value=arg(args,0)?;
                let futures=if m.name=="add"{vec![value]}else{self.vm.heap.values(value)?.to_vec()};
                for future in futures{
                    if future==Value::Null{return Err(Fault::null());}
                    let pending=self.field(combiner,"pending").int()?;
                    self.put(combiner,"pending",Value::Int(pending+1))?;
                    self.future_method(Member::new(GENERIC,"addListener","(Lio/netty/util/concurrent/GenericFutureListener;)Lio/netty/util/concurrent/Future;"),future,&[combiner])?;
                }
            }
            "finish"=>{
                let aggregate=arg(args,0)?;
                if aggregate==Value::Null{return Err(Fault::null());}
                self.put(combiner,"aggregate",aggregate)?;
                self.finish_combiner(combiner)?;
            }
            _=>return Ok(None)
        }
        Ok(Some(Value::Null))
    }

    pub(super) fn future_method(&mut self,m:Member<'_>,future:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==COMBINER{return self.combine_promises(m,future,args);}
        let mut done=self.field(future,"done").truth();
        if !done&&matches!(m.name,"sync"|"syncUninterruptibly"|"await"|"awaitUninterruptibly")
            &&args.first().is_none_or(|timeout|timeout.long().unwrap_or_default()>0){
            let channel=self.field(future,"channel");
            let group=self.field(channel,"group");
            let executor=self.field(group,"loop");
            if executor!=Value::Null&&self.active_worker().is_none_or(|task|self.field(task,"pool")!=executor){
                while !done&&self.step_pool(0,Some(executor))?{done=self.field(future,"done").truth();}
            }
        }
        Ok(Some(match m.name{
            "isVoid"=>self.field(future,"void").truth().into(),
            "unvoid" if self.field(future,"void").truth()=>self.allocate(PROMISE,crate::vm::Data::Id(self.id(future)?))?,
            "unvoid"=>future,
            "cause"=>self.field(future,"cause"),
            "isDone"|"await"|"awaitUninterruptibly" if m.result()=="Z"=>done.into(),
            "isSuccess"=>(done&&self.field(future,"cause")==Value::Null).into(),
            "isCancelled"=>self.field(future,"cancelled").truth().into(),
            "isCancellable"=>(!done).into(),
            "cancel"=>{
                if done{return Ok(Some(false.into()));}
                if let Value::Int(id)=self.field(future,"id"){self.cancel_task(id)?;}
                self.put(future,"cancelled",true.into())?;
                let reason=self.new_object("java/util/concurrent/CancellationException")?;
                self.complete_future(future,reason)?.into()
            }
            "sync"|"syncUninterruptibly"|"await"|"awaitUninterruptibly"=>{
                if !done{return Err(Fault::new("io/netty/util/concurrent/BlockingOperationException","cannot wait on the event loop"));}
                if m.name.starts_with("sync")&&self.field(future,"cause")!=Value::Null{
                    return Err(self.throwable(self.field(future,"cause"))?);
                }
                future
            }
            "getNow"=>self.field(future,"result"),
            "setFailure"|"tryFailure"|"setSuccess"|"trySuccess"=>{
                if !done&&m.name.ends_with("Success"){self.put(future,"result",args.first().copied().unwrap_or_default())?;}
                let cause=if m.name.ends_with("Failure"){arg(args,0)?}else{Value::Null};
                let changed=self.complete_future(future,cause)?;
                if m.name.starts_with("try"){changed.into()}
                else if changed{future}
                else{return Err(Fault::new("java/lang/IllegalStateException","promise already completed"));}
            }
            "addListener"|"addListeners"|"removeListener"|"removeListeners"=>{
                let input=arg(args,0)?;
                let items=if m.name.ends_with('s'){self.vm.heap.values(input)?.to_vec()}else{vec![input]};
                for listener in items{
                    if listener==Value::Null{break;}
                    let list=self.field(future,"listeners");
                    if m.name.starts_with("remove"){
                        if list!=Value::Null{self.vm.heap.values_mut(list)?.retain(|&v|v!=listener);}
                    }else if done{
                        self.notify_channel_listener(future,listener)?;
                    }else if list==Value::Null{
                        let list=self.list(vec![listener])?;
                        self.put(future,"listeners",list)?;
                    }else{
                        self.add_element(list,listener,false)?;
                    }
                }
                future
            }
            _=>return Ok(None)
        }))
    }
}
