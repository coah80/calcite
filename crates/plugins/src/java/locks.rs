use super::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

pub(super) const SUPPORT:&str="java/util/concurrent/locks/LockSupport";
const AQS:&str="java/util/concurrent/locks/AbstractQueuedSynchronizer";
const CONDITION:&str="java/util/concurrent/locks/Condition";
const STAMPED:&str="java/util/concurrent/locks/StampedLock";
const LATCH: &str = "java/util/concurrent/CountDownLatch";
const SEMAPHORE: &str = "java/util/concurrent/Semaphore";
const LOCK: &str = "java/util/concurrent/locks/Lock";
const REENTRANT: &str = "java/util/concurrent/locks/ReentrantLock";
const RW: &str = "java/util/concurrent/locks/ReentrantReadWriteLock";
const READ:&str="java/util/concurrent/locks/ReentrantReadWriteLock$ReadLock";
const WRITE:&str="java/util/concurrent/locks/ReentrantReadWriteLock$WriteLock";
const RW_INTERFACE: &str = "java/util/concurrent/locks/ReadWriteLock";
const ADDER: &str = "java/util/concurrent/atomic/LongAdder";

pub(super) fn native(class:&str)->bool{
    matches!(class,AQS|LOCK|REENTRANT|RW|RW_INTERFACE|READ|WRITE|CONDITION|STAMPED|LATCH|SEMAPHORE|ADDER|SUPPORT)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    target==LOCK&&matches!(name,READ|WRITE|REENTRANT)||target==RW_INTERFACE&&name==RW
}

fn bad_count() -> Fault {
    Fault::new("java/lang/IllegalArgumentException","invalid permit count")
}

