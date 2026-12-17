use super::{Execution,Fault,Handler,Member,Result,Value,arg};
use crate::{Plugins,Server};
use crate::java::monotonic_nanos;

pub(super) const READ:&str="io/netty/handler/timeout/ReadTimeoutHandler";
pub(super) const WRITE:&str="io/netty/handler/timeout/WriteTimeoutHandler";
pub(super) const FLUSH:&str="io/netty/handler/flush/FlushConsolidationHandler";
pub(super) const FLOW:&str="io/netty/handler/flow/FlowControlHandler";

impl Plugins{
    pub(super) fn expire_reads(&mut self,server:&mut dyn Server){
        let now=monotonic_nanos();
        let expired=self.bindings.channels.active.iter().filter_map(|(&id,channel)|{
            let transport=channel.transport.as_ref()?;
            channel.entries.iter().find_map(|entry|{
                if let Value::Long(deadline)=self.heap.field(entry.context,"readDeadline")&&deadline<=now{
                    Some((id,transport.owner,entry.object,entry.context))
                }else{None}
            })
        }).collect::<Vec<_>>();
        for (id,owner,handler,context) in expired{
            if !self.bindings.channels.active.contains_key(&id){continue;}
            self.attempt_once(Some(server),owner,"read timeout",|exec|{
                exec.put(context,"readDeadline",Value::Null)?;
                if exec.override_call(handler,"readTimedOut","(Lio/netty/channel/ChannelHandlerContext;)V",&[context])?.is_none(){
                    exec.close_transport(id)?;
                }
                Ok(())
            });
        }
    }
}

impl Execution<'_>{
    pub(super) fn flush_channel(&mut self,origin:Value)->Result<Value>{
        self.in_channel_loop(origin,|exec|exec.flush_pipeline(origin))
    }

    fn flush_pipeline(&mut self,origin:Value)->Result<Value>{
        let channel=self.vm.bindings.channels.channel(self.id(origin)?)?;
        let limit=channel.entries.iter().position(|entry|entry.context==origin).unwrap_or(channel.entries.len());
        let handlers=channel.entries[..limit].iter().rev().filter(|entry|entry.outbound).cloned().collect::<Vec<_>>();
        for entry in handlers{
            if let Value::Int(limit)=self.field(entry.object,"flushLimit"){
                let pending=self.field(entry.object,"pendingFlushes").int().unwrap_or(0)+1;
                if self.field(entry.object,"reading").truth()&&pending<limit{
                    self.put(entry.object,"pendingFlushes",Value::Int(pending))?;
                    return Ok(origin);
                }
                self.put(entry.object,"pendingFlushes",Value::Int(0))?;
            }
            if self.override_call(entry.object,"flush","(Lio/netty/channel/ChannelHandlerContext;)V",&[entry.context])?.is_some(){return Ok(origin);}
        }
        let id=self.id(origin)?;
        let socket=self.vm.bindings.channels.channel(id)?.socket;
        self.flush_child(socket)?;
        self.flush_stream(id,true)?;
        Ok(origin)
    }

    pub(super) fn auto_read(&mut self,config:Value,enabled:Value)->Result<()>{
        let resume=enabled.truth()&&self.field(config,"AUTO_READ")==Value::Int(0);
        self.put(config,"AUTO_READ",enabled)?;
        if resume{
            let channel=self.field(config,"channel");
            let id=self.id(channel)?;
            let entries=self.vm.bindings.channels.channel(id)?.entries.clone();
            for entry in entries{
                let queue=self.field(entry.object,"backlog");
                if queue==Value::Null{continue;}
                while self.field(config,"AUTO_READ").truth()&&!self.vm.heap.values(queue)?.is_empty(){
                    let packet=self.vm.heap.values_mut(queue)?.remove(0);
                    self.forward_message(entry.context,true,packet)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn reset_read_timer(&mut self,entry:&Handler)->Result<()>{
        if let Value::Long(timeout)=self.field(entry.object,"readTimeout")&&timeout>0{
            self.put(entry.context,"readDeadline",Value::Long(monotonic_nanos().saturating_add(timeout)))?;
        }
        Ok(())
    }

    pub(super) fn flow_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match (m.class,m.name){
            (FLUSH,"<init>")=>{
                let limit=args.first().copied().unwrap_or(Value::Int(256));
                if limit.int()?<=0{return Err(Fault::new("java/lang/IllegalArgumentException","flush threshold must be positive"));}
                self.put(this,"flushLimit",limit)?;
                Null
            }
            (READ|WRITE,"<init>")=>{
                let timeout=if args.len()==1{i64::from(arg(args,0)?.int()?)*1_000_000_000}
                    else{self.virtual_call(arg(args,1)?,"toNanos","(J)J",&[arg(args,0)?])?.long()?};
                self.put(this,if m.class==READ{"readTimeout"}else{"writeTimeout"},Value::Long(timeout.max(0)))?;
                Null
            }
            (FLOW,"<init>")=>{
                let queue=self.list(Vec::new())?;
                self.put(this,"backlog",queue)?;
                self.put(this,"releaseMessages",args.first().is_none_or(|v|v.truth()).into())?;
                Null
            }
            (FLOW,"read")=>{
                let queue=self.field(this,"backlog");
                if self.vm.heap.values(queue)?.is_empty(){self.put(this,"readPending",true.into())?;}
                else{
                    let packet=self.vm.heap.values_mut(queue)?.remove(0);
                    self.forward_message(arg(args,0)?,true,packet)?;
                }
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(super) fn finish_flush_batch(&mut self,handler:&Handler,event:&str)->Result<()>{
        if matches!(event,"channelReadComplete"|"channelInactive"|"handlerRemoved")&&self.field(handler.object,"reading").truth(){
            self.put(handler.object,"reading",false.into())?;
            if self.field(handler.object,"pendingFlushes").int().unwrap_or(0)>0{
                self.put(handler.object,"pendingFlushes",Value::Int(0))?;
                self.flush_channel(handler.context)?;
            }
        }
        Ok(())
    }

    pub(super) fn flow_packet(&mut self,handler:&Handler,packet:Value)->Result<bool>{
        self.reset_read_timer(handler)?;
        if self.field(handler.object,"flushLimit")!=Value::Null{self.put(handler.object,"reading",true.into())?;}
        let queue=self.field(handler.object,"backlog");
        if queue==Value::Null{return Ok(true);}
        let channel=self.vm.bindings.channels.channel(self.id(handler.context)?)?;
        if self.field(self.field(channel.socket,"config"),"AUTO_READ")!=Value::Int(0){return Ok(true);}
        if self.field(handler.object,"readPending").truth(){
            self.put(handler.object,"readPending",false.into())?;
            return Ok(true);
        }
        if self.vm.heap.values(queue)?.len()>=super::wire::MAX_OUTPUTS{return Err(Fault::invalid("flow control queue full"));}
        self.vm.heap.append_element(queue,packet)?;
        Ok(false)
    }
}
