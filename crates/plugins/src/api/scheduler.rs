use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::java::arg;
use crate::vm::{Continuation,Data, Execution, Fault, Handle, Member, Result, Value};
use crate::{Plugins, Server};

pub(crate) const TASK: &str = "org/bukkit/scheduler/BukkitTask";
pub(crate) const WORKER:&str="org/bukkit/scheduler/BukkitWorker";
pub(crate) const RUNNABLE: &str = "org/bukkit/scheduler/BukkitRunnable";
pub(crate) const SCHEDULER: &str = "org/bukkit/scheduler/BukkitScheduler";
const REGION: &str = "io/papermc/paper/threadedregions/scheduler/";
const ENTITY: &str = "io/papermc/paper/threadedregions/scheduler/EntityScheduler";
pub(super) const GLOBAL_REGION:&str="io/papermc/paper/threadedregions/scheduler/FoliaGlobalRegionScheduler";
pub(crate) const PAPER_TASK: &str = "io/papermc/paper/threadedregions/scheduler/ScheduledTask";
const MAX_PENDING: usize = 16_384;
const MAX_IMMEDIATE_ROUNDS: usize = 64;
const TICK_BUDGET: Duration = Duration::from_millis(35);
const SHUTDOWN_WAIT:i128=5_000_000_000;

#[derive(Clone, Copy)]
struct Task {
    startup:bool,
    background_sync:bool,
    parent: Option<i32>,
    owner: usize,
    object: Value,
    action: Value,
    due: u64,
    period: Option<u64>,
    consumer: bool,
}

#[derive(Default)]
pub(super) struct Scheduler {
    pub(super) tick: u64,
    counter: i32,
    active: Option<i32>,
    tasks: BTreeMap<i32, Task>,
    suspended:BTreeMap<i32,Continuation>,
    immediate:Vec<i32>,
    tick_deadline: Option<Instant>,
}

impl Scheduler {
    pub fn remove(&mut self, owner: usize) {
        self.tasks.retain(|_, task| task.owner != owner);
        self.suspended.retain(|id,_|self.tasks.contains_key(id));
    }

    pub fn roots(&self, roots: &mut Vec<Value>) {
        for state in self.suspended.values(){state.roots(roots);}
        for task in self.tasks.values() { roots.extend([task.action, task.object]); }
    }
}

impl Plugins {
    pub(super) fn retire(&mut self, server: &mut dyn Server, entity: Value) {
        let mut retired = Vec::new();
        self.bindings.scheduler.tasks.retain(|_, task| {
            let matches = self.heap.field(task.object, "entity") == entity;
            if matches { retired.push(*task); }
            !matches
        });
        let scheduler=&mut self.bindings.scheduler;
        scheduler.suspended.retain(|id,_|scheduler.tasks.contains_key(id));
        for task in retired {
            self.attempt(Some(server), task.owner, "entity retired", |exec| {
                exec.put(task.object, "cancelled", true.into())?;
                let action = exec.field(task.object, "retired");
                if action != Value::Null { exec.virtual_call(action, "run", "()V", &[])?; }
                Ok(())
            });
        }
    }

    fn clean_references(&mut self,server:&mut dyn Server){
        let cleanup=self.heap.cleanables.iter().filter_map(|(&value,&owner)|(self.heap.field(Value::Ref(value),"weakReferent")==Value::Null).then_some((Value::Ref(value),owner))).take(512).collect::<Vec<_>>();
        for (value,owner) in cleanup{
            self.attempt_once(Some(server),owner,"reference cleanup",|exec|exec.virtual_call(value,"clean","()V",&[]));
        }
        if std::mem::take(&mut self.heap.collected){self.notify_memory_pools(server);}
    }

    pub(crate) fn tick_budget_exhausted(&self) -> bool {
        !self.stopping
            && self
                .bindings
                .scheduler
                .tick_deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
    }

