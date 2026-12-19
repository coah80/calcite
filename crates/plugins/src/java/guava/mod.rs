mod collections;
mod multiset;
mod limited;
pub(super) use limited::LIMITED;
pub(super) const ATOMIC:&str="com/google/common/util/concurrent/AtomicDouble";
pub(super) const ADDER:&str="java/util/concurrent/atomic/DoubleAdder";
pub(super) const STRIPED:&str="com/google/common/util/concurrent/Striped";
mod classpath;
mod range;
mod stopwatch;
mod matcher;
mod table;
mod multimap;
mod cache;
pub(super) const REMOVALS:&[&str]=&["EXPLICIT","REPLACED","COLLECTED","EXPIRED","SIZE"];
pub(super) fn caffeine(class:&str)->bool{
    class.rsplit_once("com/github/benmanes/caffeine/cache/").is_some_and(|(prefix,name)|(prefix.is_empty()||prefix.ends_with('/'))&&matches!(name,"Caffeine"|"Cache"|"LoadingCache"|"AsyncCache"|"AsyncLoadingCache"|"CacheLoader"|"AsyncCacheLoader"|"RemovalListener"|"RemovalCause"|"Expiry"))
}
mod suppliers;
pub(super) use suppliers::native_supplier;

use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};
use super::arg;

const PREFIX: &str = "com/google/common/";
const FACTORY: &str = "com/google/common/util/concurrent/ThreadFactoryBuilder";

pub(crate) fn guava_class(name: &str) -> bool {
    if caffeine(name){return true;}
    let Some(kind) = name.strip_prefix(PREFIX) else { return false };
    if matches!(name,ATOMIC|STRIPED|LIMITED|multiset::LINKED|"com/google/common/collect/Multiset")||suppliers::native(name){return true;}
    match kind {
        "base/Defaults"|"reflect/ClassPath"|"reflect/ClassPath$ResourceInfo"|"reflect/ClassPath$ClassInfo"|
        "collect/Interners"|"collect/Interner"|"base/CaseFormat"|"base/Suppliers"|"base/Supplier"|"base/Function"|"base/Predicate"|
        "base/Stopwatch"|"io/BaseEncoding"|"collect/ObjectArrays"|"io/Resources"|"collect/ImmutableRangeMap"|"collect/ImmutableRangeMap$Builder"|"collect/TreeRangeMap"|"collect/RangeMap"|"base/CharMatcher"|"collect/Range"|"collect/BoundType"|"reflect/TypeToken"|"reflect/TypeToken$TypeSet"|"primitives/Primitives"|"primitives/Ints"|"primitives/Longs"|"primitives/Doubles"|"primitives/Floats"|"primitives/Shorts"|"primitives/Bytes"|"primitives/Chars"|"primitives/Booleans"|"io/Files"|"io/CharSink"|"io/CharSource"|"io/ByteSource"|"hash/Hashing"|"hash/HashFunction"|"hash/Hasher"|"hash/PrimitiveSink"|"hash/HashCode"|"io/CharStreams" | "io/ByteStreams" | "io/ByteArrayDataInput" | "io/ByteArrayDataOutput" | "base/Charsets" | "base/Preconditions" | "base/Verify" | "base/Throwables" | "base/Strings" | "base/Objects" | "base/MoreObjects"
            | "base/Enums" | "base/Optional" | "base/Ticker" | "base/Joiner" | "base/Joiner$MapJoiner" | "base/Splitter" | "base/Splitter$MapSplitter"
            |"util/concurrent/AbstractFuture"|"util/concurrent/SettableFuture"|"util/concurrent/MoreExecutors"|"util/concurrent/ListeningExecutorService"|"util/concurrent/ListeningScheduledExecutorService"|"util/concurrent/ListenableFuture"|"util/concurrent/Futures"
            | "base/Ascii" | "util/concurrent/ThreadFactoryBuilder" | "cache/CacheBuilder"
            | "cache/Cache" | "cache/RemovalCause" | "cache/RemovalNotification" | "cache/RemovalListener" | "cache/CacheStats" | "cache/LoadingCache" | "cache/CacheLoader" => true,
        _ => kind.strip_prefix("collect/").is_some_and(collections::supported),
    }
}

pub(super) const ORDERING:&str="com/google/common/collect/Ordering";
pub(super) const LISTENING:&str="com/google/common/util/concurrent/ListeningExecutorService";
pub(super) const LISTENING_SCHEDULED:&str="com/google/common/util/concurrent/ListeningScheduledExecutorService";
pub(super) const LISTENABLE:&str="com/google/common/util/concurrent/ListenableFuture";
pub(super) fn assignable(name: &str, target: &str) -> bool {
    if matches!((name,target),("com/google/common/io/ByteArrayDataInput","java/io/DataInput")|("com/google/common/io/ByteArrayDataOutput","java/io/DataOutput")){return true;}
    if name=="com/google/common/cache/RemovalNotification"&&matches!(target,"java/util/Map$Entry"|"java/util/AbstractMap$SimpleImmutableEntry"){return true;}
    if matches!((name,target),(ATOMIC|ADDER,"java/lang/Number")|(multiset::LINKED,"java/lang/Iterable"|"java/util/Collection"|"com/google/common/collect/Multiset")|(LIMITED,"java/io/InputStream"|"java/io/FilterInputStream"|"java/io/Closeable"|"java/lang/AutoCloseable")){return true;}
    if suppliers::assignable(name,target){return true;}
    if name==classpath::CLASS&&target==classpath::RESOURCE{return true;}
    if name=="com/google/common/reflect/TypeToken$TypeSet"{
        return matches!(target,"java/util/Set"|"java/util/Collection"|"java/lang/Iterable");
    }
    if let Some(kind) = name.strip_prefix("com/google/common/collect/") {
        return matches!(kind,"TreeRangeMap"|"ImmutableRangeMap")&&target=="com/google/common/collect/RangeMap"||collections::assignable(kind, target);
    }
    matches!((name,target),
        ("com/google/common/util/concurrent/AbstractFuture"|"com/google/common/util/concurrent/SettableFuture",LISTENABLE|"java/util/concurrent/Future")
        | (LISTENING|LISTENING_SCHEDULED,"java/util/concurrent/ExecutorService"|"java/util/concurrent/Executor")
        |(LISTENING_SCHEDULED,LISTENING|"java/util/concurrent/ScheduledExecutorService")
        |(LISTENABLE,"java/util/concurrent/Future"|"java/lang/Runnable"|"java/util/concurrent/RunnableFuture")
        | ("com/google/common/cache/LoadingCache","com/google/common/cache/Cache")
        | ("com/google/common/base/Predicate","java/util/function/Predicate")
        | ("com/google/common/base/Supplier","java/util/function/Supplier")
        | ("com/google/common/base/Function","java/util/function/Function"))
}

