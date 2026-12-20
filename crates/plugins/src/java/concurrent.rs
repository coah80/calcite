use crate::api::scheduler::{time_nanos, time_ticks};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use super::arg;

const TIMER:&str="java/util/Timer";
const TIMER_TASK:&str="java/util/TimerTask";
const VIRTUAL:&str="java/lang/Thread$Builder$OfVirtual";
const PLATFORM:&str="java/lang/Thread$Builder$OfPlatform";
const BUILDER:&str="java/lang/Thread$Builder";

pub(crate) const ENTITY_COUNTER:&str="entityCounter";

pub(super) fn builder(class:&str)->bool{matches!(class,VIRTUAL|PLATFORM|BUILDER)}

const THREAD: &str = "java/lang/Thread";
const LOCAL: &str = "java/lang/ThreadLocal";
pub(super) const FAST_LOCAL:&str="io/netty/util/concurrent/FastThreadLocal";
const RUNNABLE: &str = "java/lang/Runnable";
const FORK_TASK:&str="java/util/concurrent/ForkJoinTask";
pub(super) const FORK: &str = "java/util/concurrent/ForkJoinPool";
const REJECTION:&str="java/util/concurrent/RejectedExecutionHandler";
const POOL: &str = "java/util/concurrent/ThreadPoolExecutor";
const SCHEDULED: &str = "java/util/concurrent/ScheduledThreadPoolExecutor";
const FACTORY: &str = "java/util/concurrent/ThreadFactory";
const UNIT: &str = "java/util/concurrent/TimeUnit";
const EXEC: &str = "java/util/concurrent/Executor";
const COMPLETION:&str="java/util/concurrent/CompletionService";
const EXECUTOR_COMPLETION:&str="java/util/concurrent/ExecutorCompletionService";
const ABSTRACT: &str = "java/util/concurrent/AbstractExecutorService";
const SERVICE: &str = "java/util/concurrent/ExecutorService";
const DELAYED: &str = "java/util/concurrent/ScheduledExecutorService";
const EXECUTORS: &str = "java/util/concurrent/Executors";
const ADAPTER: &str = "java/util/concurrent/Executors$RunnableAdapter";
const SERVER_FRAMES:&[(&str,&str,&str)]=&[
    ("net/minecraft/server/MinecraftServer","tickServer","(Ljava/util/function/BooleanSupplier;)V"),
    ("net/minecraft/server/MinecraftServer","runServer","()V"),
    (THREAD,"run","()V"),
];
const WORKER_FRAMES:&[(&str,&str,&str)]=&[
    ("java/util/concurrent/ThreadPoolExecutor","runWorker","(Ljava/util/concurrent/ThreadPoolExecutor$Worker;)V"),
    ("java/util/concurrent/ThreadPoolExecutor$Worker","run","()V"),
    (THREAD,"run","()V"),
];

pub(super) fn assignable(name: &str, target: &str) -> bool {
    match target {
        REJECTION=>matches!(name.strip_prefix("java/util/concurrent/ThreadPoolExecutor$"),Some("AbortPolicy"|"CallerRunsPolicy"|"DiscardPolicy"|"DiscardOldestPolicy")),
        BUILDER=>matches!(name,PLATFORM|VIRTUAL),
        "java/util/concurrent/ScheduledFuture"|"java/util/concurrent/Delayed"|"java/util/concurrent/RunnableScheduledFuture"|super::futures::TASK
            if name==super::futures::SCHEDULED=>true,
        ABSTRACT=>matches!(name,FORK|POOL|SCHEDULED),
        EXEC | SERVICE => matches!(name, ABSTRACT | FORK | POOL | SCHEDULED | SERVICE | DELAYED),
        DELAYED | POOL => name == SCHEDULED,
        "java/lang/Runnable" if name==TIMER_TASK=>true,
        "java/lang/Runnable"|"java/util/concurrent/RunnableFuture" if matches!(name,super::futures::TASK|super::futures::SCHEDULED)=>true,
        "java/util/concurrent/RunnableFuture"|"java/util/concurrent/RunnableScheduledFuture"|"java/util/concurrent/Delayed"
            if name=="java/util/concurrent/ScheduledFuture"=>true,
        COMPLETION=>name==EXECUTOR_COMPLETION,
        "java/util/concurrent/Callable"=>name==ADAPTER,
        "java/util/concurrent/Future" => matches!(name, FORK_TASK|super::futures::TASK|super::futures::SCHEDULED|"java/util/concurrent/ScheduledFuture" | "java/util/concurrent/CompletableFuture"),
        super::futures::STAGE => name == super::futures::FUTURE,
        RUNNABLE => name == THREAD || name == "java/util/concurrent/CompletableFuture$Completion",
        _ => false,
    }
}

pub(super) fn convert(m: Member<'_>, from: &str, amount: i64, to: Option<&str>) -> Result<Value> {
    let unit = match m.name {
        "toNanos" => "NANOSECONDS",
        "toMicros" => "MICROSECONDS",
        "toMillis" => "MILLISECONDS",
        "toSeconds" => "SECONDS",
        "toMinutes" => "MINUTES",
        "toHours" => "HOURS",
        "toDays" => "DAYS",
        "convert" | "to" if to.is_some() => to.unwrap_or_default(),
        _ => return Err(Fault::missing(&m)),
    };
    let value = time_nanos(from, amount)? / time_nanos(unit, 1)?;
    Ok(Value::Long(value.clamp(i64::MIN.into(), i64::MAX.into()) as i64))
}