    pub(crate) fn run_immediate(&mut self, server: &mut dyn Server) {
        if self.tick_budget_exhausted() {
            return;
        }
        self.clean_references(server);
        self.poll_datagrams(server);
        self.run_ready_tasks(server);
    }

    pub(crate) fn run_ready_tasks(&mut self,server:&mut dyn Server){
        for _ in 0..MAX_IMMEDIATE_ROUNDS {
            if self.bindings.scheduler.immediate.is_empty() || self.tick_budget_exhausted() {
                return;
            }
            let ready=std::mem::take(&mut self.bindings.scheduler.immediate);
            for (offset, &id) in ready.iter().enumerate() {
                if self.tick_budget_exhausted() {
                    let mut tail = ready[offset..].to_vec();
                    tail.append(&mut self.bindings.scheduler.immediate);
                    self.bindings.scheduler.immediate = tail;
                    return;
                }
                let Some(task) = self.bindings.scheduler.tasks.get(&id).copied() else { continue };
                self.attempt_once(Some(&mut *server),task.owner,"scheduled task",|exec|exec.run_pending(id,task));
                self.bindings.scheduler.active=None;
            }
        }
    }

    pub fn tick(&mut self, server: &mut dyn Server) {
        self.bindings.rendered_viewers.clear();
        self.sync_map_buffers(server);
        self.bindings.rates.tick(Instant::now());
        self.bindings.scheduler.tick_deadline = Some(Instant::now() + TICK_BUDGET);
        self.clean_references(server);
        if !self.bindings.scheduler.immediate.is_empty() {
            self.run_ready_tasks(server);
        }
        self.finish_requests(server);
        self.finish_chunks(server);
        let scheduler = &mut self.bindings.scheduler;
        scheduler.tick = scheduler.tick.saturating_add(1);
        let now = scheduler.tick;
        if now.is_multiple_of(100){self.forget_dead_entities(server);}
        self.expire_permissions(server,now);
        let mut pending = self.bindings.scheduler.tasks.iter()
            .filter_map(|(&id, t)| (t.due <= now).then_some((t.due, id)))
            .collect::<Vec<_>>();
        pending.sort_unstable();
        pending.truncate(512);
        let mut ran = 0usize;
        for (_, id) in pending {
            if ran > 0 && self.tick_budget_exhausted() {
                break;
            }
            let Some(task) = self.bindings.scheduler.tasks.get(&id).copied() else { continue };
            self.attempt_once(Some(server),task.owner,"scheduled task",|exec|exec.run_pending(id,task));
            self.bindings.scheduler.active=None;
            ran += 1;
        }
        self.poll_datagrams(server);
        if !self.bindings.scheduler.immediate.is_empty() && !self.tick_budget_exhausted() {
            self.run_ready_tasks(server);
        }
        self.poll_webrtc(server);
        self.refresh_inventories(server);
        if self.heap.pressure() || !self.tick_budget_exhausted() && self.heap.needs_gc() { self.collect(); }
        if self.heap.collected{self.clean_references(server);}
    }
}

pub(crate) fn time_nanos(unit: &str, amount: i64) -> Result<i128> {
    let scale = match unit {
        "NANOSECONDS" => 1,
        "MICROSECONDS" => 1_000,
        "MILLISECONDS" => 1_000_000,
        "SECONDS" => 1_000_000_000,
        "MINUTES" => 60_000_000_000,
        "HOURS" => 3_600_000_000_000,
        "DAYS" => 86_400_000_000_000,
        _ => return Err(Fault::new("java/lang/IllegalArgumentException", "invalid time unit")),
    };
    Ok(i128::from(amount) * scale)
}

pub(crate) fn shutdown_deadline(nanos:i128)->i64{
    (i128::from(crate::java::monotonic_nanos())+nanos.clamp(0,SHUTDOWN_WAIT)) as i64
}