impl Execution<'_> {
    fn lock_busy(&mut self,method:&str)->Result<Value>{
        if method=="tryLock"{return Ok(false.into());}
        if self.active_worker().is_some(){return Err(self.pause_worker(1,true));}
        Err(Fault::new("java/lang/IllegalStateException","synchronous callback cannot wait for a worker's lock"))
    }

    fn read_lock(&mut self,lock:Value,method:&str)->Result<Value>{
        use Value::{Int,Null};
        let thread=self.current_thread()?;
        let counts=self.field(lock,"holds");
        let holds=self.pairs(counts)?.iter().position(|p|p.0==thread);
        let count=self.field(lock,"count").int()?;
        let own=if let Some(i)=holds{self.pairs(counts)?[i].1.int()?}else{0};
        match method{
            "newCondition"=>Err(Fault::new("java/lang/UnsupportedOperationException","read locks have no conditions")),
            "getReadHoldCount"=>Ok(Int(own)),
            "unlock"=>{
                let index=holds.ok_or_else(||Fault::new("java/lang/IllegalMonitorStateException","unowned read lock"))?;
                if own==1{self.pairs_mut(counts)?.remove(index);}else{self.pairs_mut(counts)?[index].1=Int(own-1);}
                self.put(lock,"count",Int(count-1))?;
                Ok(Null)
            }
            _=>{
                let writer=self.field(self.field(lock,"rw"),"writeLock");
                let owner=self.field(writer,"owner");
                if owner!=Null&&owner!=thread{return self.lock_busy(method);}
                self.map_put(counts,thread,Int(own.saturating_add(1)))?;
                self.put(lock,"count",Int(count.saturating_add(1)))?;
                Ok(if method=="tryLock"{true.into()}else{Null})
            }
        }
    }

    fn has_readers(&self,lock:Value)->bool{
        let read=self.field(self.field(lock,"rw"),"readLock");
        self.field(read,"count").int().is_ok_and(|n|n>0)
    }

    fn condition(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        use Value::{Int,Long,Null};
        use crate::api::scheduler::time_nanos;
        let lock=self.field(this,"lock");
        let thread=self.current_thread()?;
        let holder=self.field(lock,"owner");
        let now=jiff::Timestamp::now().as_nanosecond();
        let interruptible=m.name!="awaitUninterruptibly";
        if let Some(task)=self.active_worker()&&self.field(task,"monitor")==this
            &&let Int(count)=self.field(task,"conditionHolds"){
            if holder!=Null&&holder!=thread||self.has_readers(lock){return Err(self.pause_worker(1,true));}
            self.put(lock,"owner",thread)?;
            self.put(lock,"count",Int(count))?;
            let signalled=self.field(task,"notified").truth()&&(m.result()!="Z"||self.field(task,"wakeAt")!=Null);
            let deadline=self.field(task,"conditionDeadline").long()?;
            for key in ["monitor","notified","conditionHolds","conditionDeadline","wakeAt"]{self.put(task,key,Null)?;}
            if interruptible{self.check_interrupted()?;}
            return Ok(match m.result(){
                "J"=>Long(deadline.saturating_sub(now as i64)),
                "Z"=>signalled.into(),
                _=>Null,
            });
        }
        if holder!=thread{return Err(Fault::new("java/lang/IllegalMonitorStateException","unowned lock"));}
        if matches!(m.name,"signal"|"signalAll"){
            self.monitor_notify(this,m.name=="signalAll")?;
            return Ok(Null);
        }
        if interruptible{self.check_interrupted()?;}
        let nanos=match m.name{
            "awaitUntil"=>i128::from(self.field(arg(args,0)?,"millis").long()?)*1_000_000-now,
            "awaitNanos"=>i128::from(arg(args,0)?.long()?),
            "await" if args.len()==2=>time_nanos(self.text(args[1])?,args[0].long()?)?,
            _=>i128::from(i64::MAX),
        };
        if nanos<=0{return Ok(if m.result()=="J"{Long(nanos.max(i128::from(i64::MIN)) as i64)}else{false.into()});}
        let Some(task)=self.active_worker()else{
            return Err(Fault::new("java/lang/IllegalStateException","cannot block a synchronous server callback"));
        };
        self.put(task,"conditionHolds",self.field(lock,"count"))?;
        self.put(task,"conditionDeadline",Long((now+nanos).min(i128::from(i64::MAX)) as i64))?;
        if nanos<i128::from(i64::MAX){
            self.put(task,"wakeAt",Long((i128::from(crate::java::monotonic_nanos())+nanos).min(i128::from(i64::MAX)) as i64))?;
        }
        self.put(task,"monitor",this)?;
        self.put(lock,"owner",Null)?;
        self.put(lock,"count",Int(0))?;
        let delay=((nanos+49_999_999)/50_000_000).min(i128::from(u64::MAX)) as u64;
        Err(self.pause_worker(delay,true))
    }

    fn stamped_lock(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let stamp=args.first().and_then(|s|s.long().ok()).unwrap_or(0);
        let read=stamp&255==1;
        let write=stamp&255==128;
        if this==Null{
            return Ok(Some(match m.name{
                "isWriteLockStamp"=>write.into(),
                "isReadLockStamp"=>read.into(),
                "isLockStamp"=>(write||read).into(),
                "isOptimisticReadStamp"=>(stamp!=0&&!write&&!read).into(),
                _=>return Ok(None),
            }));
        }
        let epoch=self.field(this,"version").long()?;
        let readers=self.field(this,"readers").int().unwrap_or(0);
        let writing=self.field(this,"writing").truth();
        let valid=stamp&!255==epoch;
        let value=match m.name{
            "isReadLocked"=>(readers>0).into(),
            "isWriteLocked"=>writing.into(),
            "getReadLockCount"=>Int(readers),
            "tryOptimisticRead"=>Long(if writing{0}else{epoch}),
            "validate"=>(valid&&!writing).into(),
            "readLock"|"readLockInterruptibly"|"tryReadLock"|"writeLock"|"writeLockInterruptibly"|"tryWriteLock"=>{
                let exclusive=m.name.to_ascii_lowercase().contains("write");
                if writing||exclusive&&readers>0{
                    if m.name.starts_with("try"){Long(0)}
                    else{return Err(Fault::new("java/lang/IllegalStateException","cannot block server thread on stamp"));}
                }else if exclusive{
                    self.put(this,"writing",true.into())?;
                    Long(epoch|128)
                }else{
                    self.put(this,"readers",Int(readers.saturating_add(1)))?;
                    Long(epoch|1)
                }
            }
            "tryConvertToWriteLock"=>{
                if !valid||writing&&!write||readers>i32::from(read){Long(0)}else{
                    self.put(this,"readers",Int(0))?;
                    self.put(this,"writing",true.into())?;
                    Long(epoch|128)
                }
            }
            "unlockRead"|"unlockWrite"|"unlock"|"tryUnlockWrite"|"tryUnlockRead"=>{
                let attempt=m.name.starts_with("try");
                if writing&&m.name!="unlockRead"&&(valid&&write||m.name=="tryUnlockWrite"){
                    self.put(this,"writing",false.into())?;
                    self.put(this,"version",Long(epoch.wrapping_add(256)))?;
                }else if readers>0&&m.name!="unlockWrite"&&(valid&&read||m.name=="tryUnlockRead"){
                    self.put(this,"readers",Int(readers-1))?;
                }else if attempt{return Ok(Some(false.into()));}
                else{return Err(Fault::new("java/lang/IllegalMonitorStateException","invalid lock stamp"));}
                if attempt{true.into()}else{Null}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn locks(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let first = || arg(args,0);
        let result = match (m.class,m.name) {
            (AQS,"<init>")=>{self.put(this,"state",Int(0))?;Null}
            (AQS,"getState")=>self.field(this,"state"),
            (AQS,"setState")=>{self.put(this,"state",first()?)?;Null}
            (AQS,"compareAndSetState")=>{
                let matched=self.field(this,"state")==first()?;
                if matched{self.put(this,"state",arg(args,1)?)?;}
                matched.into()
            }
            (SUPPORT,"unpark")=>{
                let thread=first()?;
                if thread!=Null&&!self.wake_parked(thread)?{self.put(thread,"parkPermit",true.into())?;}
                Null
            }
            (SUPPORT,"getBlocker")=>self.field(first()?,"parkBlocker"),
            (SUPPORT,"setCurrentBlocker")=>{
                let thread=self.current_thread()?;
                self.put(thread,"parkBlocker",first()?)?;
                Null
            }
            (SUPPORT,"park"|"parkNanos"|"parkUntil")=>{
                let thread=self.current_thread()?;
                let wait=match m.name{
                    "park"=>None,
                    "parkUntil"=>Some(args.last().ok_or_else(Fault::null)?.long()?.saturating_sub(jiff::Timestamp::now().as_millisecond()).max(0).saturating_mul(1_000_000)),
                    _=>Some(args.last().ok_or_else(Fault::null)?.long()?.max(0))
                };
                let delay=wait.map_or(Ok(u64::MAX),|nanos|crate::api::scheduler::time_ticks("NANOSECONDS",nanos))?;
                if delay>0&&!self.field(thread,"interrupted").truth(){
                    if self.active_worker().is_none()&&!self.step_worker(0)?
                        &&!self.field(thread,"parkPermit").truth()&&let Some(nanos)=wait{
                        std::thread::sleep(std::time::Duration::from_nanos(nanos.clamp(0,50_000_000) as u64));
                    }
                    if self.field(thread,"parkPermit").truth(){self.put(thread,"parkPermit",Null)?;}
                    else if let Some(task)=self.active_worker(){
                        let blocker=if args.len()>usize::from(m.name!="park"){first()?}else{Null};
                        self.put(thread,"parkBlocker",blocker)?;
                        self.put(task,"parked",true.into())?;
                        let until=wait.map_or(Null,|nanos|Long(crate::java::monotonic_nanos().saturating_add(nanos)));
                        self.put(task,"wakeAt",until)?;
                        return Err(self.pause_worker(delay,false));
                    }
                }
                Null
            }
            (STAMPED,"<init>")=>{self.put(this,"version",Long(256))?;Null}
            (STAMPED,_)=>return self.stamped_lock(m,this,args),
            (ADDER, "<init>" | "reset") => { self.put(this,"value", Long(0))?; Null }
            (ADDER, "add" | "increment" | "decrement") => {
                let n = match m.name { "increment" => 1, "decrement" => -1, _ => first()?.long()? };
                self.put(this,"value",Long(self.field(this,"value").long()?.wrapping_add(n)))?;
                Null
            }
            (ADDER, "sum" | "longValue" | "intValue" | "sumThenReset") => {
                let n = self.field(this,"value").long()?;
                if m.name == "sumThenReset" { self.put(this,"value",Long(0))?; }
                if m.name == "intValue" { Int(n as i32) } else { Long(n) }
            }
            (LATCH, "<init>") => {
                if first()?.int()? < 0 { return Err(bad_count()); }
                self.put(this,"count",first()?)?;
                Null
            }
            (LATCH, "getCount" | "countDown" | "await") => {
                if m.name=="await"&&args.first().is_none_or(|n|n.long().is_ok_and(|n|n>0)){
                    let nanos=if args.len()==2{crate::api::scheduler::time_nanos(self.text(args[1])?,args[0].long()?)?}else{i128::MAX};
                    let until=crate::api::scheduler::shutdown_deadline(nanos);
                    while self.field(this,"count").int()?>0&&(self.step_worker(0)?||self.wait_timed_workers(until)?){}
                }
                let count = self.field(this,"count").int()?;
                match m.name {
                    "getCount" => Long(count.into()),
                    "countDown" => {
                        self.put(this,"count",Int((count-1).max(0)))?;
                        Null
                    }
                    _ if m.result() == "Z" => (count == 0).into(),
                    _ if count != 0 => return Err(self.pause_worker(1,true)),
                    _ => Null,
                }
            }
            (SEMAPHORE, "<init>") => { self.put(this,"permits", first()?)?; Null }
            (SEMAPHORE, "availablePermits" | "drainPermits") => {
                let n = self.field(this,"permits");
                if m.name == "drainPermits" { self.put(this,"permits",Int(0))?; }
                n
            }
            (SEMAPHORE, "acquire" | "tryAcquire" | "acquireUninterruptibly" | "release") => {
                let n = if let Some(&Int(n)) = args.first() { n } else { 1 };
                if n < 0 { return Err(bad_count()); }
                let old = self.field(this,"permits").int()?;
                if m.name == "release" {
                    self.put(this,"permits",Int(old.checked_add(n).ok_or_else(bad_count)?))?;
                    Null
                } else if n <= old {
                    self.put(this,"permits",Int(old-n))?;
                    if m.name == "tryAcquire" { true.into() } else { Null }
                } else if m.name == "tryAcquire" { false.into() }
                else { return Err(self.pause_worker(1,true)); }
            }
            (RW | REENTRANT, "<init>") => {
                self.put(this,"count",Int(0))?;
                self.put(this,"fair",args.first().is_some_and(|v|v.truth()).into())?;
                if m.class==RW{
                    for (name,ty) in [("readLock",READ),("writeLock",WRITE)]{
                        let lock=self.new_object(ty)?;
                        self.put(lock,"count",Int(0))?;
                        self.put(lock,"rw",this)?;
                        if ty==READ{
                            let holds=self.allocate("java/util/IdentityHashMap",crate::vm::Data::Map(Vec::new()))?;
                            self.put(lock,"holds",holds)?;
                        }
                        self.put(this,name,lock)?;
                    }
                }
                Null
            }
            (RW|REENTRANT,"isFair")=>self.field(this,"fair"),
            (RW|RW_INTERFACE,"readLock"|"writeLock")=>self.field(this,m.name),
            (RW,"getReadLockCount")=>self.field(self.field(this,"readLock"),"count"),
            (RW,"getReadHoldCount")=>self.read_lock(self.field(this,"readLock"),m.name)?,
            (RW,"getWriteHoldCount"|"isWriteLocked"|"isWriteLockedByCurrentThread")=>{
                let lock=self.field(this,"writeLock");
                let owner=self.field(lock,"owner");
                let held=owner==self.current_thread()?;
                match m.name{
                    "isWriteLocked"=>(owner!=Null).into(),
                    "isWriteLockedByCurrentThread"=>held.into(),
                    _ if held=>self.field(lock,"count"),
                    _=>Int(0),
                }
            }
            (LOCK|READ,"lock"|"lockInterruptibly"|"tryLock"|"unlock"|"newCondition") if self.vm.heap.class(this)?==READ=>{
                if m.name=="lockInterruptibly"||!args.is_empty(){self.check_interrupted()?;}
                self.read_lock(this,m.name)?
            }
            (REENTRANT,"getOwner")=>self.field(this,"owner"),
            (LOCK|REENTRANT|WRITE, "newCondition")=>{
                let condition=self.new_object(CONDITION)?;
                self.put(condition,"lock",this)?;
                condition
            }
            (CONDITION, "signal"|"signalAll"|"await"|"awaitUninterruptibly"|"awaitUntil"|"awaitNanos")=>self.condition(m,this,args)?,
            (LOCK | REENTRANT | WRITE, "lock" | "lockInterruptibly" | "tryLock" | "unlock" | "isLocked"
                | "getHoldCount" | "isHeldByCurrentThread") => {
                if m.name=="lockInterruptibly"||!args.is_empty(){self.check_interrupted()?;}
                let thread = self.current_thread()?;
                let owner = self.field(this,"owner");
                let count = self.field(this,"count").int()?;
                match m.name {
                    "isLocked" => (count > 0).into(),
                    "getHoldCount" => Int(if thread == owner { count } else { 0 }),
                    "isHeldByCurrentThread" => (thread == owner).into(),
                    "unlock" => {
                        if thread != owner { return Err(Fault::new("java/lang/IllegalMonitorStateException","unowned lock")); }
                        if count == 1 { self.put(this,"owner",Null)?; }
                        self.put(this,"count",Int(count-1))?;
                        Null
                    }
                    _ if thread==owner||owner==Null&&!self.has_readers(this)=> {
                        self.put(this,"owner",thread)?;
                        self.put(this,"count",Int(count.saturating_add(1)))?;
                        if m.name == "tryLock" { true.into() } else { Null }
                    }
                    _=>self.lock_busy(m.name)?,
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