impl Execution<'_> {
    fn guava_hierarchy(&mut self,token:Value)->Result<Value>{
        let mut types=vec![token];
        let mut seen=std::collections::HashSet::new();
        let mut idx=0;
        while idx<types.len(){
            self.charge(16)?;
            let current=types[idx];
            let ty=self.raw_type(self.field(current,"type"))?;
            let name=self.text(ty)?.to_owned();
            if !seen.insert(name){
                types.remove(idx);
                continue;
            }
            idx+=1;
            let interfaces=self.interfaces(ty,Member::new("java/lang/Class","getGenericInterfaces","()[Ljava/lang/reflect/Type;"))?;
            let mut bases=self.vm.heap.values(interfaces)?.to_vec();
            let parent=self.superclass(ty,true)?;
            if parent!=Value::Null{bases.push(parent);}
            for base in bases{
                let value=self.new_object("com/google/common/reflect/TypeToken")?;
                types.push(self.token_type(value,base)?);
                if types.len()>4096{return Err(Fault::invalid("class hierarchy is too large"));}
            }
        }
        let set=self.allocate("com/google/common/reflect/TypeToken$TypeSet",Data::Values(types))?;
        self.put(set,"immutable",true.into())?;
        Ok(set)
    }

    fn guava_check(&mut self, m: Member<'_>, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let value = arg(args,0)?;
        let (failed, class) = match m.name {
            "verify" => (!value.truth(),"com/google/common/base/VerifyException"),
            "verifyNotNull" => (value==Null,"com/google/common/base/VerifyException"),
            "checkArgument" => (!value.truth(), "java/lang/IllegalArgumentException"),
            "checkState" => (!value.truth(), "java/lang/IllegalStateException"),
            "checkNotNull" => (value == Null, "java/lang/NullPointerException"),
            "checkElementIndex" | "checkPositionIndex" | "checkPositionIndexes" => {
                let index = value.int()?;
                let end = arg(args,1)?.int()?;
                let failed = index < 0 || index > end || (m.name == "checkElementIndex" && index == end)
                    || (m.name == "checkPositionIndexes" && end > arg(args,2)?.int()?);
                (failed, "java/lang/IndexOutOfBoundsException")
            }
            _ => return Ok(None),
        };
        if failed {
            let mut message = String::new();
            if let Some(&template) = args.get(1) {
                message = self.describe(template, "")?;
                let params = if m.descriptor.contains("[Ljava/lang/Object;") {
                    self.vm.heap.values(arg(args,2)?)?.to_vec()
                } else { args[2..].to_vec() };
                let mut extra = Vec::new();
                for item in params {
                    let text = self.describe(item,"")?;
                    self.charge(message.len()+text.len())?;
                    if message.contains("%s") { message = message.replacen("%s", &text, 1); }
                    else { extra.push(text); }
                }
                if !extra.is_empty() { message.push_str(&format!(" [{}]", extra.join(", "))); }
            }
            return Err(Fault::new(class,message));
        }
        Ok(Some(if m.result() == "V" { Null } else { value }))
    }

    fn guava_delimiter(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args,0);
        let result = match m.name {
            "onPattern"|"on" if m.name=="onPattern"||m.descriptor.starts_with("(Ljava/util/regex/Pattern;")=>{
                let pattern=first()?;
                let sep=self.text(pattern)?.to_owned();
                let splitter=self.allocate(m.class,Data::Text(sep))?;
                self.put(splitter,"pattern",pattern)?;
                splitter
            }
            "on" if m.descriptor.starts_with("(Lcom/google/common/base/CharMatcher;")=>{
                let splitter=self.allocate(m.class,Data::Text(String::new()))?;
                self.put(splitter,"matcher",first()?)?;
                splitter
            }
            "on" => {
                let sep = self.describe(first()?,m.arguments().next().unwrap_or_default())?;
                if sep.is_empty() && m.class.ends_with("Splitter") {
                    return Err(Fault::new("java/lang/IllegalArgumentException","empty separator"));
                }
                self.allocate(m.class,Data::Text(sep))?
            }
            "omitEmptyStrings" | "trimResults" | "skipNulls" | "useForNull" | "limit" | "withKeyValueSeparator" => {
                let target = reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                let copy = self.copy_object(this,target)?;
                let value = match m.name {
                    "withKeyValueSeparator" => {
                        let sep = self.describe(first()?,m.arguments().next().unwrap_or_default())?;
                        if sep.is_empty() && target.ends_with("Splitter") {
                            return Err(Fault::new("java/lang/IllegalArgumentException","empty separator"));
                        }
                        self.string(sep)?
                    }
                    "limit" if first()?.int()? <= 0 => return Err(Fault::new("java/lang/IllegalArgumentException","invalid limit")),
                    _ => args.first().copied().unwrap_or(true.into())
                };
                self.put(copy,m.name,value)?;
                copy
            }
            "join" | "appendTo" => {
                let output = if m.name == "appendTo" {Some(first()?)} else {None};
                let args = if output.is_some() {&args[1..]} else {args};
                let sep = self.text(this)?.to_owned();
                let mut pieces = Vec::new();
                if let Ok(key_sep) = self.text(self.field(this,"withKeyValueSeparator")) {
                    let key_sep = key_sep.to_owned();
                    for (key,value) in self.pairs(arg(args,0)?)?.to_vec() {
                        let part = format!("{}{key_sep}{}",self.describe(key,"")?,self.describe(value,"")?);
                        self.charge(part.len()+sep.len())?;
                        pieces.push(part);
                    }
                } else {
                    let (&last, rest) = args.split_last().ok_or_else(||Fault::missing(&m))?;
                    let mut values = rest.to_vec();
                    values.extend(self.iterable_items(last)?);
                    for mut item in values {
                        if item == Null {
                            if self.field(this,"skipNulls").truth() { continue; }
                            item = self.field(this,"useForNull");
                            if item == Null { return Err(Fault::null()); }
                        }
                        let part = self.describe(item,"")?;
                        self.charge(part.len()+sep.len())?;
                        pieces.push(part);
                    }
                }
                let joined=self.string(pieces.join(&sep))?;
                if let Some(target)=output {
                    self.virtual_call(target,"append","(Ljava/lang/CharSequence;)Ljava/lang/Appendable;",&[joined])?;
                    target
                } else { joined }
            }
            "split" | "splitToList" => {
                let text = self.text(first()?)?.to_owned();
                let sep = self.text(this)?.to_owned();
                let trim = self.field(this,"trimResults").truth();
                let omit = self.field(this,"omitEmptyStrings").truth();
                let limit = self.field(this,"limit").int().unwrap_or(i32::MAX);
                let pair = self.text(self.field(this,"withKeyValueSeparator")).ok().map(str::to_owned);
                let items = if pair.is_some() { self.empty_collection("Ljava/util/Map;")? } else { self.list(Vec::new())? };
                let pattern=self.field(this,"pattern");
                let matcher=self.field(this,"matcher");
                let parts=if matcher!=Null{
                    Some(self.matcher_split(matcher,&text,limit)?)
                }else if pattern!=Null{
                    let array=self.string_regex("split",first()?,pattern,Some(Value::Int(limit)))?;
                    Some(self.vm.heap.values(array)?.iter().map(|&v|self.text(v).map(str::to_owned)).collect::<Result<Vec<_>>>()?)
                }else{None};
                let split:Box<dyn Iterator<Item=&str>+'_>=match &parts{
                    Some(values)=>Box::new(values.iter().map(String::as_str)),
                    None=>Box::new(text.splitn(limit as usize,&sep)),
                };
                for item in split {
                    self.charge(item.len()+1)?;
                    let trim_matcher=self.field(this,"trimResults");
                    let item=if matches!(trim_matcher,Value::Ref(_)){self.matcher_trim(trim_matcher,item)?}else if trim{item.trim()}else{item};
                    if omit && item.is_empty() { continue; }
                    if let Some(kv) = &pair {
                        let Some((key,value)) = item.split_once(kv) else {
                            return Err(Fault::new("java/lang/IllegalArgumentException","expected a key and value"));
                        };
                        let key = self.string(key.to_owned())?;
                        let value = self.string(value.to_owned())?;
                        if self.map_put(items,key,value)? != Null {
                            return Err(Fault::new("java/lang/IllegalArgumentException","duplicate key"));
                        }
                    } else {
                        let value = self.string(item.to_owned())?;
                        self.vm.heap.reserve(size_of::<Value>())?;
                        self.vm.heap.values_mut(items)?.push(value);
                    }
                }
                items
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(crate) fn data_input(&mut self,bytes:Vec<u8>)->Result<Value>{
        self.stream("com/google/common/io/ByteArrayDataInput",bytes)
    }

    pub(in crate::java) fn atomic_double(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Float,Double,Null};
        let old=self.field(this,"value").double().unwrap_or_default();
        let result=match m.name{
            "<init>"|"set"|"lazySet"|"reset"|"sumThenReset"|"getAndSet"=>{
                self.put(this,"value",args.first().copied().unwrap_or(Double(0.0)))?;
                if m.result()=="D"{Double(old)}else{Null}
            }
            "get"|"sum"|"doubleValue"=>Double(old),
            "intValue"=>Int(old as i32),
            "longValue"=>Long(old as i64),
            "floatValue"=>Float(old as f32),
            "compareAndSet"|"weakCompareAndSet"=>{
                let equal=old.to_bits()==arg(args,0)?.double()?.to_bits();
                if equal{self.put(this,"value",arg(args,1)?)?;}
                equal.into()
            }
            "getAndAdd"|"addAndGet"|"add"=>{
                let next=old+arg(args,0)?.double()?;
                self.put(this,"value",Double(next))?;
                match m.name{"getAndAdd"=>Double(old),"addAndGet"=>Double(next),_=>Null}
            }
            "toString"=>self.string(format!("{old:?}"))?,
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(super) fn guava(&mut self,m: Member<'_>,this: Value,args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        if caffeine(m.class){return self.guava_cache(m,this,args);}
        let Some(kind) = m.class.strip_prefix(PREFIX) else { return Ok(None) };
        if matches!(kind,"reflect/ClassPath"|"reflect/ClassPath$ResourceInfo"|"reflect/ClassPath$ClassInfo"){
            return self.class_path(m,this,args);
        }
        let first = || arg(args,0);
        let result = match (kind,m.name) {
            ("base/Defaults","defaultValue")=>{
                let ty=self.text(first()?)?;
                match super::PRIMITIVES.iter().find(|p|p.0==ty&&p.1!="V"){
                    Some(&(_,desc,class))=>self.boxed(class,Value::zero(desc))?,
                    None=>Null,
                }
            }
            ("collect/LinkedHashMultiset"|"collect/Multiset",_)=>return self.multiset(m,this,args),
            ("collect/Maps","synchronizedBiMap")=>{let map=first()?;self.object(map)?;map}
            ("primitives/Bytes","contains"|"indexOf")=>{
                let bytes=self.bytes(first()?)?;
                let index=match arg(args,1)?{
                    Value::Int(byte)=>bytes.iter().position(|&b|b==byte as u8),
                    target=>{
                        let needle=self.bytes(target)?;
                        if needle.is_empty(){Some(0)}else{bytes.windows(needle.len()).position(|part|part==needle)}
                    }
                };
                if m.name=="contains"{index.is_some().into()}else{Value::Int(index.map_or(-1,|i|i as i32))}
            }
            ("primitives/Bytes","concat")=>{
                let arrays=self.vm.heap.values(first()?)?;
                let mut len=0;
                for &array in arrays.iter(){
                    len+=self.bytes(array)?.len();
                    if len>super::io::MAX_TRANSFER{return Err(Fault::invalid("byte array exceeds transfer limit"));}
                }
                let mut bytes=Vec::with_capacity(len);
                for &array in arrays.iter(){bytes.extend_from_slice(self.bytes(array)?);}
                self.allocate("[B",Data::Bytes(bytes))?
            }
            ("primitives/Ints","constrainToRange")=>{
                let (min,max)=(arg(args,1)?.int()?,arg(args,2)?.int()?);
                if min>max{return Err(Fault::new("java/lang/IllegalArgumentException","min exceeds max"));}
                Value::Int(first()?.int()?.clamp(min,max))
            }
            ("io/ByteStreams","limit")=>{
                let input=first()?;
                self.object(input)?;
                let limit=arg(args,1)?;
                if limit.long()?<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative stream limit"));}
                let stream=self.new_object(LIMITED)?;
                self.put(stream,"input",input)?;
                self.put(stream,"left",limit)?;
                stream
            }
            ("util/concurrent/Striped","lock"|"lazyWeakLock"|"readWriteLock"|"lazyWeakReadWriteLock")=>{
                let count=first()?.int()?;
                if !(1..=1<<30).contains(&count){return Err(Fault::new("java/lang/IllegalArgumentException","invalid stripe count"));}
                let stripes=self.new_object(STRIPED)?;
                self.put(stripes,"size",Value::Int((count as u32).next_power_of_two() as i32))?;
                self.put(stripes,"rw",matches!(m.name,"readWriteLock"|"lazyWeakReadWriteLock").into())?;
                stripes
            }
            ("util/concurrent/Striped","size")=>self.field(this,"size"),
            ("util/concurrent/Striped","get"|"getAt")=>{
                let size=self.field(this,"size").int()?;
                let index=if m.name=="get"{
                    let mut hash=self.virtual_call(first()?,"hashCode","()I",&[])?.int()? as u32;
                    hash^=(hash>>20)^(hash>>12);
                    ((hash^(hash>>7)^(hash>>4)) as i32)&(size-1)
                }else{first()?.int()?};
                if !(0..size).contains(&index){return Err(Fault::new("java/lang/IndexOutOfBoundsException","stripe index"));}
                let key=index.to_string();
                let mut lock=self.field(this,&key);
                if lock==Null{
                    let ty=if self.field(this,"rw").truth(){"java/util/concurrent/locks/ReentrantReadWriteLock"}else{"java/util/concurrent/locks/ReentrantLock"};
                    lock=self.new_object(ty)?;
                    self.invoke(Member::new(ty,"<init>","()V"),Some(lock),&[],true)?;
                    self.put(this,&key,lock)?;
                }
                lock
            }
            ("collect/Interners","newStrongInterner")=>self.allocate("com/google/common/collect/Interner",Data::Map(Vec::new()))?,
            ("collect/Interner","intern")=>{
                let value=first()?;
                if value==Null{return Err(Fault::null());}
                if let Some(index)=self.collection_index(this,value)?{
                    self.pairs(this)?[index].0
                }else{
                    self.vm.heap.put_pair(this,None,value,Null)?;
                    value
                }
            }
            ("base/CaseFormat","to")=>{
                let text=self.text(arg(args,1)?)?;
                let result=case_format(self.text(this)?,self.text(first()?)?,text);
                self.charge(result.len())?;
                self.string(result)?
            }
            ("base/Suppliers",_)=>return self.supplier_factory(m,args),
            ("util/concurrent/MoreExecutors","listeningDecorator")=>{
                let pool=first()?;
                if self.is_instance(pool,LISTENING)?{pool}else{
                    let kind=if self.is_instance(pool,"java/util/concurrent/ScheduledExecutorService")?{LISTENING_SCHEDULED}else{LISTENING};
                    let wrapper=self.new_object(kind)?;
                    self.put(wrapper,"executor",pool)?;
                    wrapper
                }
            }
            ("util/concurrent/MoreExecutors","directExecutor"|"newDirectExecutorService")=>{
                let pool=self.new_object(LISTENING)?;
                self.put(pool,"direct",true.into())?;
                pool
            }
            ("util/concurrent/ListeningExecutorService"|"util/concurrent/ListeningScheduledExecutorService",_)=>{
                return self.concurrent(Member::new("java/util/concurrent/ScheduledExecutorService",m.name,m.descriptor),this,args)
            }
            ("util/concurrent/AbstractFuture","<init>")=>{
                self.object_mut(this)?.data=Data::Values(Vec::new());
                Null
            }
            ("util/concurrent/SettableFuture","create")=>self.allocate(m.class,Data::Values(Vec::new()))?,
            ("util/concurrent/SettableFuture"|"util/concurrent/AbstractFuture","set"|"setException")=>{
                let (value,error)=if m.name=="set"{(first()?,Null)}else{(Null,first()?)};
                self.finish_future(this,value,error)?.into()
            }
            ("util/concurrent/SettableFuture"|"util/concurrent/AbstractFuture","setFuture")=>{
                if self.field(this,"done").truth(){false.into()}else{
                    self.chain_future(first()?,this,"forward",Null,Null)?;
                    true.into()
                }
            }
            ("util/concurrent/SettableFuture"|"util/concurrent/AbstractFuture"|"util/concurrent/ListenableFuture",_)=>return self.future_api(m,this,args),
            ("util/concurrent/Futures","immediateFuture"|"immediateVoidFuture")=>{
                let future=self.allocate(LISTENABLE,Data::Values(Vec::new()))?;
                self.finish_future(future,args.first().copied().unwrap_or_default(),Null)?;
                future
            }
            ("util/concurrent/Futures","addCallback")=>{
                self.chain_future(first()?,Null,"callback",arg(args,1)?,arg(args,2)?)?;
                Null
            }
            ("base/CharMatcher",_)=>return self.char_matcher(m,this,args),
            ("base/Stopwatch",_)=>return self.stopwatch(m,this,args),
            ("io/Resources","getResource")=>{
                let url=if args.len()==2{
                    self.virtual_call(first()?,"getResource","(Ljava/lang/String;)Ljava/net/URL;",&[args[1]])?
                }else{
                    let loader=self.loader_object(self.owner)?;
                    self.virtual_call(loader,"getResource","(Ljava/lang/String;)Ljava/net/URL;",&[first()?])?
                };
                if url==Null{return Err(Fault::new("java/lang/IllegalArgumentException","resource not found"));}
                url
            }
            ("io/Resources","toByteArray"|"toString"|"readLines"|"copy")=>{
                let stream=self.virtual_call(first()?,"openStream","()Ljava/io/InputStream;",&[])?;
                let result=self.remaining_bytes(stream);
                self.virtual_call(stream,"close","()V",&[])?;
                let bytes=result?;
                match m.name{
                    "toByteArray"=>self.allocate("[B",Data::Bytes(bytes))?,
                    "copy"=>{self.stream_write(arg(args,1)?,&bytes)?;Null}
                    _=>{
                        let text=crate::java::charset::decode(&bytes,self.text(arg(args,1)?)?)?;
                        if m.name=="readLines"{
                            let lines=text.lines().map(|line|self.string(line)).collect::<Result<_>>()?;
                            self.list(lines)?
                        }else{self.string(text)?}
                    }
                }
            }
            ("collect/ImmutableRangeMap"|"collect/ImmutableRangeMap$Builder"|"collect/RangeMap"|"collect/TreeRangeMap",_)=>return self.tree_ranges(m,this,args),
            ("io/BaseEncoding","base16"|"upperCase"|"lowerCase")=>self.named(m.class,if m.name=="lowerCase"{"lower"}else{"upper"})?,
            ("io/BaseEncoding","encode")=>{
                let mut text=super::digest::hex(self.digest_slice(args)?);
                if self.text(this)?=="upper"{text.make_ascii_uppercase();}
                self.string(text)?
            }
            ("io/BaseEncoding","decode"|"canDecode")=>{
                let text=self.text(first()?)?;
                let upper=self.text(this)?=="upper";
                let valid=text.len()%2==0&&text.bytes().all(|b|b.is_ascii_hexdigit()&&(b.is_ascii_digit()||b.is_ascii_uppercase()==upper));
                if m.name=="canDecode"{valid.into()}else{
                    if !valid{return Err(Fault::new("java/lang/IllegalArgumentException","invalid base16"));}
                    return self.digests(Member::new("java/util/HexFormat","parseHex","(Ljava/lang/CharSequence;)[B"),this,args);
                }
            }
            ("collect/Range",_)=>return self.range_api(m,this,args),
            ("reflect/TypeToken","of")=>{
                let token=self.new_object(m.class)?;
                self.token_type(token,first()?)?
            }
            ("reflect/TypeToken","<init>")=>{
                let ty=self.captured_type(this)?;
                self.token_type(this,ty)?;
                Null
            }
            ("reflect/TypeToken","getTypes")=>self.guava_hierarchy(this)?,
            ("reflect/TypeToken$TypeSet","rawTypes"|"interfaces"|"classes")=>{
                let mut items=Vec::new();
                for token in self.vm.heap.values(this)?.to_vec(){
                    let raw=self.raw_type(self.field(token,"type"))?;
                    if m.name=="rawTypes"{items.push(raw);}
                    else if self.virtual_call(raw,"isInterface","()Z",&[])?.truth()==(m.name=="interfaces"){items.push(token);}
                }
                let set=self.allocate(if m.name=="rawTypes"{"java/util/LinkedHashSet"}else{m.class},Data::Values(items))?;
                self.put(set,"immutable",true.into())?;
                set
            }
            ("reflect/TypeToken$TypeSet",_)=>return self.collections(Member::new("java/util/Set",m.name,m.descriptor),this,args),
            ("reflect/TypeToken","getType")=>self.field(this,"type"),
            ("reflect/TypeToken","wrap"|"unwrap"|"isPrimitive")|("primitives/Primitives","wrap"|"unwrap"|"isWrapperType")=>{
                let token=kind=="reflect/TypeToken";
                let ty=if token{self.field(this,"type")}else{first()?};
                let name=self.text(ty)?;
                let wrap=matches!(m.name,"wrap"|"isPrimitive");
                let converted=super::members::PRIMITIVES.iter().find_map(|&(primitive,_,wrapper)|{
                    let (from,to)=if wrap{(primitive,wrapper)}else{(wrapper,primitive)};
                    (name==from).then_some(to)
                });
                if m.name.starts_with("is"){converted.is_some().into()}
                else if let Some(changed)=converted{
                    let class=self.vm.heap.class_object(0,changed)?;
                    if token{
                        let result=self.new_object(m.class)?;
                        self.token_type(result,class)?
                    }else{class}
                }else if token{this}else{ty}
            }
            ("reflect/TypeToken","getRawType")=>self.raw_type(self.field(this,"type"))?,
            ("reflect/TypeToken","isSubtypeOf"|"isSupertypeOf")=>{
                let own=self.raw_type(self.field(this,"type"))?;
                let mut arg=first()?;
                if self.field(arg,"type")!=Null{arg=self.field(arg,"type");}
                let other=self.raw_type(arg)?;
                let (target,class)=if m.name=="isSubtypeOf"{(other,own)}else{(own,other)};
                self.virtual_call(target,"isAssignableFrom","(Ljava/lang/Class;)Z",&[class])?
            }
            ("base/Enums","getIfPresent")=>{
                let constants=self.virtual_call(first()?,"getEnumConstants","()[Ljava/lang/Object;",&[])?;
                let target=self.text(arg(args,1)?)?;
                let found=self.vm.heap.values(constants)?.iter().copied().find(|value|{
                    let name=self.field(*value,"name");
                    self.text(if name==Null{*value}else{name}).ok()==Some(target)
                });
                self.boxed("com/google/common/base/Optional",found.unwrap_or_default())?
            }
            ("base/Optional","orNull")=>self.field(this,"value"),
            ("base/Optional","or")=>{
                let inner=self.field(this,"value");
                if m.descriptor.starts_with("(Lcom/google/common/base/Optional;"){
                    if inner==Null{first()?}else{this}
                }else if inner!=Null{inner}
                else if m.descriptor.starts_with("(Lcom/google/common/base/Supplier;"){
                    self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?
                }else if first()?==Null{return Err(Fault::null());}
                else{first()?}
            }
            ("base/Optional",method)=>{
                let name=match method{"absent"=>"empty","fromNullable"=>"ofNullable",other=>other};
                return self.collections(Member::new(m.class,name,m.descriptor),this,args);
            }
            (ty,"asList") if ty.starts_with("primitives/")=>{
                let array=first()?;
                let len=self.object(array)?.data.array_len()?;
                self.list_view(array,0,len,true)?
            }
            (ty,"toArray") if ty.starts_with("primitives/")=>{
                let (class,getter,descriptor)=match ty{
                    "primitives/Booleans"=>("[Z","booleanValue","()Z"),
                    "primitives/Chars"=>("[C","charValue","()C"),
                    "primitives/Bytes"=>("[B","byteValue","()B"),
                    "primitives/Shorts"=>("[S","shortValue","()S"),
                    "primitives/Ints"=>("[I","intValue","()I"),
                    "primitives/Longs"=>("[J","longValue","()J"),
                    "primitives/Floats"=>("[F","floatValue","()F"),
                    "primitives/Doubles"=>("[D","doubleValue","()D"),
                    _=>return Ok(None),
                };
                let items=self.iterable_items(first()?)?;
                let array=self.array(class,&[Value::Int(items.len() as i32)])?;
                for (i,item) in items.into_iter().enumerate(){
                    if item==Null{return Err(Fault::null());}
                    let value=self.virtual_call(item,getter,descriptor,&[])?;
                    self.object_mut(array)?.data.array_set(i,value)?;
                }
                array
            }
            (ty,"tryParse") if ty.starts_with("primitives/")=>{
                let class=reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                let text=self.text(first()?)?;
                let radix=args.get(1).map_or(Ok(10),|v|v.int())? as u32;
                if text.starts_with('+')&&matches!(class,"java/lang/Integer"|"java/lang/Long"){Null}
                else if let Ok(value)=super::numbers::parse(class,text,radix){self.boxed(class,value)?}
                else{Null}
            }
            ("io/Files","touch"|"createParentDirs")=>{
                let path=self.file_path(first()?)?;
                if m.name=="createParentDirs"{
                    if let Some(dir)=path.parent(){super::io::create_directory(dir,true)?;}
                }else if path.exists(){
                    std::fs::OpenOptions::new().write(true).open(path)?.set_modified(std::time::SystemTime::now())?;
                }else{self.write_file(&path,&[])?;}
                Null
            }
            ("io/Files","write"|"append")=>{
                let path=self.file_path(arg(args,1)?)?;
                let mut bytes=if m.name=="append"&&path.is_file(){self.read_file(&path)?}else{Vec::new()};
                if let Some(&charset)=args.get(2){
                    let text=self.describe(first()?,"")?;
                    bytes.extend(super::charset::encode(&text,self.text(charset)?)?);
                }else{bytes.extend_from_slice(self.bytes(first()?)?);}
                self.write_file(&path,&bytes)?;
                Null
            }
            ("io/Files","toByteArray"|"toString"|"readLines")=>{
                let bytes=self.read_file(&self.file_path(first()?)?)?;
                if m.name=="toByteArray"{self.allocate("[B",Data::Bytes(bytes))?}
                else{
                    let text=super::charset::decode(&bytes,self.text(arg(args,1)?)?)?;
                    if m.name=="readLines"{
                        let items=text.lines().map(|s|self.string(s)).collect::<Result<_>>()?;
                        self.list(items)?
                    }else{self.string(text)?}
                }
            }
            ("io/Files","asCharSink")=>{
                let sink=self.new_object("com/google/common/io/CharSink")?;
                let append=!self.vm.heap.values(arg(args,2)?)?.is_empty();
                self.put(sink,"file",first()?)?;
                self.put(sink,"charset",arg(args,1)?)?;
                self.put(sink,"append",append.into())?;
                sink
            }
            ("io/CharSink","write")=>{
                let method=if self.field(this,"append").truth(){"append"}else{"write"};
                let values=[first()?,self.field(this,"file"),self.field(this,"charset")];
                return self.guava(Member::new("com/google/common/io/Files",method,m.descriptor),Null,&values);
            }
            ("io/Files","asByteSource"|"asCharSource")=>{
                let source=self.new_object(if m.name=="asCharSource"{"com/google/common/io/CharSource"}else{"com/google/common/io/ByteSource"})?;
                if m.name=="asCharSource"{self.put(source,"charset",arg(args,1)?)?;}
                self.put(source,"file",first()?)?;
                source
            }
            ("io/CharSource","read"|"readLines")=>{
                let method=if m.name=="read"{"toString"}else{"readLines"};
                return self.guava(Member::new("com/google/common/io/Files",method,m.descriptor),Null,&[self.field(this,"file"),self.field(this,"charset")]);
            }
            ("io/ByteSource","read"|"openStream"|"hash")=>{
                let file=self.field(this,"file");
                let resource=self.field(this,"resource");
                let bytes=if resource!=Null{
                    let owner=self.object(resource)?.owner;
                    self.vm.classes.loaders[owner].read(self.text(resource)?)?.ok_or_else(||Fault::new("java/io/IOException","missing resource"))?
                }else{self.read_file(&self.file_path(file)?)?};
                if m.name=="openStream"{self.stream("java/io/ByteArrayInputStream",bytes)?}
                else if m.name=="hash"{self.hash_code(first()?,&bytes)?}
                else{self.allocate("[B",Data::Bytes(bytes))?}
            }
            ("hash/PrimitiveSink",_)=>return self.digests(Member::new("com/google/common/hash/Hasher",m.name,m.descriptor),this,args),
            ("hash/Hashing"|"hash/HashFunction"|"hash/Hasher"|"hash/HashCode",_)=>return self.digests(m,this,args),
            ("io/ByteStreams","newDataInput")=>{
                let source=first()?;
                let bytes=if self.vm.heap.class(source)?=="[B"{
                    let start=args.get(1).map_or(Ok(0),|v|v.int())? as usize;
                    self.bytes(source)?.get(start..).ok_or_else(super::io::index_error)?.to_vec()
                }else{self.remaining_bytes(source)?};
                self.data_input(bytes)?
            }
            ("io/ByteStreams","newDataOutput")=>{
                let buffer=match args.first().copied(){
                    Some(Value::Int(n)) if n<0=>return Err(Fault::new("java/lang/IllegalArgumentException","negative size")),
                    Some(value@Value::Ref(_))=>value,
                    _=>self.stream("java/io/ByteArrayOutputStream",Vec::new())?,
                };
                let output=self.new_object("com/google/common/io/ByteArrayDataOutput")?;
                self.put(output,"destination",buffer)?;
                output
            }
            ("io/ByteArrayDataOutput","toByteArray")=>{
                let output=self.field(this,"destination");
                self.allocate("[B",Data::Bytes(self.bytes(output)?.to_vec()))?
            }
            ("io/ByteArrayDataInput"|"io/ByteArrayDataOutput",_)=>{
                let class=if kind.ends_with("Input"){"java/io/DataInputStream"}else{"java/io/DataOutputStream"};
                return self.io(Member::new(class,m.name,m.descriptor),this,args).map_err(|err|
                    if err.class=="java/io/EOFException"{Fault::new("java/lang/IllegalStateException",err.to_string())}else{err});
            }
            ("io/ByteStreams","readBytes")=>{
                let data=self.remaining_bytes(first()?)?;
                let processor=arg(args,1)?;
                let mut processed=0;
                for bytes in data.chunks(8192){
                    self.charge(bytes.len()/32)?;
                    processed+=bytes.len();
                    let array=self.allocate("[B",Data::Bytes(bytes.to_vec()))?;
                    let result=self.virtual_call(processor,"processBytes","([BII)Z",&[array,Value::Int(0),Value::Int(bytes.len() as i32)])?;
                    if !result.truth(){break;}
                }
                if processed<data.len(){
                    let at=self.field(first()?,"cursor").int()?;
                    self.put(first()?,"cursor",Value::Int(at-(data.len()-processed) as i32))?;
                }
                self.virtual_call(processor,"getResult","()Ljava/lang/Object;",&[])?
            }
            ("io/CharStreams","toString"|"readLines") | ("io/ByteStreams","toByteArray") => {
                let bytes=self.remaining_bytes(first()?)?;
                match m.name {
                    "toByteArray"=>self.allocate("[B",Data::Bytes(bytes))?,
                    "readLines"=>{
                        let lines=String::from_utf8_lossy(&bytes).lines().map(|s|self.string(s)).collect::<Result<_>>()?;
                        self.list(lines)?
                    }
                    _=>self.string(String::from_utf8_lossy(&bytes).into_owned())?,
                }
            }
            ("io/Files","copy"|"move")=>return self.io(m,this,args),
            ("io/ByteStreams","copy") if m.descriptor.starts_with("(Ljava/nio/channels/")=> self.copy_channel(first()?,arg(args,1)?)?,
            ("io/CharStreams"|"io/ByteStreams","copy") => {
                let data=self.remaining_bytes(first()?)?;
                self.stream_write(arg(args,1)?,&data)?;
                Value::Long(if kind=="io/CharStreams" {String::from_utf8_lossy(&data).encode_utf16().count()} else {data.len()} as i64)
            }
            ("base/Throwables","lazyStackTrace")=>{
                let trace=self.virtual_call(first()?,"getStackTrace","()[Ljava/lang/StackTraceElement;",&[])?;
                self.list(self.vm.heap.values(trace)?.to_vec())?
            }
            ("base/Throwables","lazyStackTraceIsLazy")=>false.into(),
            ("base/Throwables","getStackTraceAsString")=>self.string(self.throwable_text(first()?)?)?,
            ("base/Throwables","getRootCause"|"getCausalChain")=>{
                let mut chain=vec![first()?];
                let mut current=first()?;
                while self.field(current,"cause")!=Null{
                    current=self.field(current,"cause");
                    if chain.contains(&current){return Err(Fault::new("java/lang/IllegalArgumentException","loop in causal chain"));}
                    self.charge(chain.len())?;
                    chain.push(current);
                }
                if m.name=="getRootCause"{current}else{self.list(chain)?}
            }
            ("base/Throwables","throwIfUnchecked"|"propagateIfPossible"|"throwIfInstanceOf")=>{
                let error=first()?;
                if error!=Null {
                    if m.name!="throwIfInstanceOf" && (self.is_instance(error,"java/lang/RuntimeException")?||self.is_instance(error,"java/lang/Error")?){return Err(self.throwable(error)?);}
                    for &ty in &args[1..] {
                        if self.is_instance(error,&self.text(ty)?.to_owned())? {return Err(self.throwable(error)?);}
                    }
                }
                Null
            }
            ("base/Preconditions" | "base/Verify",_) => return self.guava_check(m,args),
            ("base/Strings","padStart"|"padEnd")=>{
                let text=self.text(first()?)?.to_owned();
                let length=arg(args,1)?.int()?.max(0) as usize;
                let pad=arg(args,2)?.int()? as u16;
                let count=length.saturating_sub(text.encode_utf16().count());
                self.charge(count)?;
                if count==0 {first()?} else {
                    let character=char::from_u32(u32::from(pad)).unwrap_or(char::REPLACEMENT_CHARACTER);
                    let padding=character.to_string().repeat(count);
                    self.string(if m.name=="padStart"{padding+&text}else{text+&padding})?
                }
            }
            ("base/Strings","repeat")=>return self.strings(Member::new("java/lang/String","repeat","(I)Ljava/lang/String;"),first()?,&args[1..]),
            ("base/Strings","isNullOrEmpty") => (first()? == Null || self.text(first()?)?.is_empty()).into(),
            ("base/Strings","emptyToNull") => if first()? == Null || self.text(first()?)?.is_empty() { Null } else { first()? },
            ("base/Strings","nullToEmpty") => if first()? == Null { self.vm.heap.intern("")? } else { first()? },
            ("base/Ascii","toLowerCase" | "toUpperCase") => {
                let lower = m.name == "toLowerCase";
                if let Value::Int(c) = first()? {
                    let result = if lower && (65..=90).contains(&c) { c+32 }
                        else if !lower && (97..=122).contains(&c) { c-32 } else { c };
                    Value::Int(result)
                } else {
                    let text = self.text(first()?)?;
                    self.string(if lower { text.to_ascii_lowercase() } else { text.to_ascii_uppercase() })?
                }
            }
            ("base/Ascii","equalsIgnoreCase") => self.text(first()?)?.eq_ignore_ascii_case(self.text(arg(args,1)?)?).into(),
            ("base/Objects","equal") => self.java_equals(first()?,arg(args,1)?)?.into(),
            ("base/Objects","hashCode")=>Value::Int(self.array_hash(first()?,false,0)?),
            ("base/Objects" | "base/MoreObjects","firstNonNull") => {
                let v = if first()? == Null { arg(args,1)? } else { first()? };
                if v == Null { return Err(Fault::null()); }
                v
            }
            ("base/Joiner" | "base/Joiner$MapJoiner" | "base/Splitter" | "base/Splitter$MapSplitter",_) =>
                return self.guava_delimiter(m,this,args),
            ("base/Ticker","systemTicker") => self.new_object("com/google/common/base/Ticker")?,
            ("base/Ticker","read") => Value::Long(crate::java::monotonic_nanos()),
            ("base/Ticker","<init>") => Null,
            (_,_) if m.class == FACTORY => return self.thread_factory(m,this,args),
            (_,_) if kind.starts_with("collect/") => return self.guava_collections(m,this,args),
            (_,_) if kind.starts_with("cache/") => return self.guava_cache(m,this,args),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

pub(crate) fn case_format(from:&str,to:&str,input:&str)->String{
    if from==to||input.is_empty(){return input.to_owned();}
    let boundary=match from{"LOWER_HYPHEN"=>Some(b'-'),"LOWER_UNDERSCORE"|"UPPER_UNDERSCORE"=>Some(b'_'),_=>None};
    let separator=match to{"LOWER_HYPHEN"=>"-","LOWER_UNDERSCORE"|"UPPER_UNDERSCORE"=>"_",_=>""};
    let mut output=String::with_capacity(input.len());
    let mut start=0;
    let mut first=true;
    let mut append=|word:&str|{
        if !first{output.push_str(separator);}
        let capital=to=="UPPER_CAMEL"||to=="LOWER_CAMEL"&&!first;
        for (index,ch) in word.chars().enumerate(){
            output.push(if to=="UPPER_UNDERSCORE"||capital&&index==0{ch.to_ascii_uppercase()}else{ch.to_ascii_lowercase()});
        }
        first=false;
    };
    for (index,byte) in input.bytes().enumerate(){
        if boundary.map_or(index>0&&byte.is_ascii_uppercase(),|b|b==byte){
            append(&input[start..index]);
            start=index+usize::from(boundary.is_some());
        }
    }
    append(&input[start..]);
    output
}