pub(crate) fn time_ticks(unit: &str, amount: i64) -> Result<u64> {
    Ok(((time_nanos(unit, amount)?.max(0) + 49_999_999) / 50_000_000).min(u64::MAX.into()) as u64)
}

impl Execution<'_> {
    fn run_pending(&mut self,id:i32,task:Task)->Result<Value>{
        if task.startup&&self.vm.bindings.scheduler.active.is_none()&&!self.vm.bindings.scheduler.suspended.contains_key(&id){
            self.allow_lifecycle_work();
        }else if self.vm.bindings.scheduler.active.is_none()&&self.field(task.object,"channelTask").truth(){
            self.allow_packet_work(0);
        }else if self.vm.bindings.scheduler.active.is_none()&&!self.field(task.object,"sync").truth(){
            self.allow_async_work();
        }
        let previous=self.vm.bindings.scheduler.active.replace(id);
        let now=self.vm.bindings.scheduler.tick;
        let result=self.run_scheduled(id,task,now,previous.is_none());
        let scheduler=&mut self.vm.bindings.scheduler;
        scheduler.active=previous;
        if !scheduler.suspended.contains_key(&id){
            if result.is_ok()&&let Some(period)=task.period{
                if let Some(entry)=scheduler.tasks.get_mut(&id){entry.due=now.saturating_add(period);}
            }else{scheduler.tasks.remove(&id);}
        }
        result
    }

    fn run_scheduled(&mut self,id:i32,task:Task,now:u64,top_level:bool)->Result<Value>{
        let saved=self.vm.bindings.scheduler.suspended.remove(&id);
        if let Some(state)=saved{
            if self.field(task.object,"parked").truth(){
                self.put(task.object,"parked",Value::Null)?;
                self.put(task.object,"notified",Value::Null)?;
                let thread=self.field(task.object,"thread");
                if thread!=Value::Null{self.put(thread,"parkBlocker",Value::Null)?;}
            }
            if self.field(task.object,"monitor")!=Value::Null && self.field(task.object,"conditionHolds")==Value::Null{
                self.put(task.object,"monitor",Value::Null)?;
                self.put(task.object,"notified",Value::Null)?;
            }
            if self.field(task.object,"conditionHolds")==Value::Null{
                for key in ["wakeAt","notified"]{
                    if self.field(task.object,key)!=Value::Null{self.put(task.object,key,Value::Null)?;}
                }
            }
            self.resume_worker(state,top_level);
        }
        else if let Value::Long(next)=self.field(task.object,"timerNext"){
            let when=if self.field(task.object,"fixedRate").truth(){next}else{jiff::Timestamp::now().as_millisecond()};
            self.put(task.action,"timerTime",Value::Long(when))?;
            self.put(task.object,"timerNext",Value::Long(when.saturating_add(self.field(task.object,"timerPeriod").long()?)))?;
        }
        let result=if self.field(task.object,"callable").truth(){
            self.virtual_call(task.action,"call","()Ljava/lang/Object;",&[])
        }else if task.consumer {
            self.virtual_call(task.action, "accept", "(Ljava/lang/Object;)V", &[task.object])
        } else {
            self.virtual_call(task.action, "run", "()V", &[])
        };
        if let Some(state)=self.suspended.take(){
            let scheduler=&mut self.vm.bindings.scheduler;
            if state.slots()+scheduler.suspended.values().map(Continuation::slots).sum::<usize>()>524_288 {
                return Err(Fault::invalid("suspended plugin frames exceed storage limit"));
            }
            if let Some(task)=scheduler.tasks.get_mut(&id) {
                task.due=now.saturating_add(state.delay);
                scheduler.suspended.insert(id,state);
            }
            return Ok(Value::Null);
        }
        if self.field(task.object,"netty").truth()&&(task.period.is_none()||result.is_err()){
            let failure=match &result{
                Ok(value)=>{
                    if self.field(task.object,"callable").truth(){self.put(task.object,"result",*value)?;}
                    Value::Null
                }
                Err(error) if error.object!=Value::Null=>error.object,
                Err(error) if !error.class.is_empty()=>self.allocate(&error.class,Data::Text(error.message.clone()))?,
                Err(_)=>return result,
            };
            self.complete_future(task.object,failure)?;
        }
        result
    }

    pub(crate) fn wake_parked(&mut self,thread:Value)->Result<bool>{
        let task=self.field(thread,"task");
        if !self.field(task,"parked").truth()&&self.field(task,"conditionHolds")==Value::Null{return Ok(false);}
        let id=self.field(task,"id").int()?;
        let scheduler=&mut self.vm.bindings.scheduler;
        if let Some(entry)=scheduler.tasks.get_mut(&id){
            entry.due=scheduler.tick;
            self.put(task,"notified",true.into())?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn monitor_wait(&mut self,monitor:Value,millis:i64,nanos:i32)->Result<Value>{
        if millis<0||!(0..1_000_000).contains(&nanos){
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid monitor timeout"));
        }
        let delay=if millis==0&&nanos==0{u64::MAX}
            else{time_ticks("MILLISECONDS",millis.saturating_add(i64::from(nanos!=0)))?};
        if let Some(task)=self.active_worker(){
            self.put(task,"monitor",monitor)?;
            if delay!=u64::MAX{
                let nanos=i64::from(nanos).saturating_add(millis.saturating_mul(1_000_000));
                self.put(task,"wakeAt",Value::Long(crate::java::monotonic_nanos().saturating_add(nanos)))?;
            }
        }
        Err(self.pause_worker(delay,false))
    }

    pub(crate) fn wake_expired(&mut self)->Result<bool>{
        let now=crate::java::monotonic_nanos();
        let scheduler=&self.vm.bindings.scheduler;
        let expired=scheduler.suspended.keys().filter_map(|id|scheduler.tasks.get(id).map(|task|(*id,task)))
            .filter(|(_,task)|task.owner==self.principal&&!self.field(task.object,"notified").truth()
                &&matches!(self.field(task.object,"wakeAt"),Value::Long(at) if at<=now))
            .map(|(id,task)|(id,task.object)).collect::<Vec<_>>();
        for &(id,task) in &expired{
            self.put(task,"wakeAt",Value::Null)?;
            self.put(task,"notified",true.into())?;
            let scheduler=&mut self.vm.bindings.scheduler;
            if let Some(entry)=scheduler.tasks.get_mut(&id){entry.due=scheduler.tick;}
        }
        Ok(!expired.is_empty())
    }

    pub(crate) fn wait_timed_workers(&mut self,until:i64)->Result<bool>{
        if !self.vm.stopping||self.active_worker().is_some(){return Ok(false);}
        let now=crate::java::monotonic_nanos();
        let Some(at)=self.next_wake().filter(|&at|at<=until&&now<until)else{return Ok(false)};
        std::thread::sleep(Duration::from_nanos(at.saturating_sub(now).clamp(0,1_000_000) as u64));
        Ok(true)
    }

    fn next_wake(&self)->Option<i64>{
        let scheduler=&self.vm.bindings.scheduler;
        scheduler.suspended.keys().filter_map(|id|scheduler.tasks.get(id)).filter(|task|task.owner==self.principal)
            .filter_map(|task|self.field(task.object,"wakeAt").long().ok()).min()
    }

    pub(crate) fn monitor_notify(&mut self,monitor:Value,all:bool)->Result<()>{
        let scheduler=&mut self.vm.bindings.scheduler;
        let mut notified=Vec::new();
        for task in scheduler.tasks.values_mut(){
            if self.vm.heap.field(task.object,"monitor")==monitor&&!self.vm.heap.field(task.object,"notified").truth(){
                task.due=scheduler.tick;
                notified.push(task.object);
                if !all{break;}
            }
        }
        for task in notified{self.put(task,"notified",true.into())?;}
        Ok(())
    }

    pub(crate) fn await_queue(&mut self,queue:Value,delay:Option<u64>)->Result<usize>{
        self.check_interrupted()?;
        let nanos=delay.map_or(i128::MAX,|ticks|i128::from(ticks)*50_000_000);
        if delay!=Some(0){
            let until=shutdown_deadline(nanos);
            while self.vm.heap.values(queue)?.is_empty()&&(self.step_worker(0)?||self.wait_timed_workers(until)?){}
        }
        let count=self.vm.heap.values(queue)?.len();
        let Some(task)=self.active_worker()else{
            if count==0&&delay.is_none(){return Err(self.pause_worker(1,true));}
            return Ok(count);
        };
        let now=crate::java::monotonic_nanos();
        let until=if self.field(task,"waitingQueue")==queue{
            self.field(task,"queueDeadline").long()?
        }else{
            i128::from(now).saturating_add(nanos).min(i128::from(i64::MAX)) as i64
        };
        if count==0&&now<until{
            self.put(task,"waitingQueue",queue)?;
            self.put(task,"queueDeadline",Value::Long(until))?;
            if delay.is_some(){self.put(task,"wakeAt",Value::Long(until))?;}
            return Err(self.pause_worker(1,true));
        }
        self.put(task,"waitingQueue",Value::Null)?;
        Ok(count)
    }

    pub(crate) fn step_worker(&mut self,after:i32)->Result<bool>{
        self.step_pool(after,None)
    }

    pub(crate) fn step_pool(&mut self,after:i32,pool:Option<Value>)->Result<bool>{
        let scheduler=&self.vm.bindings.scheduler;
        let ready=scheduler.tasks.iter().find_map(|(&id,&task)|{
            (id>after&&task.owner==self.principal&&task.period.is_none()
                &&pool.is_none_or(|executor|self.field(task.object,"pool")==executor)&&task.due<=scheduler.tick.saturating_add(1)
                &&(scheduler.active.is_none()||task.parent==scheduler.active)&&scheduler.active!=Some(id)
                &&(!scheduler.suspended.contains_key(&id)||self.field(task.object,"notified").truth()
                    ||self.vm.stopping&&!self.field(task.object,"parked").truth()&&!self.field(task.object,"shutdownStep").truth())
                &&(self.vm.heap.class(task.object).ok()==Some("java/util/concurrent/ScheduledFuture")
                    || self.background && pool.is_none() && task.background_sync)
                &&self.field(task.object,"timerNext")==Value::Null).then_some((id,task))
        });
        let Some((id,task))=ready else{
            return if self.wake_expired()?{self.step_pool(after,pool)}else{Ok(false)};
        };
        if self.vm.stopping&&scheduler.suspended.contains_key(&id)&&!self.field(task.object,"notified").truth(){
            self.put(task.object,"shutdownStep",true.into())?;
        }
        self.charge(16)?;
        let frames=std::mem::take(&mut self.frames);
        let bindings=std::mem::take(&mut self.bindings);
        let background=self.background;
        if task.background_sync{self.background=false;}
        let result=self.as_plugin(task.owner,|exec|exec.run_pending(id,task));
        self.background=background;
        self.bindings=bindings;
        self.frames=frames;
        result?;
        Ok(true)
    }

    pub(crate) fn interrupt_group(&mut self,group:Value)->Result<usize>{
        let mut members=Vec::new();
        for task in self.vm.bindings.scheduler.tasks.values(){
            let thread=self.field(task.object,"thread");
            let mut parent=self.field(thread,"group");
            for _ in 0..64{
                if parent==Value::Null||task.owner!=self.principal{break;}
                if group==parent{members.push(thread);break;}
                parent=self.field(parent,"parent");
            }
        }
        for &thread in &members{self.virtual_call(thread,"interrupt","()V",&[])?;}
        Ok(members.len())
    }

    pub(crate) fn schedule(
        &mut self, action: Value, delay: u64, period: Option<u64>, sync: bool, consumer: bool, class: &str,
    ) -> Result<Value> {
        self.object(action)?;
        let scheduler = &mut self.vm.bindings.scheduler;
        if scheduler.tasks.len() >= MAX_PENDING {
            return Err(Fault::invalid("too many pending plugin tasks"));
        }
        scheduler.counter = scheduler.counter.checked_add(1).ok_or_else(|| Fault::invalid("task id overflow"))?;
        let id = scheduler.counter;
        let due = scheduler.tick.saturating_add(delay.max(1));
        let object = self.allocate(class, Data::Empty)?;
        self.put(object, "id", Value::Int(id))?;
        self.put(object, "sync", sync.into())?;
        self.put(object, "owner", self.vm.plugins[self.principal].instance)?;
        self.put(object, "repeating", period.is_some().into())?;
        let scheduler = &mut self.vm.bindings.scheduler;
        let loading=scheduler.tick==0||scheduler.tick<100&&scheduler.active.and_then(|parent|scheduler.tasks.get(&parent))
            .is_some_and(|parent|parent.startup);
        scheduler.tasks.insert(id, Task {
            background_sync:self.background && sync,
            startup:loading&&period.is_none()&&delay<=20,
            parent: scheduler.active,
            owner: self.principal, object, action, due, period: period.map(|p| p.max(1)), consumer,
        });
        Ok(object)
    }

    pub(crate) fn run_after_call(&mut self, task: Value) -> Result<()> {
        let id=self.field(task,"id").int()?;
        self.vm.bindings.scheduler.immediate.push(id);
        Ok(())
    }

    pub(crate) fn defer(&mut self, action: Value, delay: u64, period: Option<u64>) -> Result<Value> {
        self.schedule(action, delay, period, false, false, "java/util/concurrent/ScheduledFuture")
    }

    pub(crate) fn cancel_task(&mut self, id: i32) -> Result<bool> {
        self.vm.bindings.scheduler.suspended.remove(&id);
        if let Some(task) = self.vm.bindings.scheduler.tasks.remove(&id) {
            self.put(task.object, "cancelled", true.into())?;
            Ok(true)
        } else { Ok(false) }
    }

    fn schedule_task(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Value> {
        let paper = m.class.starts_with(REGION);
        let runnable = m.class == RUNNABLE;
        let mut action = if runnable { Some(this) } else { None };
        let mut times = Vec::new();
        let mut unit = None;
        let mut consumer = false;
        let mut retired = Value::Null;
        for (arg, desc) in args.iter().copied().zip(m.arguments()) {
            match desc {
                "Ljava/lang/Runnable;" | "Lorg/bukkit/scheduler/BukkitRunnable;" if action.is_none() =>
                    action = Some(arg),
                "Ljava/lang/Runnable;" if m.class == ENTITY => retired = arg,
                "Ljava/util/function/Consumer;" => {
                    action = Some(arg);
                    consumer = true;
                }
                "J" => times.push(arg.long()?),
                "Ljava/util/concurrent/TimeUnit;" => unit = Some(self.text(arg)?),
                _ => {}
            }
        }
        let action = action.ok_or_else(|| Fault::missing(&m))?;
        let ticks = |n: i64| match unit {
            Some(unit) => time_ticks(unit, n),
            None => Ok(n.max(0) as u64),
        };
        let delay = ticks(times.first().copied().unwrap_or(1))?;
        let period = times.get(1).filter(|&&t| t >= 0).map(|&n| ticks(n)).transpose()?;
        let sync = !m.name.contains("Async") && !m.class.ends_with("AsyncScheduler");
        if runnable && self.field(this, "task") != Value::Null {
            return Err(Fault::new("java/lang/IllegalStateException", "already scheduled"));
        }
        let task = self.schedule(action, delay, period, sync, consumer, if paper { PAPER_TASK } else { TASK })?;
        if runnable { self.put(this, "task", task)?; }
        if m.class == ENTITY {
            self.put(task, "entity", self.field(this, "entity"))?;
            self.put(task, "retired", retired)?;
        }
        Ok(match m.result() {
            "V" => Value::Null,
            "I" => self.field(task, "id"),
            "Z" => true.into(),
            _ => task,
        })
    }

    pub(super) fn scheduler_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let paper = m.class.starts_with(REGION);
        if m.name == "getScheduler" && self.vm.heap.class(this).is_ok_and(super::entities::is_entity) && m.result().ends_with("/EntityScheduler;") {
            let mut scheduler = self.field(this, "scheduler");
            if scheduler == Null {
                scheduler = self.allocate(ENTITY, Data::Empty)?;
                self.put(scheduler, "entity", this)?;
                self.put(this, "scheduler", scheduler)?;
            }
            return Ok(Some(scheduler));
        }
        let task = match m.class {
            RUNNABLE => self.field(this, "task"),
            TASK | PAPER_TASK | WORKER => this,
            SCHEDULER => Null,
            _ if paper => Null,
            _ => return Ok(None),
        };
        let result = match m.name {
            "<init>" if m.class == RUNNABLE => Null,
            "callSyncMethod"=>{
                let owner=self.module(first()?);
                let future=self.future_task(arg(args,1)?,None,false)?;
                let scheduled=self.as_plugin(owner,|exec|exec.schedule(future,1,None,true,false,TASK))?;
                self.put(future,"scheduled",scheduled)?;
                future
            }
            "runTask" | "runTaskLater" | "runTaskTimer" | "runTaskAsynchronously" | "runTaskLaterAsynchronously"
            | "runTaskTimerAsynchronously" | "scheduleSyncDelayedTask" | "scheduleSyncRepeatingTask"
            | "scheduleAsyncDelayedTask" | "scheduleAsyncRepeatingTask" | "execute" | "runNow"
            | "runAtFixedRate" | "runDelayed" | "run" => self.schedule_task(m, this, args)?,
            "cancel" | "isCancelled" | "getTaskId" if task == Null =>
                return Err(Fault::new("java/lang/IllegalStateException", "task not scheduled")),
            "cancel" => {
                let cancelled = self.cancel_task(self.field(task, "id").int()?)?;
                if paper {
                    self.enum_value("io/papermc/paper/threadedregions/scheduler/ScheduledTask$CancelledState",
                        if cancelled { "CANCELLED_BY_CALLER" } else { "CANCELLED_ALREADY" })?
                } else { Null }
            }
            "getTaskId" => self.field(task, "id"),
            "getExecutionState" if task != Null => {
                let id = self.field(task, "id").int()?;
                let running = self.vm.bindings.scheduler.active == Some(id);
                let state = match (self.field(task, "cancelled").truth(), running) {
                    (true, true) => "CANCELLED_RUNNING",
                    (true, false) => "CANCELLED",
                    (false, true) => "RUNNING",
                    (false, false) if self.vm.bindings.scheduler.tasks.contains_key(&id) => "IDLE",
                    (false, false) => "FINISHED",
                };
                self.enum_value("io/papermc/paper/threadedregions/scheduler/ScheduledTask$ExecutionState", state)?
            }
            "isCancelled" => self.field(task, "cancelled").truth().into(),
            "getOwner" | "getOwningPlugin" => self.field(task, "owner"),
            "isSync" => self.field(task, "sync"),
            "isRepeatingTask" => self.field(task, "repeating"),
            "cancelTask" => {
                self.cancel_task(first()?.int()?)?;
                Null
            }
            "cancelTasks" | "cancelAllTasks" => {
                let owner = args.first().map(|&v| self.module(v));
                self.cancel_scheduled_tasks(owner)?;
                Null
            }
            "isQueued" => self.vm.bindings.scheduler.tasks.contains_key(&first()?.int()?).into(),
            "isCurrentlyRunning" => (self.vm.bindings.scheduler.active == Some(first()?.int()?)).into(),
            "getActiveWorkers"=>{
                let mut workers=Vec::new();
                let mut running=self.vm.bindings.scheduler.suspended.keys().copied().collect::<Vec<_>>();
                if let Some(id)=self.vm.bindings.scheduler.active{running.push(id);}
                for id in running{
                    let Some(task)=self.vm.bindings.scheduler.tasks.get(&id).copied()else{continue};
                    if self.vm.heap.class(task.object)?!=TASK||self.field(task.object,"sync").truth(){continue;}
                    let thread=if self.vm.bindings.scheduler.active==Some(id){self.current_thread()?}else{self.field(task.object,"thread")};
                    let worker=self.new_object(WORKER)?;
                    self.put(worker,"owner",self.vm.plugins[task.owner].instance)?;
                    self.put(worker,"id",Value::Int(id))?;
                    self.put(worker,"thread",thread)?;
                    workers.push(worker);
                }
                self.list(workers)?
            }
            "getThread" if m.class==WORKER=>self.field(this,"thread"),
            "getMainThreadExecutor" if m.class==SCHEDULER=>{
                let target=Handle{
                    method:Some(("execute".into(),"(Ljava/lang/Runnable;)V".into())),
                    kind:ristretto_classfile::ReferenceKind::InvokeInterface,
                    class:SCHEDULER.into(),
                    name:"runTask".into(),
                    descriptor:"(Lorg/bukkit/plugin/Plugin;Ljava/lang/Runnable;)Lorg/bukkit/scheduler/BukkitTask;".into(),
                };
                self.allocate("java/util/concurrent/Executor",Data::Lambda(target.into(),vec![this,first()?]))?
            }
            "getPendingTasks" => self.list(self.vm.bindings.scheduler.tasks.values().map(|t| t.object).collect())?,
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn plugin_tasks(&self,owner:usize,class:&str)->Vec<Value>{
        self.vm.bindings.scheduler.tasks.values().filter(|task|task.owner==owner&&self.vm.heap.class(task.object).ok()==Some(class)).map(|task|task.object).collect()
    }

    pub(super) fn cancel_scheduled_tasks(&mut self,owner:Option<usize>)->Result<usize>{
        let ids: Vec<_> = self.vm.bindings.scheduler.tasks.iter()
            .filter_map(|(&id, t)| owner.is_none_or(|o| o == t.owner).then_some(id)).collect();
        for &id in &ids { self.cancel_task(id)?; }
        Ok(ids.len())
    }

    pub(crate) fn task_pending(&self, task: Value) -> bool {
        self.field(task, "id").int().is_ok_and(|id| self.vm.bindings.scheduler.tasks.contains_key(&id))
    }

    pub(crate) fn scheduled_threads(&self)->Vec<Value>{
        self.vm.bindings.scheduler.tasks.values().filter(|task|task.owner==self.principal)
            .map(|task|self.field(task.object,"thread")).filter(|&v|v!=Value::Null).collect()
    }

    pub(crate) fn pool_tasks(&self, pool: Value) -> Vec<(i32, Value, bool)> {
        self.vm.bindings.scheduler.tasks.iter().filter_map(|(&id, task)| {
            (self.field(task.object, "pool") == pool).then_some((id, task.action, task.period.is_some()))
        }).collect()
    }

    pub(crate) fn active_worker(&self) -> Option<Value> {
        let scheduler = &self.vm.bindings.scheduler;
        let task = scheduler.tasks.get(&scheduler.active?)?;
        (!self.field(task.object, "sync").truth()).then_some(task.object)
    }

    pub(super) fn current_tick(&self) -> Value {
        Value::Int(self.vm.bindings.scheduler.tick as i32)
    }
}
