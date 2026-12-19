use crate::java::monotonic_nanos;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::arg;

const CACHE:&str="com/google/common/cache/Cache";
const LOADING:&str="com/google/common/cache/LoadingCache";

const STATS:&str="com/google/common/cache/CacheStats";
const COUNTERS:[&str;6]=["hitCount","missCount","loadSuccessCount","loadExceptionCount","totalLoadTime","evictionCount"];

impl Execution<'_>{
    pub(crate) fn loading_cache(&mut self,loader:Value,capacity:i64)->Result<Value>{
        let value=self.allocate(LOADING,Data::Map(Vec::new()))?;
        self.put(value,"loader",loader)?;
        self.put(value,"maximumSize",Value::Long(capacity))?;
        Ok(value)
    }

    fn cache_record(&mut self,cache:Value,counter:&str,n:i64)->Result<()>{
        if n!=0&&self.field(cache,"recordStats").truth(){
            let old=self.field(cache,counter).long().unwrap_or_default();
            self.put(cache,counter,Value::Long(old.saturating_add(n)))?;
        }
        Ok(())
    }

    fn cache_stats(&mut self,stats:Value,method:&str)->Result<Option<Value>>{
        let counter=|key:&str| self.field(stats,key).long().unwrap_or_default();
        let requests=counter("hitCount").saturating_add(counter("missCount"));
        let loads=counter("loadSuccessCount").saturating_add(counter("loadExceptionCount"));
        let rate=|key:&str,divisor:i64,fallback:f64|Value::Double(if divisor==0{fallback}else{counter(key) as f64/divisor as f64});
        Ok(Some(match method{
            "requestCount"=>Value::Long(requests),
            "loadCount"=>Value::Long(loads),
            "hitRate"=>rate("hitCount",requests,1.),
            "missRate"=>rate("missCount",requests,0.),
            "loadExceptionRate"=>rate("loadExceptionCount",loads,0.),
            "averageLoadPenalty"=>rate("totalLoadTime",loads,0.),
            key if COUNTERS.contains(&key)=>Value::Long(counter(key)),
            _=>return Ok(None),
        }))
    }

    fn cache_load(&mut self,cache:Value,key:Value,previous:Value,callable:Value,operation:&str)->Result<Value>{
        let start=monotonic_nanos();
        let loader=self.field(cache,"loader");
        let caffeine=super::caffeine(self.vm.heap.class(cache)?);
        let asynchronous=self.vm.heap.class(cache)?.contains("/Async");
        let result=(||{
            if caffeine{
                let task=if callable==Value::Null{loader}else{callable};
                if asynchronous&&(operation=="getAsync"||self.field(cache,"asyncLoader").truth()&&callable==Value::Null){
                    let executor=match self.field(cache,"executor"){
                        Value::Null=>self.invoke(Member::new("java/util/concurrent/ForkJoinPool","commonPool","()Ljava/util/concurrent/ForkJoinPool;"),None,&[],false)?,
                        executor=>executor
                    };
                    let (name,descriptor)=if callable==Value::Null{
                        ("asyncLoad","(Ljava/lang/Object;Ljava/util/concurrent/Executor;)Ljava/util/concurrent/CompletableFuture;")
                    }else{("apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;")};
                    return self.virtual_call(task,name,descriptor,&[key,executor]);
                }
                let item=if callable==Value::Null{
                    self.virtual_call(task,"load","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?
                }else{self.apply_fn(task,key)?};
                return if asynchronous{self.completed_future(item)}else{Ok(item)};
            }
            let value=if callable!=Value::Null {
                self.virtual_call(callable,"call","()Ljava/lang/Object;",&[])?
            }else if previous!=Value::Null&&let Some(future)=self.override_call(loader,"reload","(Ljava/lang/Object;Ljava/lang/Object;)Lcom/google/common/util/concurrent/ListenableFuture;",&[key,previous])?{
                self.virtual_call(future,"get","()Ljava/lang/Object;",&[])?
            }else{
                self.virtual_call(loader,"load","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?
            };
            if value==Value::Null{return Err(Fault::new("com/google/common/cache/CacheLoader$InvalidCacheLoadException","cache loader returned null"));}
            Ok(value)
        })();
        let now=monotonic_nanos();
        self.cache_record(cache,"totalLoadTime",now-start)?;
        self.cache_record(cache,if result.is_ok(){"loadSuccessCount"}else{"loadExceptionCount"},1)?;
        let loaded=match result{
            Ok(item)=>item,
            Err(e) if caffeine=>return Err(e),
            Err(e) if e.class.is_empty()=>return Err(e),
            Err(_) if operation=="refresh"||previous!=Value::Null=>return Ok(previous),
            Err(e) if e.class=="com/google/common/cache/CacheLoader$InvalidCacheLoadException"=>return Err(e),
            Err(e)=>{
                let cause=self.exception_object(e)?;
                let class=if self.is_instance(cause,"java/lang/Error")?{
                    "com/google/common/util/concurrent/ExecutionError"
                }else if operation!="get"||self.is_instance(cause,"java/lang/RuntimeException")?{
                    "com/google/common/util/concurrent/UncheckedExecutionException"
                }else{"java/util/concurrent/ExecutionException"};
                return Err(self.caused_by(class,cause)?);
            }
        };
        if loaded!=Value::Null{self.cache_insert(cache,key,loaded,now)?;}
        Ok(loaded)
    }

    fn removed_entry(&mut self,cache:Value,key:Value,entry:Value,cause:i32)->Result<()>{
        let listener=self.field(cache,"removalListener");
        if listener==Value::Null{return Ok(());}
        let class=self.vm.heap.class(cache)?;
        if super::caffeine(class){
            let package=class.rsplit_once('/').ok_or_else(||Fault::invalid("cache package"))?.0;
            let ty=format!("{package}/RemovalCause");
            let name=super::REMOVALS.get(cause as usize).ok_or_else(||Fault::invalid("invalid removal cause"))?;
            let reason=self.library_enum(&ty,name,super::REMOVALS)?;
            let descriptor=format!("(Ljava/lang/Object;Ljava/lang/Object;L{ty};)V");
            self.virtual_call(listener,"onRemoval",&descriptor,&[key,self.cached_value(entry),reason])?;
            return Ok(());
        }
        let notification=self.new_object("com/google/common/cache/RemovalNotification")?;
        self.put(notification,"key",key)?;
        self.put(notification,"value",self.cached_value(entry))?;
        let reason=self.enum_at("com/google/common/cache/RemovalCause",cause)?;
        self.put(notification,"cause",reason)?;
        self.virtual_call(listener,"onRemoval","(Lcom/google/common/cache/RemovalNotification;)V",&[notification])?;
        Ok(())
    }

    fn cached_value(&self,entry:Value)->Value{
        self.object(entry).ok().and_then(|o|o.get("value").or_else(||o.get("weakReferent"))).unwrap_or_default()
    }

    fn cache_prune(&mut self,cache:Value,now:i64)->Result<()> {
        let access=self.field(cache,"expireAfterAccess").long().unwrap_or(i64::MAX);
        let write=self.field(cache,"expireAfterWrite").long().unwrap_or(i64::MAX);
        let max=self.field(cache,"maximumSize").long().unwrap_or(i64::MAX);
        let size=self.pairs(cache)?.len();
        if self.field(cache,"expireAfter")==Value::Null&&!self.field(cache,"weakEntries").truth()&&!self.field(cache,"softEntries").truth()&&access==i64::MAX && write==i64::MAX && size as i64<=max {return Ok(());}
        self.charge(size)?;
        let mut keep=Vec::with_capacity(size);
        let mut removed=Vec::new();
        for &(key,entry) in self.pairs(cache)? {
            if self.cached_value(entry)!=Value::Null && self.field(entry,"deadline").long().unwrap_or(i64::MAX)>now && now-self.field(entry,"accessed").long()?<access && now-self.field(entry,"written").long()?<write {
                keep.push((key,entry));
            }else{
                removed.push((key,entry,if self.cached_value(entry)==Value::Null{2}else{3}));
            }
        }
        let evict=keep.len().saturating_sub(max as usize);
        removed.extend(keep.drain(..evict).map(|(key,entry)|(key,entry,4)));
        self.cache_record(cache,"evictionCount",(size-keep.len()) as i64)?;
        *self.pairs_mut(cache)?=keep;
        for (key,entry,cause) in removed{self.removed_entry(cache,key,entry,cause)?;}
        Ok(())
    }

    fn cache_expiry(&mut self,cache:Value,key:Value,entry:Value,previous:Value,now:i64)->Result<()>{
        let expiry=self.field(cache,"expireAfter");
        if expiry==Value::Null{return Ok(());}
        let value=self.cached_value(entry);
        let duration=if previous==Value::Null{
            self.virtual_call(expiry,"expireAfterCreate","(Ljava/lang/Object;Ljava/lang/Object;J)J",&[key,value,Value::Long(now)])?
        }else{
            let remaining=self.field(previous,"deadline").long()?.saturating_sub(now).max(0);
            let method=if entry==previous{"expireAfterRead"}else{"expireAfterUpdate"};
            self.virtual_call(expiry,method,"(Ljava/lang/Object;Ljava/lang/Object;JJ)J",&[key,value,Value::Long(now),Value::Long(remaining)])?
        };
        self.put(entry,"deadline",Value::Long(now.saturating_add(duration.long()?.max(0))))
    }

    fn cache_insert(&mut self,cache:Value,key:Value,item:Value,now:i64)->Result<()> {
        if key==Value::Null || item==Value::Null {return Err(Fault::null());}
        let entry=self.new_object("java/lang/Object")?;
        if self.field(cache,"weakEntries").truth()||self.field(cache,"softEntries").truth(){
            self.put(entry,if self.field(cache,"weakEntries").truth(){"weakValues"}else{"softValues"},true.into())?;
            self.put(entry,"weakReferent",item)?;
        }else{self.put(entry,"value",item)?;}
        self.put(entry,"written",Value::Long(now))?;
        self.put(entry,"accessed",Value::Long(now))?;
        if self.field(cache,"expireAfter")!=Value::Null{
            let previous=if let Some(index)=self.collection_index(cache,key)?{self.pairs(cache)?[index].1}else{Value::Null};
            self.cache_expiry(cache,key,entry,previous,now)?;
        }
        let old=if let Some(index)=self.collection_index(cache,key)?{
            Some(self.pairs_mut(cache)?.remove(index))
        }else{None};
        self.map_put(cache,key,entry)?;
        if let Some((key,item))=old{self.removed_entry(cache,key,item,1)?;}
        self.cache_prune(cache,now)
    }

    fn visible_cache_value(&self,entry:Value,synchronous:bool)->Value{
        let value=self.cached_value(entry);
        if synchronous{self.field(value,"result")}else{value}
    }

    pub(in crate::java) fn sync_cache_view(&mut self,map:Value,cache:Value,write:bool)->Result<()>{
        let now=monotonic_nanos();
        let synchronous=self.field(map,"synchronous").truth();
        if !write{
            self.cache_prune(cache,now)?;
            let items=self.pairs(cache)?.iter().filter_map(|&(key,entry)|{
                let value=self.visible_cache_value(entry,synchronous);
                (value!=Value::Null).then_some((key,value))
            }).collect();
            *self.pairs_mut(map)?=items;
            return Ok(());
        }
        let mut removed=Vec::new();
        for (key,entry) in self.pairs(cache)?.to_vec(){
            if self.visible_cache_value(entry,synchronous)!=Value::Null&&self.collection_index(map,key)?.is_none(){removed.push((key,entry));}
        }
        for (key,entry) in removed{
            if let Some(index)=self.collection_index(cache,key)?{
                self.pairs_mut(cache)?.remove(index);
                self.removed_entry(cache,key,entry,0)?;
            }
        }
        for (key,value) in self.pairs(map)?.to_vec(){
            if let Some(index)=self.collection_index(cache,key)?{
                let entry=self.pairs(cache)?[index].1;
                if self.visible_cache_value(entry,synchronous)==value{continue;}
            }
            let value=if synchronous{self.completed_future(value)?}else{value};
            self.cache_insert(cache,key,value,now)?;
        }
        Ok(())
    }

    pub(super) fn guava_cache(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Long,Null};
        let first=||arg(args,0);
        let second=||arg(args,1);
        let backing=self.field(this,"asyncCache");
        let synchronous=backing!=Null;
        let this=if synchronous{backing}else{this};
        if m.class==STATS{
            if m.name=="<init>"{
                for (key,&n) in COUNTERS.into_iter().zip(args){self.put(this,key,n)?;}
                return Ok(Some(Null));
            }
            return self.cache_stats(this,m.name);
        }
        let result=match m.name {
            "removalListener"|"expireAfter"|"executor"=>{self.put(this,m.name,first()?)?;this}
            "getCause"=>self.field(this,"cause"),
            "getKey"=>self.field(this,"key"),
            "getValue"=>self.field(this,"value"),
            "wasEvicted"=>{
                let cause=if m.class.ends_with("RemovalCause"){this}else{self.field(this,"cause")};
                (self.field(cause,"ordinal").int()?>=2).into()
            }
            "recordStats"=>{self.put(this,"recordStats",true.into())?;this}
            "stats"=>{
                let stats=self.new_object(STATS)?;
                for key in COUNTERS{self.put(stats,key,Long(self.field(this,key).long().unwrap_or_default()))?;}
                stats
            }
            "weakValues"|"softValues"=>{self.put(this,if m.name=="weakValues"{"weakEntries"}else{"softEntries"},true.into())?;this}
            "weakKeys"=>{self.put(this,"weakKeys",true.into())?;this}
            "from" if m.class.ends_with("CacheLoader")=>{
                let loader=self.new_object(m.class)?;
                let field=if m.descriptor.contains("Supplier"){"supplier"}else{"function"};
                self.put(loader,field,first()?)?;
                loader
            }
            "load" if m.class.ends_with("CacheLoader")=>{
                let function=self.field(this,"function");
                if function!=Null {
                    self.virtual_call(function,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?
                } else {
                    self.virtual_call(self.field(this,"supplier"),"get","()Ljava/lang/Object;",&[])?
                }
            }
            "<init>" if m.class.ends_with("CacheLoader")=>Null,
            "newBuilder"=>self.new_object(m.class)?,
            "synchronous" if super::caffeine(m.class)=>{
                let view=self.field(this,"syncView");
                if view!=Null{return Ok(Some(view));}
                let ty=crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                let view=self.new_object(ty)?;
                self.put(view,"asyncCache",this)?;
                self.put(this,"syncView",view)?;
                view
            }
            "maximumSize"|"initialCapacity"|"concurrencyLevel"|"expireAfterWrite"|"expireAfterAccess"|"refreshAfterWrite"=>{
                let n=if m.name.starts_with("expire")||m.name=="refreshAfterWrite" {
                    self.duration_nanos(args)?
                } else if m.name=="maximumSize" {first()?.long()?} else {i64::from(first()?.int()?)};
                if n<0 || matches!(m.name,"concurrencyLevel"|"refreshAfterWrite")&&n==0 {
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid cache size or duration"));
                }
                self.put(this,m.name,Long(n))?;
                this
            }
            "build"|"buildAsync"=>{
                if args.is_empty()&&self.field(this,"refreshAfterWrite")!=Null{return Err(Fault::new("java/lang/IllegalStateException","a refresh policy requires a cache loader"));}
                let kind=if super::caffeine(m.class){crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?}else if args.is_empty(){CACHE}else{LOADING};
                let cache=self.allocate(kind,Data::Map(Vec::new()))?;
                self.object_mut(cache)?.fields=self.object(this)?.fields.clone();
                if let Some(&loader)=args.first(){
                    self.put(cache,"loader",loader)?;
                    self.put(cache,"asyncLoader",m.descriptor.contains("/AsyncCacheLoader;").into())?;
                }
                cache
            }
            _ if !matches!(m.class,CACHE|LOADING)&&!super::caffeine(m.class)=>return Ok(None),
            _=>{
                let now=monotonic_nanos();
                self.cache_prune(this,now)?;
                match m.name {
                    "getIfPresent"|"get"|"getUnchecked"|"apply"|"refresh"=>{
                        let key=first()?;
                        if key==Null{return Err(Fault::null());}
                        if let Some(i)=self.collection_index(this,key)?{
                            let entry=self.pairs_mut(this)?.remove(i);
                            self.put(entry.1,"accessed",Long(now))?;
                            self.pairs_mut(this)?.push(entry);
                            self.cache_expiry(this,key,entry.1,entry.1,now)?;
                            if m.name!="refresh"{self.cache_record(this,"hitCount",1)?;}
                            let item=self.cached_value(entry.1);
                            if m.name=="refresh"||now-self.field(entry.1,"written").long()?>self.field(this,"refreshAfterWrite").long().unwrap_or(i64::MAX){
                                let value=self.cache_load(this,key,item,Null,m.name)?;
                                if m.name=="refresh"{Null}else{value}
                            }else{item}
                        }else{
                            if m.name!="refresh"{self.cache_record(this,"missCount",1)?;}
                            if m.name=="getIfPresent"{Null}else{
                                let operation=if m.descriptor.contains("/BiFunction;"){"getAsync"}else{m.name};
                                let value=self.cache_load(this,key,Null,args.get(1).copied().unwrap_or_default(),operation)?;
                                if m.name=="refresh"{Null}else{value}
                            }
                        }
                    }
                    "invalidate"|"invalidateAll"=>{
                        if args.is_empty(){
                            for (key,entry) in std::mem::take(self.pairs_mut(this)?){self.removed_entry(this,key,entry,0)?;}
                        }
                        else {
                            let keys=if m.name=="invalidate" {vec![first()?]}else{self.iterable_items(first()?)?};
                            for key in keys {
                                if let Some(i)=self.collection_index(this,key)?{
                                    let (key,entry)=self.pairs_mut(this)?.remove(i);
                                    self.removed_entry(this,key,entry,0)?;
                                }
                            }
                        }
                        Null
                    }
                    "cleanUp"=>Null,
                    "put"=>{
                        let item=second()?;
                        if item==Null{return Err(Fault::null());}
                        let value=if synchronous{self.completed_future(item)?}else{item};
                        self.cache_insert(this,first()?,value,now)?;
                        Null
                    }
                    "putAll"=>{
                        for (key,item) in self.pairs(first()?)?.to_vec(){
                            if item==Null{return Err(Fault::null());}
                            let value=if synchronous{self.completed_future(item)?}else{item};
                            self.cache_insert(this,key,value,now)?;
                        }
                        Null
                    }
                    "size"|"estimatedSize"=>Long(self.pairs(this)?.len() as i64),
                    "asMap"=>{
                        let map=self.allocate("java/util/concurrent/ConcurrentHashMap",Data::Map(Vec::new()))?;
                        self.put(map,"cacheSource",this)?;
                        self.put(map,"synchronous",synchronous.into())?;
                        self.sync_cache_view(map,this,false)?;
                        map
                    }
                    _=>return Ok(None),
                }
            }
        };
        if synchronous&&result!=Null&&matches!(m.name,"getIfPresent"|"get"|"getUnchecked"|"apply"){
            if m.name=="getIfPresent"{return Ok(Some(self.field(result,"result")));}
            return self.virtual_call(result,"join","()Ljava/lang/Object;",&[]).map(Some);
        }
        Ok(Some(result))
    }
}