impl Execution<'_> {
    pub(crate) fn check_interrupted(&mut self)->Result<()>{
        let thread=self.current_thread()?;
        if self.field(thread,"interrupted").truth(){
            self.put(thread,"interrupted",false.into())?;
            return Err(Fault::new("java/lang/InterruptedException","interrupted"));
        }
        Ok(())
    }

    pub(crate) fn current_thread(&mut self) -> Result<Value> {
        if let Some(task) = self.active_worker() {
            let mut thread = self.field(task, "thread");
            if thread == Value::Null {
                thread = self.new_object(THREAD)?;
                let id = self.field(task, "id").int()?;
                let name = self.string(format!("Plugin worker {id}"))?;
                self.put(thread, "name", name)?;
                self.put(thread, "task", task)?;
                self.put(task, "thread", thread)?;
            }
            Ok(thread)
        } else { self.named(THREAD, "Server thread") }
    }

    fn thread_local_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let local = self.current_thread()?;
        let mut map = self.field(local, "locals");
        if map == Null {
            map = self.allocate("java/util/IdentityHashMap", Data::Map(Vec::new()))?;
            self.put(local, "locals", map)?;
        }
        let result = match m.name {
            "<init>" => Null,
            "withInitial" => {
                let value = self.new_object(LOCAL)?;
                self.put(value, "initial", arg(args, 0)?)?;
                value
            }
            "get" => {
                if let Some((_, value)) = self.pairs(map)?.iter().find(|(k, _)| *k == this) {
                    *value
                } else {
                    let initializer = self.field(this, "initial");
                    let value = if initializer == Null {
                        self.virtual_call(this, "initialValue", "()Ljava/lang/Object;", &[])?
                    } else { self.virtual_call(initializer, "get", "()Ljava/lang/Object;", &[])? };
                    self.map_put(map, this, value)?;
                    value
                }
            }
            "isSet" if m.class==FAST_LOCAL=>self.pairs(map)?.iter().any(|(key,_)|*key==this).into(),
            "getIfExists" if m.class==FAST_LOCAL=>self.pairs(map)?.iter().find(|(key,_)|*key==this).map_or(Null,|(_,v)|*v),
            "remove" if m.class==FAST_LOCAL=>{
                if let Some(i)=self.pairs(map)?.iter().position(|(key,_)|*key==this){
                    let (_,value)=self.pairs_mut(map)?.remove(i);
                    self.override_call(this,"onRemoval","(Ljava/lang/Object;)V",&[value])?;
                }
                Null
            }
            "initialValue" => Null,
            "set" => { self.map_put(map, this, arg(args, 0)?)?; Null }
            "remove" => { self.pairs_mut(map)?.retain(|(k, _)| *k != this); Null }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn atomic(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        if m.class.ends_with("/AtomicMarkableReference"){
            let reference=self.field(this,"reference");
            let mark=self.field(this,"mark");
            let result=match m.name{
                "isMarked"=>mark,
                "getReference"=>reference,
                "get"=>{self.object_mut(arg(args,0)?)?.data.array_set(0,mark)?;reference}
                "set"|"<init>"=>{
                    self.put(this,"reference",arg(args,0)?)?;
                    self.put(this,"mark",arg(args,1)?)?;
                    Null
                }
                "attemptMark"|"compareAndSet"|"weakCompareAndSet"=>{
                    let attempt=m.name=="attemptMark";
                    let matched=reference==arg(args,0)?&&(attempt||mark==arg(args,2)?);
                    if matched{
                        if !attempt{self.put(this,"reference",arg(args,1)?)?;}
                        self.put(this,"mark",arg(args,if attempt{1}else{3})?)?;
                    }
                    matched.into()
                }
                _=>return Ok(None)
            };
            return Ok(Some(result));
        }
        let array=m.class.ends_with("Array");
        if array&&m.name=="<init>"{
            let values=match arg(args,0)?{
                Int(length)=>{
                    if length<0{return Err(Fault::new("java/lang/NegativeArraySizeException",length.to_string()));}
                    self.vm.heap.reserve(length as usize*size_of::<Value>())?;
                    let zero=if m.class.ends_with("LongArray"){Long(0)}else if m.class.ends_with("IntegerArray"){Int(0)}else{Null};
                    vec![zero;length as usize]
                }
                source=>{
                    self.vm.heap.reserve(self.vm.heap.values(source)?.len()*size_of::<Value>())?;
                    self.vm.heap.values(source)?.to_vec()
                }
            };
            self.object_mut(this)?.data=Data::Values(values);
            return Ok(Some(Null));
        }
        if array&&m.name=="length"{return Ok(Some(Int(self.vm.heap.values(this)?.len() as i32)));}
        let updater=m.class.ends_with("FieldUpdater");
        if updater&&m.name=="newUpdater"{
            let class=arg(args,0)?;
            let name=self.text(*args.last().ok_or_else(||Fault::missing(&m))?)?.to_owned();
            let field=self.lookup_member(class,super::members::FIELD,&name,"",true)?;
            let flags=self.field(field,"modifiers").int()?;
            let desc=if args.len()==3{super::members::descriptor(self.text(arg(args,1)?)?)}
                else if m.class.contains("Integer"){"I".into()}else{"J".into()};
            if self.text(field)?!=desc || flags&0x48!=0x40{
                return Err(Fault::new("java/lang/IllegalArgumentException","expected volatile instance field of the specified type"));
            }
            let handle=self.allocate(m.class,Data::Text(format!("{}.{name}",self.text(class)?)))?;
            self.put(handle,"class",class)?;
            self.put(handle,"field",field)?;
            return Ok(Some(handle));
        }
        if !array&&!updater&&matches!(m.name,"incrementAndGet"|"getAndIncrement")&&self.field(this,ENTITY_COUNTER).truth(){
            let id=self.server_mut()?.next_entity_id();
            self.put(this,"value",Int(id))?;
            return Ok(Some(Int(if m.name=="incrementAndGet"{id}else{id-1})));
        }
        let key=if updater{self.text(this)?.to_owned()}else{"value".into()};
        let position=if array{Some(arg(args,0)?.int()? as usize)}else{None};
        let (target,args,get)=if let Some(index)=position{
            let current=*self.vm.heap.values(this)?.get(index).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()))?;
            (this,&args[1..],current)
        }else if updater{
            let target=arg(args,0)?;
            let ty=self.text(self.field(this,"class"))?.to_owned();
            if !self.is_instance(target,&ty)?{return Err(Fault::new("java/lang/ClassCastException",ty));}
            let desc=self.text(self.field(this,"field"))?;
            (target,&args[1..],self.object(target)?.get(&key).unwrap_or_else(||Value::zero(desc)))
        }else{(this,args,self.field(this,"value"))};
        let set=|vm:&mut Self,value|->Result<()>{
            if let Some(index)=position{
                *vm.vm.heap.values_mut(target)?.get_mut(index).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()))?=value;
                Ok(())
            }else{vm.put(target,&key,value)}
        };
        let first = || arg(args, 0);
        let result = match m.name {
            "<init>" => {
                let default = if m.class.ends_with("Long") { Long(0) } else if m.class.ends_with("Reference") { Null } else { Int(0) };
                self.put(target, &key, args.first().copied().unwrap_or(default))?;
                Null
            }
            "intValue" => Int(match get { Long(n) => n as i32, _ => get.int()? }),
            "longValue" => Long(match get { Int(n) => i64::from(n), _ => get.long()? }),
            "accumulateAndGet"|"getAndAccumulate"=>{
                let (name,desc)=match get{
                    Long(_)=>("applyAsLong","(JJ)J"),
                    Int(_)=>("applyAsInt","(II)I"),
                    _=>("apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;")
                };
                let value=self.virtual_call(arg(args,1)?,name,desc,&[get,first()?])?;
                set(self,value)?;
                if m.name=="getAndAccumulate"{get}else{value}
            }
            "getAndUpdate" | "updateAndGet" => {
                let (name, desc) = match get {
                    Long(_) => ("applyAsLong", "(J)J"),
                    Int(_) => ("applyAsInt", "(I)I"),
                    _ => ("apply", "(Ljava/lang/Object;)Ljava/lang/Object;"),
                };
                let new = self.virtual_call(first()?, name, desc, &[get])?;
                set(self,new)?;
                if m.name.starts_with("get") { get } else { new }
            }
            _=>{
                let Some((result,write))=super::variables::exchange(m.name,get,args)? else{return Ok(None);};
                if let Some(value)=write{set(self,value)?;}
                result
            }
        };
        Ok(Some(result))
    }

    fn thread_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let result = match m.name {
            "<init>" => {
                for (desc, &v) in m.arguments().zip(args) {
                    match desc {
                        "Ljava/lang/Runnable;" => self.put(this, "target", v)?,
                        "Ljava/lang/ThreadGroup;"=>self.put(this,"group",v)?,
                        "Ljava/lang/String;" => self.put(this, "name", v)?,
                        _ => (),
                    }
                }
                Null
            }
            "getThreadGroup" => {
                let group=self.field(this,"group");
                if group!=Null{group}else{self.named("java/lang/ThreadGroup","main")?}
            }
            "ofVirtual"|"ofPlatform"=>self.thread_builder(m.name=="ofVirtual")?,
            "isVirtual"=>self.field(this,"virtual").truth().into(),
            "startVirtualThread"=>{
                let builder=self.thread_builder(true)?;
                self.builder_thread(builder,arg(args,0)?,true)?
            }
            "currentThread" => self.current_thread()?,
            "dumpStack"=>{
                let mut text=String::from("java.lang.Exception: Stack trace");
                for frame in self.stack_trace(false)?{
                    text.push_str("\n\tat ");
                    text.push_str(&self.describe(frame,"")?);
                }
                self.log(crate::Log::Error,&text);
                Null
            }
            "getAllStackTraces"=>{
                let thread=self.current_thread()?;
                let frames=self.stack_trace(false)?;
                let trace=self.allocate("[Ljava/lang/StackTraceElement;",Data::Values(frames))?;
                let entries=self.allocate("java/util/HashMap",Data::Map(vec![(thread,trace)]))?;
                for other in self.scheduled_threads(){
                    if other!=thread{
                        let trace=self.allocate("[Ljava/lang/StackTraceElement;",Data::Values(Vec::new()))?;
                        self.map_put(entries,other,trace)?;
                    }
                }
                entries
            }
            "getStackTrace" => {
                let mut frames=Vec::new();
                if this==self.current_thread()?{
                    frames.push(self.trace_element(false,0,THREAD,m.name,m.descriptor)?);
                    frames.extend(self.stack_trace(false)?);
                }
                let base=if this==self.named(THREAD,"Server thread")?{SERVER_FRAMES}else{WORKER_FRAMES};
                for &(class,name,desc) in &base[base.len().saturating_sub(3usize.saturating_sub(frames.len()))..]{
                    frames.push(self.trace_element(false,self.owner,class,name,desc)?);
                }
                self.allocate("[Ljava/lang/StackTraceElement;", Data::Values(frames))?
            }
            "getName" => {
                let name = self.field(this, "name");
                if name != Null { name } else {
                    self.string(self.text(this).map_or_else(|_| format!("Thread-{}", this.index().unwrap_or(0)), str::to_owned))?
                }
            }
            "setName" => { self.put(this, "name", arg(args, 0)?)?; Null }
            "threadId" | "getId" => Value::Long(this.index()? as i64 + 1),
            "getState" => self.enum_value("java/lang/Thread$State", "RUNNABLE")?,
            "isDaemon" => self.field(this, "daemon").truth().into(),
            "setDaemon" => { self.put(this, "daemon", arg(args, 0)?)?; Null }
            "setPriority" => { self.put(this,"priority",arg(args,0)?)?; Null }
            "getPriority" => Value::Int(self.field(this,"priority").int().unwrap_or(5)),
            "setUncaughtExceptionHandler" => { self.put(this,"exceptionHandler",arg(args,0)?)?; Null }
            "getUncaughtExceptionHandler" => match self.field(this,"exceptionHandler") {
                Null => return self.thread_api(Member::new(m.class,"getThreadGroup","()Ljava/lang/ThreadGroup;"),this,args),
                handler => handler,
            },
            "getDefaultUncaughtExceptionHandler" | "setDefaultUncaughtExceptionHandler" => {
                let state=self.loader_object(self.principal)?;
                if m.name.starts_with("set") { self.put(state,"handler",arg(args,0)?)?; Null }
                else { self.field(state,"handler") }
            }
            "getContextClassLoader" | "setContextClassLoader" => {
                let default=self.loader_object(self.principal)?;
                let scope=if this==self.named(THREAD, "Server thread")?{default}else{this};
                if m.name=="setContextClassLoader"{
                    self.put(scope,"contextLoader",arg(args,0)?)?;
                    Null
                }else{
                    let loader=self.field(scope,"contextLoader");
                    if loader==Null{default}else{loader}
                }
            }
            "sleep" => {
                let millis=arg(args,0)?.long()?;
                let nanos=args.get(1).map_or(Ok(0),|value|value.int())?;
                if millis<0 || !(0..1_000_000).contains(&nanos){
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid sleep duration"));
                }
                self.check_interrupted()?;
                if let Some(task)=self.active_worker()&&(millis!=0||nanos!=0){
                    let wake=super::monotonic_nanos().saturating_add(millis.saturating_mul(1_000_000).saturating_add(i64::from(nanos)));
                    self.put(task,"wakeAt",Value::Long(wake))?;
                    return Err(self.pause_worker(time_ticks("MILLISECONDS",millis.saturating_add(i64::from(nanos>0)))?,false));
                }
                self.step_worker(0)?;
                self.check_interrupted()?;
                Null
            }
            "yield"|"onSpinWait" if self.active_worker().is_some()=>return Err(self.pause_worker(1,false)),
            "yield"|"onSpinWait"=>{self.step_worker(0)?;Null},
            "join"=>{
                let task=self.field(this,"task");
                if task!=Null{
                    let target=self.field(task,"id").int()?;
                    let millis=args.first().and_then(|millis|millis.long().ok()).unwrap_or(0);
                    let until=crate::api::scheduler::shutdown_deadline(if millis>0{i128::from(millis)*1_000_000}else{i128::MAX});
                    while self.task_pending(task)&&(self.step_worker(target.saturating_sub(1))?||self.wait_timed_workers(until)?){}
                    let timed=millis>0;
                    if self.task_pending(task)&&!(timed&&self.active_worker().is_none()){return Err(self.pause_worker(1,true));}
                }
                Null
            }
            "start" => {
                if self.field(this, "task") != Null {
                    return Err(Fault::new("java/lang/IllegalThreadStateException", "thread already started"));
                }
                let task = self.defer(this, 1, None)?;
                self.put(task, "thread", this)?;
                self.put(this, "task", task)?;
                Null
            }
            "run" => {
                let action = self.field(this, "target");
                if self.field(this,"block")!=Null{self.virtual_call(self.field(this,"block"),"invoke","()Ljava/lang/Object;",&[])?;}
                else if action != Null { self.virtual_call(action, "run", "()V", &[])?; }
                Null
            }
            "isAlive" => {
                let task = self.field(this, "task");
                (task != Null && self.task_pending(task)).into()
            }
            "isInterrupted" => self.field(this, "interrupted").truth().into(),
            "interrupted" => {
                let thread = self.current_thread()?;
                let interrupted = self.field(thread, "interrupted").truth();
                self.put(thread, "interrupted", false.into())?;
                interrupted.into()
            }
            "interrupt" => {
                self.put(this, "interrupted", true.into())?;
                let task = self.field(this, "task");
                if task != Null && !self.wake_parked(this)? { self.cancel_task(self.field(task, "id").int()?)?; }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn thread_builder(&mut self,virtual_thread:bool)->Result<Value>{
        let builder=self.new_object(if virtual_thread{VIRTUAL}else{PLATFORM})?;
        if virtual_thread{
            self.put(builder,"virtual",true.into())?;
            self.put(builder,"setDaemon",true.into())?;
        }
        Ok(builder)
    }

    fn builder_thread(&mut self,builder:Value,action:Value,start:bool)->Result<Value>{
        let call=Member::new(FACTORY,"newThread","(Ljava/lang/Runnable;)Ljava/lang/Thread;");
        let thread=self.thread_factory(call,builder,&[action])?.ok_or_else(||Fault::missing(&call))?;
        if start{self.virtual_call(thread,"start","()V",&[])?;}
        Ok(thread)
    }

    fn builder_call(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let illegal=||Fault::new("java/lang/IllegalArgumentException","invalid thread builder argument");
        let value=match m.name{
            "name"=>{
                let prefix=arg(args,0)?;
                self.text(prefix)?;
                let counter=args.get(1).copied().unwrap_or_default();
                if counter!=Value::Null&&counter.long()?<0{return Err(illegal());}
                self.put(this,"name",prefix)?;
                self.put(this,"counter",counter)?;
                this
            }
            "priority"|"daemon"|"uncaughtExceptionHandler"|"inheritInheritableThreadLocals"|"group"|"stackSize"=>{
                let key=match m.name{
                    "daemon"=>"setDaemon",
                    "priority"=>"setPriority",
                    "uncaughtExceptionHandler"=>"setUncaughtExceptionHandler",
                    _=>m.name,
                };
                let value=if args.is_empty()&&m.name=="daemon"{true.into()}else{arg(args,0)?};
                if m.name=="priority"&&!(1..=10).contains(&value.int()?)||m.name=="stackSize"&&value.long()?<0{return Err(illegal());}
                self.put(this,key,value)?;
                this
            }
            "start"|"unstarted"=>self.builder_thread(this,arg(args,0)?,m.name=="start")?,
            "factory"=>return self.thread_factory(m,this,args),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn thread_factory(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int,Null};
        let result = match m.name {
            "<init>" => Null,
            "setNameFormat" | "setPriority" | "setDaemon" | "setUncaughtExceptionHandler" | "setThreadFactory" => {
                let value = arg(args,0)?;
                if m.name == "setPriority" && !(1..=10).contains(&value.int()?) {
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid thread priority"));
                }
                self.put(this,m.name,value)?;
                this
            }
            "build"|"factory" => {
                let thread_factory = self.allocate(FACTORY,Data::Empty)?;
                self.object_mut(thread_factory)?.fields = self.object(this)?.fields.clone();
                thread_factory
            }
            "newThread" => {
                let parent = self.field(this, "setThreadFactory");
                let thread = if parent != Null {
                    self.virtual_call(parent,"newThread",m.descriptor,args)?
                } else {
                    let thread = self.new_object(THREAD)?;
                    self.put(thread,"target",arg(args,0)?)?;
                    thread
                };
                let name=self.field(this,"name");
                if name!=Null{
                    let name=if let Value::Long(n)=self.field(this,"counter"){
                        let name=self.string(format!("{}{n}",self.text(name)?))?;
                        self.put(this,"counter",Value::Long(n.wrapping_add(1)))?;
                        name
                    }else{name};
                    self.put(thread,"name",name)?;
                }
                if let Ok(template) = self.text(self.field(this,"setNameFormat")) {
                    let template = template.to_owned();
                    let n = self.field(this,"sequence").int().unwrap_or_default();
                    let name = self.string_format(&template,&[Int(n)])?;
                    self.put(this,"sequence",Int(n.wrapping_add(1)))?;
                    self.put(thread,"name",name)?;
                }
                for (key,prop) in [("virtual","virtual"),("group","group"),("inheritInheritableThreadLocals","inheritInheritableThreadLocals"),("setDaemon","daemon"),("setPriority","priority"),("setUncaughtExceptionHandler","exceptionHandler")] {
                    let value = self.field(this,key);
                    if value != Null { self.put(thread,prop,value)?; }
                }
                thread
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn keep_alive(&mut self,pool:Value,time:Value,unit:Value)->Result<()>{
        let nanos=time_nanos(self.text(unit)?,time.long()?)?;
        if nanos<0||nanos==0&&self.field(pool,"timeout").truth(){
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid keep alive time"));
        }
        self.put(pool,"keepAlive",Value::Long(nanos.min(i128::from(i64::MAX)) as i64))
    }

    fn executor_time(&mut self)->Result<i64>{
        let tick=self.invoke(Member::new("org/bukkit/Bukkit","getCurrentTick","()I"),None,&[],false)?;
        Ok(i64::from(tick.int()? as u32)*50_000_000)
    }

    fn drain_executor(&mut self,pool:Value,timeout:i128)->Result<()>{
        self.check_interrupted()?;
        if timeout<=0{return Ok(());}
        let limit=u64::try_from(timeout).ok().and_then(|nanos|std::time::Instant::now().checked_add(std::time::Duration::from_nanos(nanos)));
        let until=crate::api::scheduler::shutdown_deadline(timeout);
        loop{
            let now=self.executor_time()?;
            let deadline=i128::from(now)+timeout;
            let mut delayed=Vec::new();
            for (id,action,repeating) in self.pool_tasks(pool){
                if repeating{continue;}
                if let Value::Long(due)=self.field(action,"executorDue"){
                    if i128::from(due)>deadline{continue;}
                    delayed.push((due,id,action));
                }else{
                    delayed.push((0,id,action));
                }
            }
            delayed.sort_by_key(|&(due,id,_)|(due,id));
            let mut progressed=false;
            for (due,id,action) in delayed{
                let mut id=id;
                if due>now.saturating_add(50_000_000){
                    let future=match self.field(action,"executorFuture"){
                        Value::Null=>action,
                        value=>value,
                    };
                    let scheduled=self.field(future,"scheduled");
                    if self.field(future,"running").truth()||self.field(scheduled,"id")!=Value::Int(id)
                        ||!self.cancel_task(id)?{continue;}
                    let ready=self.defer(action,1,None)?;
                    self.put(ready,"pool",pool)?;
                    self.put(ready,"channelTask",self.field(scheduled,"channelTask"))?;
                    self.put(action,"executorDue",Value::Null)?;
                    self.put(future,"scheduled",ready)?;
                    if action!=future{
                        self.put(ready,"thread",action)?;
                        self.put(action,"task",ready)?;
                    }
                    id=self.field(ready,"id").int()?;
                }
                progressed|=self.step_pool(id-1,Some(pool))?;
            }
            if self.pool_tasks(pool).is_empty()||limit.is_some_and(|limit|std::time::Instant::now()>=limit){return Ok(());}
            if !progressed{
                if self.step_other_threads()?{std::thread::sleep(std::time::Duration::from_millis(1));}
                else if !self.wait_timed_workers(until)?{return Ok(());}
            }
            self.check_interrupted()?;
        }
    }

    fn step_other_threads(&mut self)->Result<bool>{
        let mut ran=false;
        for thread in self.scheduled_threads(){
            let task=self.field(thread,"task");
            let Value::Int(id)=self.field(task,"id")else{continue};
            let notified=self.field(task,"notified");
            self.put(task,"notified",true.into())?;
            ran|=self.step_pool(id-1,None)?;
            if self.field(task,"notified").truth(){self.put(task,"notified",notified)?;}
        }
        Ok(ran)
    }

    pub(super) fn concurrent(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let listening=matches!(self.vm.heap.class(this).ok(),Some(super::guava::LISTENING|super::guava::LISTENING_SCHEDULED));
        let this=if listening||self.vm.heap.class(this).ok()==Some(DELAYED){self.object(this)?.get("executor").unwrap_or(this)}else{this};
        let result = match (m.class, m.name) {
            (EXECUTOR_COMPLETION,"<init>")=>{
                self.object(first()?)?;
                let queue=if let Some(&queue)=args.get(1){self.object(queue)?;queue}else{
                    self.allocate("java/util/concurrent/LinkedBlockingQueue",Data::Values(Vec::new()))?
                };
                self.put(this,"completionQueue",queue)?;
                self.put(this,"executor",first()?)?;
                Null
            }
            (COMPLETION|EXECUTOR_COMPLETION,"submit")=>{
                let task=self.future_task(first()?,args.get(1).copied(),false)?;
                self.put(task,"completionQueue",self.field(this,"completionQueue"))?;
                self.virtual_call(self.field(this,"executor"),"execute","(Ljava/lang/Runnable;)V",&[task])?;
                task
            }
            (COMPLETION|EXECUTOR_COMPLETION,"poll"|"take")=>{
                let desc=if args.is_empty(){"()Ljava/lang/Object;"}else{"(JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;"};
                self.virtual_call(self.field(this,"completionQueue"),m.name,desc,args)?
            }
            (class,"<init>") if class.starts_with("java/util/concurrent/ThreadPoolExecutor$")&&class.ends_with("Policy")=>Null,
            (class,"rejectedExecution") if class.starts_with("java/util/concurrent/ThreadPoolExecutor$")=>match class.rsplit('$').next(){
                Some("AbortPolicy")=>return Err(Fault::new("java/util/concurrent/RejectedExecutionException","task rejected by executor")),
                Some("CallerRunsPolicy") if !self.field(arg(args,1)?,"shutdown").truth()=>self.virtual_call(first()?,"run","()V",&[])?,
                Some("DiscardOldestPolicy") if !self.field(arg(args,1)?,"shutdown").truth()=>{
                    let pool=arg(args,1)?;
                    if let Some((id,_,_))=self.pool_tasks(pool).into_iter().next(){self.cancel_task(id)?;}
                    self.virtual_call(pool,"execute","(Ljava/lang/Runnable;)V",&[first()?])?
                }
                _=>Null,
            },
            (TIMER|TIMER_TASK,"<init>")=>Null,
            (TIMER,"cancel")=>{
                self.put(this,"shutdown",true.into())?;
                for (id,_,_) in self.pool_tasks(this){self.cancel_task(id)?;}
                Null
            }
            (TIMER,"purge")=>Value::Int(0),
            (TIMER,"schedule"|"scheduleAtFixedRate")=>{
                let action=arg(args,0)?;
                let start=arg(args,1)?;
                if self.field(this,"shutdown").truth()||self.field(action,"timerTask")!=Null||self.field(action,"cancelled").truth(){
                    return Err(Fault::new("java/lang/IllegalStateException","task already scheduled or cancelled"));
                }
                let now=jiff::Timestamp::now().as_millisecond();
                let first=if let Value::Long(delay)=start{
                    if delay<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative delay"));}
                    now.checked_add(delay).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid time"))?
                }else{self.field(start,"millis").long()?};
                let period=args.get(2).copied().map(Value::long).transpose()?;
                if first<0||period.is_some_and(|v|v<=0){return Err(Fault::new("java/lang/IllegalArgumentException","invalid timer interval"));}
                let task=self.defer(action,time_ticks("MILLISECONDS",first.saturating_sub(now))?,period.map(|ms|time_ticks("MILLISECONDS",ms)).transpose()?)?;
                self.put(task,"pool",this)?;
                self.put(task,"timerNext",Value::Long(first))?;
                self.put(task,"timerPeriod",Value::Long(period.unwrap_or(0)))?;
                self.put(task,"fixedRate",(m.name=="scheduleAtFixedRate").into())?;
                self.put(action,"timerTask",task)?;
                Null
            }
            (TIMER_TASK,"cancel")=>{
                let task=self.field(this,"timerTask");
                self.put(this,"cancelled",true.into())?;
                if task!=Null{self.cancel_task(self.field(task,"id").int()?)?.into()}else{false.into()}
            }
            (TIMER_TASK,"scheduledExecutionTime")=>Value::Long(self.field(this,"timerTime").long().unwrap_or(0)),
            ("java/lang/ThreadGroup","<init>")=>{
                let name=*args.last().ok_or_else(Fault::null)?;
                self.object_mut(this)?.data=Data::Text(self.text(name)?.to_owned());
                if args.len()>1{self.put(this,"parent",args[0])?;}
                Null
            }
            ("java/lang/ThreadGroup","interrupt")=>{self.interrupt_group(this)?;Null}
            ("java/lang/ThreadGroup","getParent")=>self.field(this,"parent"),
            ("java/lang/ThreadGroup","getName")=>self.string(self.text(this)?.to_owned())?,
            ("java/lang/ThreadGroup","uncaughtException")=>{
                let parent=self.field(this,"parent");
                let handler=if parent!=Null{parent}else{
                    let loader=self.loader_object(self.principal)?;
                    self.field(loader,"handler")
                };
                if handler!=Null{
                    self.virtual_call(handler,"uncaughtException","(Ljava/lang/Thread;Ljava/lang/Throwable;)V",args)?;
                }else if !self.is_instance(arg(args,1)?,"java/lang/ThreadDeath")?{
                    let name=self.virtual_call(arg(args,0)?,"getName","()Ljava/lang/String;",&[])?;
                    let error=self.throwable(arg(args,1)?)?;
                    let message=format!("Exception in thread \"{}\" {error}",self.text(name)?);
                    self.log(crate::Log::Error,&message);
                }
                Null
            }
            ("io/netty/util/concurrent/DefaultThreadFactory","<init>")=>{
                let prefix=self.text(arg(args,0)?)?.replace('%',"%%");
                let template=self.string(format!("{prefix}-thread-%d"))?;
                self.put(this,"setNameFormat",template)?;
                for (ty,&arg) in m.arguments().zip(args) {
                    match ty {
                        "Z"=>self.put(this,"setDaemon",arg)?,
                        "I"=>self.put(this,"setPriority",arg)?,
                        _=>(),
                    }
                }
                Null
            }
            ("io/netty/util/concurrent/DefaultThreadFactory","newThread")=>return self.thread_factory(m,this,args),
            (VIRTUAL|PLATFORM|BUILDER,_)=>return self.builder_call(m,this,args),
            (THREAD | "java/util/concurrent/ForkJoinWorkerThread", _) => return self.thread_api(m, this, args),
            (LOCAL | FAST_LOCAL | "java/lang/InheritableThreadLocal", _) => return self.thread_local_api(m, this, args),
            ("kotlin/concurrent/ThreadsKt","thread$default"|"thread")=>{
                let mask=args.get(6).copied().unwrap_or(Value::Int(0)).int()?;
                let thread=self.new_object(THREAD)?;
                self.put(thread,"block",arg(args,5)?)?;
                for (i,key) in [(1,"daemon"),(2,"contextLoader"),(3,"name"),(4,"priority")]{
                    let value=arg(args,i)?;
                    if mask&(1<<i)==0&&value!=Null&&(i!=4||value.int()?>0){self.put(thread,key,value)?;}
                }
                if mask&1!=0||arg(args,0)?.truth(){self.thread_api(Member::new(THREAD,"start","()V"),thread,&[])?;}
                thread
            }
            (UNIT,"toChronoUnit")=>{
                let name=match self.text(this)?{"NANOSECONDS"=>"NANOS","MICROSECONDS"=>"MICROS","MILLISECONDS"=>"MILLIS",unit=>unit}.to_owned();
                self.enum_value("java/time/temporal/ChronoUnit",&name)?
            }
            (UNIT,"of")=>{
                let name=match self.text(first()?)?{
                    "NANOS"=>"NANOSECONDS","MICROS"=>"MICROSECONDS","MILLIS"=>"MILLISECONDS",
                    unit@("SECONDS"|"MINUTES"|"HOURS"|"DAYS")=>unit,
                    _=>return Err(Fault::new("java/lang/IllegalArgumentException","unsupported time unit")),
                }.to_owned();
                self.named(UNIT,&name)?
            }
            (UNIT,"sleep")=>{
                let nanos=time_nanos(self.text(this)?,first()?.long()?)?.max(0);
                let millis=Value::Long((nanos/1_000_000).min(i64::MAX.into()) as i64);
                let rest=Value::Int((nanos%1_000_000) as i32);
                self.thread_api(Member::new(THREAD,"sleep","(JI)V"),Value::Null,&[millis,rest])?;
                Value::Null
            }
            (UNIT, "convert") => convert(m, self.text(arg(args, 1)?)?, first()?.long()?, Some(self.text(this)?))?,
            (UNIT, name) if name.starts_with("to") => convert(m, self.text(this)?, first()?.long()?, None)?,
            ("java/util/concurrent/atomic/LongAccumulator",name)=>{
                let value=self.field(this,"value");
                match name{
                    "<init>"=>{
                        self.object(first()?)?;
                        self.put(this,"operator",first()?)?;
                        self.put(this,"identity",arg(args,1)?)?;
                        self.put(this,"value",arg(args,1)?)?;
                        Null
                    }
                    "accumulate"=>{
                        let next=self.virtual_call(self.field(this,"operator"),"applyAsLong","(JJ)J",&[value,first()?])?;
                        self.put(this,"value",next)?;
                        Null
                    }
                    "reset"|"getThenReset"=>{
                        self.put(this,"value",self.field(this,"identity"))?;
                        if name=="reset"{Null}else{value}
                    }
                    "longValue"|"get"=>value,
                    "intValue"=>Int(value.long()? as i32),
                    "floatValue"=>Value::Float(value.long()? as f32),
                    "doubleValue"=>Value::Double(value.long()? as f64),
                    _=>return Ok(None)
                }
            }
            (class, _) if class.starts_with("java/util/concurrent/atomic/Atomic") => return self.atomic(m, this, args),
            (EXECUTORS,"newThreadPerTaskExecutor"|"newVirtualThreadPerTaskExecutor")=>{
                let factory=if m.name=="newVirtualThreadPerTaskExecutor"{
                    let builder=self.thread_builder(true)?;
                    self.virtual_call(builder,"factory","()Ljava/util/concurrent/ThreadFactory;",&[])?
                }else{first()?};
                self.object(factory)?;
                let executor=self.new_object(SERVICE)?;
                self.put(executor,"factory",factory)?;
                executor
            }
            (EXECUTORS,"callable") if m.descriptor.starts_with("(Ljava/lang/Runnable;")=>{
                self.object(first()?)?;
                let adapter=self.new_object(ADAPTER)?;
                self.put(adapter,"task",first()?)?;
                self.put(adapter,"result",args.get(1).copied().unwrap_or(Null))?;
                adapter
            }
            (_,"call") if self.vm.heap.class(this).ok()==Some(ADAPTER)=>{
                self.virtual_call(self.field(this,"task"),"run","()V",&[])?;
                self.field(this,"result")
            }
            (EXECUTORS,"unconfigurableScheduledExecutorService")=>{
                self.object(first()?)?;
                let wrapper=self.new_object(DELAYED)?;
                self.put(wrapper,"executor",first()?)?;
                wrapper
            }
            (SERVICE|DELAYED|ABSTRACT|POOL|SCHEDULED|FORK,"invokeAll")=>{
                let worker=self.current_thread()?;
                let mut list=self.field(worker,"pendingInvokeAll");
                if list!=Null{self.put(worker,"pendingInvokeAll",Null)?;}
                if list==Null{
                    let timeout=if args.len()==3{time_nanos(self.text(args[2])?,args[1].long()?)?}else{i128::MAX};
                    let deadline=i128::from(super::monotonic_nanos()).saturating_add(timeout).clamp(0,i128::from(i64::MAX)) as i64;
                    let mut tasks=Vec::new();
                    for callable in self.iterable_items(first()?)?{
                        self.object(callable)?;
                        tasks.push(self.future_task(callable,None,listening)?);
                    }
                    list=self.list(tasks.clone())?;
                    self.put(list,"deadline",Value::Long(deadline))?;
                    for task in tasks{
                        if super::monotonic_nanos()>=deadline{break;}
                        self.virtual_call(this,"execute","(Ljava/lang/Runnable;)V",&[task])?;
                    }
                }
                let deadline=self.field(list,"deadline").long()?;
                for task in self.vm.heap.values(list)?.into_owned(){
                    while !self.field(task,"done").truth(){
                        if super::monotonic_nanos()>=deadline{
                            self.virtual_call(task,"cancel","(Z)Z",&[true.into()])?;
                            break;
                        }
                        if !self.step_worker(0)?{
                            let pause=self.pause_worker(1,true);
                            if self.suspended.is_some(){self.put(worker,"pendingInvokeAll",list)?;}
                            return Err(pause);
                        }
                    }
                }
                list
            }
            (EXECUTORS,"newWorkStealingPool")=>{
                let size=args.first().copied().unwrap_or(Int(1));
                let pool=self.new_object(FORK)?;
                self.concurrent(Member::new(FORK,"<init>","(I)V"),pool,&[size])?;
                self.put(pool,"asyncMode",true.into())?;
                pool
            }
            (EXECUTORS, "newFixedThreadPool" | "newSingleThreadExecutor" | "newCachedThreadPool"
                | "newScheduledThreadPool" | "newSingleThreadScheduledExecutor") => {
                let pool = self.new_object(if m.name.contains("Scheduled") { SCHEDULED } else { POOL })?;
                let size = if m.name.contains("Single"){1}else if m.name=="newCachedThreadPool"{0}else{first()?.int()?};
                if size<0||size==0&&m.name=="newFixedThreadPool"{return Err(Fault::new("java/lang/IllegalArgumentException","invalid pool size"));}
                self.put(pool, "size", Int(size))?;
                let unbounded=m.name.contains("Scheduled")||m.name=="newCachedThreadPool";
                self.put(pool,"maximumSize",Int(if unbounded{i32::MAX}else{size}))?;
                if m.name=="newCachedThreadPool"{self.put(pool,"keepAlive",Value::Long(60_000_000_000))?;}
                if let Some(&factory @ Value::Ref(_)) = args.last() { self.put(pool, "factory", factory)?; }
                pool
            }
            (EXECUTORS, "defaultThreadFactory") => self.new_object(FACTORY)?,
            (FACTORY, "newThread") => return self.thread_factory(m,this,args),
            (FORK_TASK,"<init>")=>Null,
            (FORK_TASK,"fork")=>{
                let task=self.defer(this,1,None)?;
                self.put(this,"scheduled",task)?;
                this
            }
            (FORK_TASK,"run"|"join"|"invoke"|"quietlyInvoke"|"quietlyJoin"|"get")=>{
                if self.field(this,"cancelled").truth(){return Err(Fault::new("java/util/concurrent/CancellationException","task cancelled"));}
                if !self.field(this,"completed").truth(){
                    let scheduled=self.field(this,"scheduled");
                    if scheduled!=Null{self.cancel_task(self.field(scheduled,"id").int()?)?;}
                    if self.virtual_call(this,"exec","()Z",&[])?.truth(){self.put(this,"completed",true.into())?;}
                }
                if m.result()=="V"{Null}else{self.virtual_call(this,"getRawResult","()Ljava/lang/Object;",&[])?}
            }
            (FORK_TASK,"isDone"|"isCompletedNormally")=>self.field(this,"completed").truth().into(),
            (FORK_TASK,"isCancelled")=>self.field(this,"cancelled").truth().into(),
            (FORK_TASK,"cancel")=>{
                if self.field(this,"completed").truth(){false.into()}else{
                    let task=self.field(this,"scheduled");
                    if task!=Null{self.cancel_task(self.field(task,"id").int()?)?;}
                    self.put(this,"cancelled",true.into())?;
                    self.put(this,"completed",true.into())?;
                    true.into()
                }
            }
            (FORK_TASK,"reinitialize")=>{
                for field in ["completed","cancelled","scheduled"]{self.put(this,field,Null)?;}
                Null
            }
            (FORK, "commonPool") => self.named(FORK,"commonPool")?,
            (FORK, "getCommonPoolParallelism") => Int(1),
            (FORK, "getParallelism" | "getPoolSize") => Int(self.field(this,"size").int().unwrap_or(1)),
            (FORK, "getQueuedSubmissionCount" | "getActiveThreadCount") => {
                let jobs = self.pool_tasks(this);
                Int(if m.name == "getActiveThreadCount" { jobs.iter().filter(|item| item.2).count() }
                    else { jobs.len() } as i32)
            }
            (FORK, "<init>") => {
                let size = args.first().copied().unwrap_or(Int(1));
                if size.int()? < 1 { return Err(Fault::new("java/lang/IllegalArgumentException","invalid parallelism")); }
                self.put(this,"size",size)?;
                for (key, &v) in ["workerFactory","exceptionHandler","asyncMode"].iter().zip(args.iter().skip(1)) {
                    self.put(this,key,v)?;
                }
                Null
            }
            (ABSTRACT,"<init>")=>{
                self.put(this,"shutdown",false.into())?;
                Null
            }
            (ABSTRACT,"newTaskFor"|"submit")=>{
                let default=m.descriptor.starts_with("(Ljava/lang/Runnable;").then(||args.get(1).copied().unwrap_or_default());
                let task=self.future_task(first()?,default,false)?;
                if m.name=="submit"{self.virtual_call(this,"execute","(Ljava/lang/Runnable;)V",&[task])?;}
                task
            }
            (POOL|SCHEDULED,"setRejectedExecutionHandler")=>{
                if first()?==Null{return Err(Fault::null());}
                self.put(this,"handler",first()?)?;
                Null
            }
            (POOL|SCHEDULED,"getRejectedExecutionHandler")=>match self.field(this,"handler"){
                Null=>self.named("java/util/concurrent/ThreadPoolExecutor$AbortPolicy","default")?,
                handler=>handler,
            },
            (POOL | SCHEDULED, "<init>") => {
                self.put(this, "size", first()?)?;
                if m.descriptor.starts_with("(II"){
                    self.put(this,"maximumSize",arg(args,1)?)?;
                    self.keep_alive(this,arg(args,2)?,arg(args,3)?)?;
                }
                for (desc, &v) in m.arguments().zip(args) {
                    if desc.ends_with("/RejectedExecutionHandler;"){
                        if v==Null{return Err(Fault::null());}
                        self.put(this,"handler",v)?;
                    }
                    if desc.ends_with("/ThreadFactory;") { self.put(this, "factory", v)?; }
                    if desc.ends_with("/BlockingQueue;"){self.put(this,"queue",v)?;}
                }
                Null
            }
            (SCHEDULED, "setExecuteExistingDelayedTasksAfterShutdownPolicy" | "setContinueExistingPeriodicTasksAfterShutdownPolicy" | "setRemoveOnCancelPolicy") => {
                self.put(this, &m.name[3..], first()?)?;
                Null
            }
            (SCHEDULED, "getExecuteExistingDelayedTasksAfterShutdownPolicy" | "getContinueExistingPeriodicTasksAfterShutdownPolicy" | "getRemoveOnCancelPolicy") => {
                self.object(this)?.get(&m.name[3..]).unwrap_or_else(|| m.name.starts_with("getExecute").into())
            }
            (POOL | SCHEDULED,"getQueue")=>{
                let queue=self.field(this,"queue");
                if queue==Null{
                    let queue=self.allocate("java/util/concurrent/LinkedBlockingQueue",Data::Values(Vec::new()))?;
                    self.put(this,"queue",queue)?;
                    queue
                }else{queue}
            }
            (POOL | SCHEDULED, "setThreadFactory") => { self.put(this, "factory", first()?)?; Null }
            (POOL | SCHEDULED,"getActiveCount")=>Int(i32::from(self.active_worker().is_some_and(|task|self.field(task,"pool")==this))),
            (POOL | SCHEDULED,"getPoolSize")=>Int(self.pool_tasks(this).len().min(self.field(this,"size").int().unwrap_or_default().max(1) as usize) as i32),
            (POOL | SCHEDULED,"getMaximumPoolSize")=>self.object(this)?.get("maximumSize").unwrap_or_else(||self.field(this,"size")),
            (POOL | SCHEDULED, "getCorePoolSize") => self.field(this, "size"),
            (POOL | SCHEDULED, "prestartAllCoreThreads") => Int(0),
            (POOL | SCHEDULED,"getKeepAliveTime")=>{
                let nanos=self.field(this,"keepAlive").long().unwrap_or(0);
                Value::Long((i128::from(nanos)/time_nanos(self.text(first()?)?,1)?) as i64)
            }
            (POOL | SCHEDULED,"setKeepAliveTime")=>{self.keep_alive(this,first()?,arg(args,1)?)?;Null}
            (POOL | SCHEDULED,"setCorePoolSize"|"setMaximumPoolSize")=>{
                let value=first()?.int()?;
                let key=if m.name=="setCorePoolSize"{"size"}else{"maximumSize"};
                let (core,max)=if key=="size"{(value,self.field(this,"maximumSize").int().unwrap_or(i32::MAX))}else{(self.field(this,"size").int()?,value)};
                if core<0||core>max||max<=0{return Err(Fault::new("java/lang/IllegalArgumentException","invalid pool size"));}
                self.put(this,key,Int(value))?;
                Null
            }
            (POOL | SCHEDULED, "allowCoreThreadTimeOut") => { self.put(this, "timeout", first()?)?; Null }
            (POOL | SCHEDULED, "allowsCoreThreadTimeOut") => self.field(this, "timeout").truth().into(),
            (EXEC | SERVICE | DELAYED | FORK | POOL | SCHEDULED, "execute" | "schedule" | "scheduleAtFixedRate"
              | "scheduleWithFixedDelay" | "submit") if m.descriptor.starts_with("(Ljava/lang/Runnable;")||m.descriptor.starts_with("(Ljava/util/concurrent/Callable;") => {
                if matches!(m.class, EXEC | SERVICE | DELAYED)
                    && this != Null
                    && let Ok(ty) = self.vm.heap.class(this).map(str::to_owned)
                    && ty.starts_with("io/netty/")
                    && let Some(value) = self.api(Member::new(&ty, m.name, m.descriptor), this, args)?
                {
                    return Ok(Some(value));
                }
                let nested=self.vm.heap.class(this).ok()==Some(FORK)
                    &&self.active_worker().is_some_and(|task|self.field(task,"pool")==this)
                    &&!self.field(this,"stopped").truth();
                let (delay, period) = if m.name.starts_with("schedule") {
                    let unit = self.text(*args.last().ok_or_else(|| Fault::missing(&m))?)?;
                    let delay = time_ticks(unit, arg(args, 1)?.long()?)?;
                    let period = if args.len() == 4 { Some(time_ticks(unit, args[2].long()?)?) } else { None };
                    (delay, period)
                } else { (self.field(this,"delay").long().unwrap_or(1) as u64, None) };
                let factory = self.field(this, "factory");
                let action=if matches!(m.name,"submit"|"schedule"){
                    let default=m.descriptor.starts_with("(Ljava/lang/Runnable;").then(||{
                        if m.name=="schedule"{Null}else{args.get(1).copied().unwrap_or_default()}
                    });
                    if m.name=="schedule"&&!listening{
                        self.future_task_as(first()?,default,super::futures::SCHEDULED)?
                    }else{self.future_task(first()?,default,listening)?}
                }else{first()?};
                if self.field(this,"shutdown").truth()&&!nested{
                    let handler=self.field(this,"handler");
                    if handler==Null{return Err(Fault::new("java/util/concurrent/RejectedExecutionException","executor shut down"));}
                    self.virtual_call(handler,"rejectedExecution","(Ljava/lang/Runnable;Ljava/util/concurrent/ThreadPoolExecutor;)V",&[action,this])?;
                    return Ok(Some(if m.result()=="V"{Null}else{action}));
                }
                if self.field(this,"direct").truth(){
                    self.virtual_call(action,"run","()V",&[])?;
                    return Ok(Some(if m.result()=="V"{Null}else{action}))
                }
                let task = if factory == Null { self.defer(action, delay, period)? } else {
                    let thread = self.virtual_call(factory, "newThread", "(Ljava/lang/Runnable;)Ljava/lang/Thread;", &[action])?;
                    let task = self.defer(thread, delay, period)?;
                    self.put(task, "thread", thread)?;
                    self.put(thread, "task", task)?;
                    task
                };
                self.put(task, "pool", this)?;
                self.put(task, "command", action)?;
                if m.name=="schedule"{
                    let delay=time_nanos(self.text(arg(args,2)?)?,arg(args,1)?.long()?)?.clamp(0,i128::from(i64::MAX));
                    let due=self.executor_time()?.saturating_add(delay as i64);
                    let worker=if factory==Null{action}else{self.field(task,"thread")};
                    self.put(worker,"executorDue",Value::Long(due))?;
                    if worker!=action{self.put(worker,"executorFuture",action)?;}
                }
                if self.channel_loop != Null
                    || self
                        .active_worker()
                        .is_some_and(|worker| self.field(worker, "channelTask").truth())
                {
                    self.put(task, "channelTask", true.into())?;
                }
                if matches!(m.name,"execute"|"submit")&&delay<=1&&!self.field(this,"shutdown").truth() {
                    self.run_after_call(task)?;
                }
                if m.result()=="V"{Null}else if action!=first()?{
                    self.put(action,"scheduled",task)?;
                    action
                }else{task}
            }
            (SERVICE | DELAYED | FORK | POOL | SCHEDULED, "isShutdown") => self.field(this, "shutdown").truth().into(),
            (SERVICE | DELAYED | FORK | POOL | SCHEDULED, "isTerminated" | "awaitTermination") =>{
                if m.name=="awaitTermination" && self.field(this,"shutdown").truth(){
                    let timeout=time_nanos(self.text(arg(args,1)?)?,first()?.long()?)?;
                    self.drain_executor(this,timeout)?;
                }
                (self.field(this, "shutdown").truth() && self.pool_tasks(this).is_empty()).into()
            }
            (SERVICE | DELAYED | FORK | POOL | SCHEDULED, "shutdown" | "close" | "shutdownNow") => {
                self.put(this, "shutdown", true.into())?;
                if m.name=="shutdownNow"{self.put(this,"stopped",true.into())?;}
                let mut cancelled = Vec::new();
                for (id, action, repeating) in self.pool_tasks(this) {
                    let cancel = if repeating { !self.field(this, "ContinueExistingPeriodicTasksAfterShutdownPolicy").truth() }
                        else { self.field(this, "ExecuteExistingDelayedTasksAfterShutdownPolicy") == Int(0) };
                    if cancel || m.name == "shutdownNow" {
                        self.cancel_task(id)?;
                        let future=self.field(action,"executorFuture");
                        let future=if future==Null{action}else{future};
                        if self.vm.heap.class(future)?==super::futures::SCHEDULED{
                            self.virtual_call(future,"cancel","(Z)Z",&[false.into()])?;
                        }
                        cancelled.push(action);
                    }
                }
                if m.name == "shutdownNow" { self.list(cancelled)? } else { Null }
            }
            ("java/util/concurrent/Future" | "java/util/concurrent/ScheduledFuture" | "java/util/concurrent/RunnableFuture"
              | "java/util/concurrent/RunnableScheduledFuture", "cancel" | "isCancelled" | "isDone") => match m.name {
                "cancel" => self.cancel_task(self.field(this, "id").int()?)?.into(),
                "isCancelled" => self.field(this, "cancelled").truth().into(),
                _ => (!self.task_pending(this)).into(),
            },
            ("java/util/concurrent/RunnableFuture" | "java/util/concurrent/RunnableScheduledFuture", "run") => {
                let command=self.field(this,"command");
                if command!=Null&&self.task_pending(this){
                    if !self.field(this,"repeating").truth(){
                        self.cancel_task(self.field(this,"id").int()?)?;
                        self.put(this,"cancelled",false.into())?;
                    }
                    self.virtual_call(command,"run","()V",&[])?;
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
