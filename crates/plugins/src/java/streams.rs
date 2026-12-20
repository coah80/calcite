use std::cmp::Ordering;

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};

pub(super) const STREAM: &str = "java/util/stream/Stream";
const INT: &str = "java/util/stream/IntStream";
const LONG: &str = "java/util/stream/LongStream";
const DOUBLE: &str = "java/util/stream/DoubleStream";
const COLLECTORS: &str = "java/util/stream/Collectors";
const COLLECTOR: &str = "java/util/stream/Collector";
const MAX_ELEMENTS: usize = 1 << 18;

pub(super) fn stream_type(name:&str)->bool{
    matches!(name,STREAM|INT|LONG|DOUBLE|"java/util/stream/BaseStream"|"java/util/stream/ReferencePipeline")
}

fn illegal(message: &str) -> Fault {
    Fault::new("java/lang/IllegalArgumentException", message)
}

fn consumed() -> Fault {
    Fault::new("java/lang/IllegalStateException", "stream has already been operated upon or closed")
}

fn element(stream: &str) -> &'static str {
    match stream {
        INT => "I",
        LONG => "J",
        DOUBLE => "D",
        _ => "Ljava/lang/Object;",
    }
}

struct Stage {
    method: String,
    input: String,
    output: String,
    argument: Value,
    remaining: usize,
    seen: Vec<Value>,
}

fn bounded_len(n: usize) -> Result<()> {
    if n > MAX_ELEMENTS { return Err(Fault::invalid("too many stream elements")); }
    Ok(())
}

impl Execution<'_> {
    fn split_values(&mut self, ty:&str, values:Vec<Value>, flags:i32) -> Result<Value> {
        let result = self.value_stream(ty, values)?;
        self.put(result,"cursor",Value::Int(0))?;
        self.put(result,"splitFlags",Value::Int(flags))?;
        Ok(result)
    }

    pub(super) fn spliterator(&mut self, m:Member<'_>, this:Value, args:&[Value])->Result<Option<Value>> {
        use Value::{Null,Int,Long};
        const SIZED:i32=0x40;
        const SUBSIZED:i32=0x4000;
        const ORDERED:i32=0x10;
        if m.class=="java/util/Spliterators$AbstractSpliterator"&&m.name=="<init>"{
            let flags=arg(args,1)?.int()?;
            self.put(this,"estimate",arg(args,0)?)?;
            self.put(this,"splitFlags",Int(if flags&SIZED!=0{flags|SUBSIZED}else{flags}))?;
            return Ok(Some(Null));
        }
        let ty=reference_type(m.result()).unwrap_or_default();
        if ty.starts_with("java/util/Spliterator") && m.name!="trySplit" {
            let mut flags=SIZED|SUBSIZED;
            let values=match m.name {
                "emptySpliterator" | "emptyIntSpliterator" | "emptyDoubleSpliterator" | "emptyLongSpliterator" => Vec::new(),
                "spliterator" | "spliteratorUnknownSize" if this==Null => {
                    let source=arg(args,0)?;
                    let items=self.iterable_items(source)?;
                    if m.class=="java/util/Spliterators" {flags|=args.last().copied().unwrap_or_default().int()?;}
                    else {flags|=ORDERED;}
                    if m.name=="spliteratorUnknownSize"{flags&=!(SIZED|SUBSIZED);}
                    if args.len()==4 || m.class=="java/util/Arrays" && args.len()==3 {
                        let start=arg(args,1)?.int()? as usize;
                        let end=arg(args,2)?.int()? as usize;
                        items.get(start..end).ok_or_else(|| Fault::new("java/lang/IndexOutOfBoundsException","spliterator range"))?.to_vec()
                    }else{items}
                }
                "spliterator" if m.class.starts_with("java/util/stream/") => {
                    flags|=ORDERED;
                    self.stream_values(this)?
                }
                "spliterator" if self.is_instance(this,"java/lang/Iterable")? => {
                    if self.is_instance(this,"java/util/List")?{flags|=ORDERED;}
                    if self.is_instance(this,"java/util/Set")?{flags|=1;}
                    self.iterable_items(this)?
                }
                _=>return Ok(None),
            };
            return self.split_values(ty,values,flags).map(Some);
        }
        if m.class=="java/util/Spliterators"&&m.name=="iterator"{
            let source=arg(args,0)?;
            let cursor=self.field(source,"cursor").int()?;
            let values=self.vm.heap.values(source)?;
            let items=values.get(cursor as usize..).ok_or_else(||illegal("invalid spliterator cursor"))?.to_vec();
            let end=values.len() as i32;
            self.put(source,"cursor",Int(end))?;
            return self.iterator_of(items).map(Some);
        }
        let flags=self.field(this,"splitFlags");
        if flags==Null{return Ok(None);}
        let flags=flags.int()?;
        let estimate=self.field(this,"estimate");
        if estimate!=Null{
            return Ok(Some(match m.name{
                "estimateSize"=>estimate,
                "getExactSizeIfKnown"=>if flags&SIZED!=0{estimate}else{Long(-1)},
                "characteristics"=>Int(flags),
                "hasCharacteristics"=>{let mask=arg(args,0)?.int()?;((flags&mask)==mask).into()}
                "trySplit"=>Null,
                "forEachRemaining"=>{
                    while self.virtual_call(this,"tryAdvance","(Ljava/util/function/Consumer;)Z",args)?.truth(){self.charge(1)?;}
                    Null
                }
                _=>return Ok(None)
            }));
        }
        let mut index=self.field(this,"cursor").int()? as usize;
        let len=self.vm.heap.values(this)?.len();
        let left=len.saturating_sub(index);
        let result=match m.name{
            "estimateSize"=>Long(left as i64),
            "getExactSizeIfKnown"=>Long(if flags&SIZED!=0{left as i64}else{-1}),
            "characteristics"=>Int(flags),
            "hasCharacteristics"=>{let mask=arg(args,0)?.int()?;((flags&mask)==mask).into()}
            "trySplit" if left<2=>Null,
            "trySplit"=>{
                let end=index+left/2;
                let part=self.vm.heap.values(this)?[index..end].to_vec();
                self.put(this,"cursor",Int(end as i32))?;
                self.split_values(ty,part,flags)?
            }
            "tryAdvance"|"forEachRemaining"=>{
                let consumer=arg(args,0)?;
                if consumer==Null{return Err(Fault::new("java/lang/NullPointerException","consumer"));}
                let desc=match m.arguments().next(){
                    Some("Ljava/util/function/IntConsumer;")=>"(I)V",
                    Some("Ljava/util/function/LongConsumer;")=>"(J)V",
                    Some("Ljava/util/function/DoubleConsumer;")=>"(D)V",
                    _=>"(Ljava/lang/Object;)V"
                };
                while index<len{
                    self.charge(2)?;
                    let value=self.vm.heap.values(this)?[index];
                    index+=1;
                    self.put(this,"cursor",Int(index as i32))?;
                    self.virtual_call(consumer,"accept",desc,&[value])?;
                    if m.name=="tryAdvance"{break;}
                }
                if m.name=="tryAdvance"{(left>0).into()}else{Null}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    pub(crate) fn value_stream(&mut self, ty: &str, items: Vec<Value>) -> Result<Value> {
        bounded_len(items.len())?;
        self.allocate(ty, Data::Values(items))
    }

    fn collected(&mut self,kind:&str,name:&str,data:Data)->Result<Value>{
        let immutable=name.starts_with("toImmutable");
        let ty=if immutable {format!("com/google/common/collect/Immutable{kind}")}
            else if name=="toConcurrentMap" {"java/util/concurrent/ConcurrentHashMap".into()}
            else { match kind { "Set"=>"java/util/LinkedHashSet", "List"=>"java/util/ArrayList", _=>"java/util/HashMap" }.into() };
        let collection=self.allocate(&ty,data)?;
        if immutable||name.starts_with("toUnmodifiable") {self.put(collection,"immutable",true.into())?;}
        Ok(collection)
    }

    fn custom_collect(&mut self, collector: Value, items: Vec<Value>) -> Result<Value> {
        let supplier=self.virtual_call(collector,"supplier","()Ljava/util/function/Supplier;",&[])?;
        let container=self.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?;
        let accumulator=self.virtual_call(collector,"accumulator","()Ljava/util/function/BiConsumer;",&[])?;
        for item in items{
            self.charge(1)?;
            self.virtual_call(accumulator,"accept","(Ljava/lang/Object;Ljava/lang/Object;)V",&[container,item])?;
        }
        let characteristics=self.virtual_call(collector,"characteristics","()Ljava/util/Set;",&[])?;
        for characteristic in self.iterable_items(characteristics)?{
            let name=self.virtual_call(characteristic,"name","()Ljava/lang/String;",&[])?;
            if self.text(name)?=="IDENTITY_FINISH"{return Ok(container);}
        }
        let finisher=self.virtual_call(collector,"finisher","()Ljava/util/function/Function;",&[])?;
        self.apply_fn(finisher,container)
    }

    fn collect_values(&mut self, collector: Value, items: Vec<Value>,depth:usize) -> Result<Value> {
        if depth>=64{return Err(Fault::invalid("collector chain too long"));}
        if self.vm.heap.class(collector)?!=COLLECTOR{return self.custom_collect(collector,items);}
        let args = self.vm.heap.values(self.field(collector, "parameters"))?.to_vec();
        let name = self.text(collector)?.to_owned();
        match name.as_str() {
            "of"=>{
                let sink=self.virtual_call(arg(&args,0)?,"get","()Ljava/lang/Object;",&[])?;
                let accept=arg(&args,1)?;
                for item in items{
                    self.virtual_call(accept,"accept","(Ljava/lang/Object;Ljava/lang/Object;)V",&[sink,item])?;
                }
                if args.len()==5{self.apply_fn(arg(&args,3)?,sink)}else{Ok(sink)}
            }
            "collectingAndThen"=>{
                let collected=self.collect_values(arg(&args,0)?,items,depth+1)?;
                self.apply_fn(arg(&args,1)?,collected)
            }
            "mapping"|"filtering"=>{
                let action=arg(&args,0)?;
                let mut output=Vec::new();
                for item in items {
                    if name=="mapping"{output.push(self.apply_fn(action,item)?);}
                    else if self.virtual_call(action,"test","(Ljava/lang/Object;)Z",&[item])?.truth(){output.push(item);}
                }
                self.collect_values(arg(&args,1)?,output,depth+1)
            }
            "toList" | "toUnmodifiableList" | "toImmutableList" => self.collected("List",&name,Data::Values(items)),
            "toCollection" => {
                let collection = self.virtual_call(arg(&args, 0)?, "get", "()Ljava/lang/Object;", &[])?;
                for v in items { self.virtual_call(collection, "add", "(Ljava/lang/Object;)Z", &[v])?; }
                Ok(collection)
            }
            "toSet" | "toUnmodifiableSet" | "toImmutableSet" => {
                let mut unique = Vec::new();
                for item in items {
                    self.charge(unique.len())?;
                    if !unique.iter().any(|&v| self.equal(v, item)) { unique.push(item); }
                }
                self.collected("Set",&name,Data::Values(unique))
            }
            "joining" => {
                let part = |i| -> Result<String> {
                    args.get(i).map(|&v| self.text(v).map(str::to_owned)).unwrap_or(Ok(String::new()))
                };
                let (sep, mut text, suffix) = (part(0)?, part(1)?, part(2)?);
                for (i, item) in items.into_iter().enumerate() {
                    if i > 0 { text.push_str(&sep); }
                    text.push_str(&self.describe(item, "")?);
                    if text.len() > 4 << 20 { return Err(Fault::invalid("joined string too large")); }
                }
                text.push_str(&suffix);
                self.string(text)
            }
            "toMap" | "toConcurrentMap" | "toUnmodifiableMap" | "toImmutableMap" | "toImmutableEnumMap" => {
                let map = if let Some(&factory) = args.get(3) {
                    self.virtual_call(factory, "get", "()Ljava/lang/Object;", &[])?
                } else {
                    self.collected("Map",&name,Data::Map(Vec::new()))?
                };
                for item in items {
                    let key = self.apply_fn(arg(&args, 0)?, item)?;
                    let value = self.apply_fn(arg(&args, 1)?, item)?;
                    if value == Value::Null { return Err(Fault::null()); }
                    let old = self.map_put(map, key, value)?;
                    if old != Value::Null {
                        let merge = args.get(2).ok_or_else(|| Fault::new("java/lang/IllegalStateException", "duplicate key"))?;
                        let merged = self.virtual_call(*merge, "apply",
                            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[old, value])?;
                        self.map_put(map, key, merged)?;
                    }
                }
                Ok(map)
            }
            "groupingBy" | "groupingByConcurrent" | "partitioningBy"=>{
                let partition=name=="partitioningBy";
                let map=if args.len()==3{
                    self.virtual_call(arg(&args,1)?,"get","()Ljava/lang/Object;",&[])?
                }else if name=="groupingByConcurrent"{
                    self.allocate("java/util/concurrent/ConcurrentHashMap",Data::Map(Vec::new()))?
                }else{self.collected("Map",&name,Data::Map(Vec::new()))?};
                if partition{
                    for flag in [false,true]{
                        let key=self.boxed("java/lang/Boolean",flag.into())?;
                        let group=self.list(Vec::new())?;
                        self.map_put(map,key,group)?;
                    }
                }
                let classifier=arg(&args,0)?;
                for item in items{
                    let key=if partition{
                        let test=self.virtual_call(classifier,"test","(Ljava/lang/Object;)Z",&[item])?;
                        self.boxed("java/lang/Boolean",test)?
                    }else{self.apply_fn(classifier,item)?};
                    if key==Value::Null{return Err(Fault::null());}
                    let group=if let Some(i)=self.collection_index(map,key)?{
                        self.pairs(map)?[i].1
                    }else{
                        let group=self.list(Vec::new())?;
                        self.map_put(map,key,group)?;
                        group
                    };
                    self.add_element(group,item,false)?;
                }
                if args.len()>1{
                    let downstream=arg(&args,args.len()-1)?;
                    for (key,group) in self.map_items(map)?{
                        let items=self.vm.heap.values(group)?.to_vec();
                        let value=self.collect_values(downstream,items,depth+1)?;
                        self.map_put(map,key,value)?;
                    }
                }
                Ok(map)
            }
            "counting" => self.boxed("java/lang/Long", Value::Long(items.len() as i64)),
            _ => Err(Fault::invalid(format!("unsupported collector {name}"))),
        }
    }

    fn stream_stages(&mut self, mut stream: Value) -> Result<(Vec<Value>, Vec<Stage>, Value)> {
        let mut stages = Vec::new();
        if self.field(stream, "used").truth() { return Err(consumed()); }
        self.put(stream, "used", true.into())?;
        loop {
            let source = self.field(stream, "source");
            if source == Value::Null { break; }
            let argument = self.field(stream, "arg");
            let remaining = if let Value::Long(n) = argument { n as usize } else { usize::MAX };
            stages.push(Stage {
                method: self.text(stream)?.to_owned(),
                input: element(self.vm.heap.class(source)?).into(),
                output: element(self.vm.heap.class(stream)?).into(),
                argument,
                remaining,
                seen: Vec::new(),
            });
            if stages.len() > 512 { return Err(Fault::invalid("stream pipeline too deep")); }
            stream = source;
        }
        stages.reverse();
        let values = self.vm.heap.values(stream)?.to_vec();
        Ok((values, stages,self.field(stream,"generator")))
    }

    fn stream_sink(&mut self, output: &str) -> Result<Value> {
        let consumer = match output {
            "I" => "java/util/function/IntConsumer",
            "J" => "java/util/function/LongConsumer",
            "D" => "java/util/function/DoubleConsumer",
            _ => "java/util/function/Consumer",
        };
        let sink = self.allocate(consumer, Data::Values(Vec::new()))?;
        self.put(sink, "streamSink", true.into())?;
        Ok(sink)
    }

    fn stream_items(&mut self, stream: Value, mut visit: impl FnMut(&mut Self, Value) -> Result<bool>) -> Result<()> {
        let (items, mut stages,mut generator) = self.stream_stages(stream)?;
        if stages.iter().any(|stage| stage.method == "limit" && stage.remaining == 0) { return Ok(()); }
        let mut pending = items.into_iter().rev().map(|v| (0, v)).collect::<Vec<_>>();
        'items: loop {
            let (start,mut v)=if let Some(pair)=pending.pop(){pair}
                else if generator!=Value::Null{(0,self.virtual_call(generator,"get","()Ljava/lang/Object;",&[])?)}
                else{break};
            self.charge(1)?;
            for (i, stage) in stages.iter_mut().enumerate().skip(start) {
                let arg = stage.argument;
                let input = &stage.input;
                let output = &stage.output;
                match stage.method.as_str() {
                    "filter" => {
                        let keep = self.virtual_call(arg, "test", &format!("({input})Z"), &[v])?;
                        if !keep.truth() { continue 'items; }
                    }
                    "skip" if stage.remaining > 0 => { stage.remaining -= 1; continue 'items; }
                    "skip" => (),
                    "limit" => {
                        if stage.remaining == 0 { break 'items; }
                        stage.remaining -= 1;
                        if stage.remaining == 0 { pending.clear(); generator=Value::Null; }
                    }
                    "takeWhile" | "dropWhile" if stage.remaining != 0 => {
                        let keep = self.virtual_call(arg, "test", &format!("({input})Z"), &[v])?.truth();
                        if stage.method == "takeWhile" {
                            if !keep { break 'items; }
                        } else if keep { continue 'items; } else { stage.remaining = 0; }
                    }
                    "dropWhile" => (),
                    "peek" => { self.virtual_call(arg, "accept", &format!("({input})V"), &[v])?; }
                    "distinct" => {
                        self.charge(stage.seen.len())?;
                        if stage.seen.iter().any(|&seen| self.equal(seen, v)) { continue 'items; }
                        stage.seen.push(v);
                    }
                    "boxed" => v = self.adapt(v, "Ljava/lang/Object;")?,
                    "mapMulti" | "mapMultiToInt" | "mapMultiToLong" | "mapMultiToDouble" => {
                        let sink = self.stream_sink(output)?;
                        let descriptor = match input.as_str() {
                            "I" => "(ILjava/util/function/IntConsumer;)V",
                            "J" => "(JLjava/util/function/LongConsumer;)V",
                            "D" => "(DLjava/util/function/DoubleConsumer;)V",
                            _ => "(Ljava/lang/Object;Ljava/lang/Object;)V",
                        };
                        self.virtual_call(arg, "accept", descriptor, &[v, sink])?;
                        let values = std::mem::take(self.vm.heap.values_mut(sink)?);
                        bounded_len(pending.len() + values.len())?;
                        pending.extend(values.into_iter().rev().map(|v| (i + 1, v)));
                        continue 'items;
                    }
                    "flatMap"|"flatMapToLong"|"flatMapToInt"|"flatMapToDouble" => {
                        let nested = self.virtual_call(arg, "apply", &format!("({input})Ljava/lang/Object;"), &[v])?;
                        if nested != Value::Null {
                            let values = self.virtual_call(nested, "toList", "()Ljava/util/List;", &[])?;
                            let values = self.vm.heap.values(values)?;
                            bounded_len(pending.len() + values.len())?;
                            pending.extend(values.iter().rev().map(|&v| (i + 1, v)));
                        }
                        continue 'items;
                    }
                    _ => {
                        let name = match output.as_str() {
                            "I" => "applyAsInt",
                            "J" => "applyAsLong",
                            "D" => "applyAsDouble",
                            _ => "apply",
                        };
                        v = self.virtual_call(arg, name, &format!("({input}){output}"), &[v])?;
                    }
                }
            }
            if !visit(self, v)? { break; }
        }
        Ok(())
    }

    pub(super) fn concat_streams(&mut self,output:&str,streams:&[Value])->Result<Value>{
        let mut values=Vec::new();
        for &stream in streams{
            let next=self.stream_values(stream)?;
            bounded_len(values.len()+next.len())?;
            values.extend(next);
        }
        self.value_stream(output,values)
    }

    fn stream_values(&mut self, stream: Value) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        self.stream_items(stream, |_, v| {
            items.push(v);
            bounded_len(items.len())?;
            Ok(true)
        })?;
        Ok(items)
    }

    fn visit_directory(&mut self,stream:Value,op:Value,task:Value)->Result<Value>{
        use Value::{Int,Null};
        let cursor=self.field(stream,"cursor");
        let mut index=if let Int(position)=cursor{
            if self.field(stream,"worker")!=task||self.field(stream,"visitor")!=op{return Err(consumed());}
            position as usize
        }else{
            if self.field(stream,"used").truth(){return Err(consumed());}
            self.put(stream,"used",true.into())?;
            0
        };
        self.put(stream,"cursor",Null)?;
        self.put(stream,"worker",Null)?;
        self.put(stream,"visitor",Null)?;
        let end=std::time::Instant::now()+std::time::Duration::from_millis(32);
        let mut source=stream;
        let mut predicates=Vec::new();
        while self.field(source,"source")!=Null{
            if predicates.len()>=512{return Err(Fault::invalid("stream pipeline too deep"));}
            predicates.push(self.field(source,"arg"));
            source=self.field(source,"source");
        }
        while let Some(item)=self.vm.heap.values(source)?.get(index).copied(){
            self.charge(1)?;
            let result=predicates.iter().rev().try_fold(true,|keep,&predicate|{
                Ok(keep&&self.virtual_call(predicate,"test","(Ljava/lang/Object;)Z",&[item])?.truth())
            }).and_then(|keep|if keep{self.virtual_call(op,"accept","(Ljava/lang/Object;)V",&[item])}else{Ok(Null)});
            if self.suspended.is_none(){
                result?;
                index+=1;
                if index==self.vm.heap.values(source)?.len()||std::time::Instant::now()<end{continue;}
            }
            self.put(stream,"worker",task)?;
            self.put(stream,"visitor",op)?;
            self.put(stream,"cursor",Int(index as i32))?;
            if self.suspended.is_some(){return Err(Fault::invalid("directory visit suspended"));}
            return Err(self.yield_worker());
        }
        Ok(Null)
    }

    pub(super) fn streams(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let first = || arg(args, 0);
        let output = reference_type(m.result()).unwrap_or_default();
        let elem = element(m.class);
        let result = match (m.class, m.name) {
            (COLLECTOR,"of") | (COLLECTORS, "groupingBy"|"groupingByConcurrent"|"partitioningBy"|"collectingAndThen" | "mapping" | "filtering" | "toList" | "toSet" | "toCollection" | "joining" | "toMap" | "toUnmodifiableList" |
                "toUnmodifiableSet" | "toUnmodifiableMap" | "toConcurrentMap" | "counting" | "toImmutableList" | "toImmutableMap" |
                "toImmutableEnumMap" | "toImmutableSet") => {
                let obj = self.allocate(COLLECTOR, Data::Text(m.name.into()))?;
                let params = self.list(args.to_vec())?;
                self.put(obj, "parameters", params)?;
                obj
            }
            (STREAM|INT|LONG|DOUBLE,"builder")=>self.allocate(output,Data::Values(Vec::new()))?,
            (ty,"accept"|"add"|"build") if ty.ends_with("$Builder")=>{
                if self.field(this,"used").truth(){return Err(consumed());}
                if m.name=="build"{
                    self.put(this,"used",true.into())?;
                    let values=std::mem::take(self.vm.heap.values_mut(this)?);
                    self.value_stream(output,values)?
                }else{
                    self.add_element(this,first()?,false)?;
                    if m.name=="accept"{Null}else{this}
                }
            }
            ("java/util/stream/StreamSupport","stream"|"intStream"|"longStream"|"doubleStream")=>{
                let source=if m.descriptor.starts_with("(Ljava/util/function/Supplier;"){
                    self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?
                }else{first()?};
                let sink=self.stream_sink(element(output))?;
                let desc=format!("(L{};)Z",self.vm.heap.class(sink)?);
                while self.virtual_call(source,"tryAdvance",&desc,&[sink])?.truth(){self.charge(2)?;}
                let items=std::mem::take(self.vm.heap.values_mut(sink)?);
                self.value_stream(output,items)?
            }
            ("java/util/Arrays", "stream") => {
                let array = self.vm.heap.values(first()?)?;
                let slice = if args.len() == 3 {
                    array.get(args[1].int()? as usize..args[2].int()? as usize).ok_or_else(|| illegal("array range"))?
                } else { &array };
                self.value_stream(output, slice.to_vec())?
            }
            ("java/lang/String" | "java/lang/CharSequence", "chars" | "codePoints" | "lines") => {
                let text = self.text(this)?;
                let items = match m.name {
                    "chars" => text.encode_utf16().map(|v| Int(i32::from(v))).collect(),
                    "codePoints" => text.chars().map(|v| Int(v as i32)).collect(),
                    _ => text.to_owned().lines().map(|line| self.string(line)).collect::<Result<_>>()?,
                };
                self.value_stream(output, items)?
            }
            (_, "stream" | "parallelStream") if output == STREAM => {
                let obj = self.object(this)?;
                let list = if obj.class.starts_with("java/util/Optional") {
                    let v = self.field(this, "value");
                    if v == Null { Vec::new() } else { vec![v] }
                } else { self.iterable_items(this)? };
                self.value_stream(STREAM, list)?
            }
            (INT | LONG, "range" | "rangeClosed") => {
                let start = first()?.number()? as i64;
                let end = arg(args, 1)?.number()? as i64;
                let count = (i128::from(end) - i128::from(start) + i128::from(m.name == "rangeClosed")).max(0);
                if count > MAX_ELEMENTS as i128 { return Err(illegal("range too large")); }
                let items = (0..count as i64).map(|i| if m.class == INT { Int((start + i) as i32) } else { Long(start + i) }).collect();
                self.value_stream(output, items)?
            }
            (STREAM,"generate")=>{
                let supplier=first()?;
                if supplier==Null{return Err(Fault::null());}
                let stream=self.value_stream(STREAM,Vec::new())?;
                self.put(stream,"generator",supplier)?;
                stream
            }
            (STREAM|INT|LONG|DOUBLE,"concat")=>self.concat_streams(output,args)?,
            (STREAM | INT | LONG | DOUBLE, "of" | "ofNullable" | "empty") => {
                let items = if m.descriptor.starts_with("([") { self.vm.heap.values(first()?)?.to_vec() }
                    else if m.name == "ofNullable" && first()? == Null { Vec::new() }
                    else { args.to_vec() };
                self.value_stream(output, items)?
            }
            (_, "onClose")=>{
                if self.field(this,"used").truth(){return Err(consumed());}
                let handler=first()?;
                if handler==Null{return Err(Fault::null());}
                let mut hooks=self.field(this,"closeHandlers");
                if hooks==Null{
                    hooks=self.list(Vec::new())?;
                    self.put(this,"closeHandlers",hooks)?;
                }
                self.add_element(hooks,handler,false)?;
                this
            }
            (_, "close") => {
                self.put(this,"used",true.into())?;
                let hooks=self.field(this,"closeHandlers");
                if hooks!=Null{
                    let mut failure=None;
                    for handler in std::mem::take(self.vm.heap.values_mut(hooks)?){
                        if let Err(e)=self.virtual_call(handler,"run","()V",&[]){failure.get_or_insert(e);}
                    }
                    if let Some(error)=failure{return Err(error);}
                }
                Null
            }
            (_, "isParallel") => false.into(),
            (_, "parallel" | "sequential" | "unordered") => this,
            (_, "map" | "mapToObj" | "mapToInt" | "mapToLong" | "mapToDouble" | "filter" | "limit" | "skip"
                | "mapMulti" | "mapMultiToInt" | "mapMultiToLong" | "mapMultiToDouble"
                | "boxed" | "flatMap" | "flatMapToLong" | "flatMapToInt" | "flatMapToDouble" | "peek" | "distinct" | "takeWhile" | "dropWhile") => {
                if self.field(this, "used").truth() { return Err(consumed()); }
                let arg = args.first().copied().unwrap_or_default();
                if arg == Null && !args.is_empty() { return Err(Fault::null()); }
                if matches!(arg, Long(n) if n < 0) { return Err(illegal("negative stream count")); }
                self.put(this, "used", true.into())?;
                let stage = self.allocate(output, Data::Text(m.name.into()))?;
                self.put(stage, "source", this)?;
                if m.name=="filter"&&self.field(this,"directory").truth(){self.put(stage,"directory",true.into())?;}
                self.put(stage,"closeHandlers",self.field(this,"closeHandlers"))?;
                self.put(stage, "arg", arg)?;
                stage
            }
            (_, "sorted") => {
                let mut items = self.stream_values(this)?;
                self.sort_values(&mut items, args.first().copied().unwrap_or_default())?;
                self.value_stream(output, items)?
            }
            (_, "toList") => { let values = self.stream_values(this)?; self.list(values)? }
            (_, "count") => Long(self.stream_values(this)?.len() as i64),
            (_, "toArray") => {
                let values = self.stream_values(this)?;
                self.typed_array(m,args,values,true)?
            }
            (_, "iterator") => {
                let values = self.stream_values(this)?;
                let class=match elem{
                    "I"=>"java/util/PrimitiveIterator$OfInt",
                    "J"=>"java/util/PrimitiveIterator$OfLong",
                    "D"=>"java/util/PrimitiveIterator$OfDouble",
                    _=>"java/util/Iterator",
                };
                self.cursor(class,values)?
            }
            (_, "collect") if args.len()==3=>{
                let output=self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?;
                let update=arg(args,1)?;
                let descriptor=format!("(Ljava/lang/Object;{elem})V");
                self.stream_items(this,|vm,item|{
                    vm.virtual_call(update,"accept",&descriptor,&[output,item])?;
                    Ok(true)
                })?;
                output
            }
            (_, "collect") if args.len() == 1 => {
                let values = self.stream_values(this)?;
                self.collect_values(first()?, values,0)?
            }
            (STREAM, "forEach" | "forEachOrdered") if self.field(this,"directory").truth()&&let Some(task)=self.active_worker()=>self.visit_directory(this,first()?,task)?,
            (_, "forEach" | "forEachOrdered") => {
                let op = first()?;
                self.stream_items(this, |vm, item| {
                    vm.virtual_call(op, "accept", &format!("({elem})V"), &[item])?;
                    Ok(true)
                })?;
                Null
            }
            (_,"reduce")=>{
                let mut combined=if args.len()==1{None}else{Some(first()?)};
                let op=arg(args,usize::from(args.len()>1))?;
                let desc=format!("({elem}{elem}){elem}");
                let method=match elem{"I"=>"applyAsInt","J"=>"applyAsLong","D"=>"applyAsDouble",_=>"apply"};
                self.stream_items(this,|vm,item|{
                    combined=Some(match combined{
                        Some(previous)=>vm.virtual_call(op,method,&desc,&[previous,item])?,
                        None=>item,
                    });
                    Ok(true)
                })?;
                if args.len()==1{
                    if combined==Some(Null){return Err(Fault::null());}
                    self.boxed(output,combined.unwrap_or_default())?
                }else{combined.unwrap_or_default()}
            }
            (_, "findFirst" | "findAny" | "min" | "max") => {
                let mut found = None;
                let cmp = args.first().copied().unwrap_or_default();
                self.stream_items(this, |vm, item| {
                    if let Some(previous) = found {
                        if vm.order(cmp, item, previous)? == if m.name == "max" { Ordering::Greater } else { Ordering::Less } {
                            found = Some(item);
                        }
                    } else { found = Some(item); }
                    Ok(!m.name.starts_with("find"))
                })?;
                if found == Some(Null) { return Err(Fault::null()); }
                self.boxed(output, found.unwrap_or_default())?
            }
            (INT|LONG|DOUBLE,"summaryStatistics")=>{
                let stats=self.new_object(output)?;
                let update=if m.class==DOUBLE {Self::double_statistics} else {Self::integral_statistics};
                update(self,Member::new(output,"<init>","()V"),stats,&[])?;
                let descriptor=format!("({elem})V");
                let accept=Member::new(output,"accept",&descriptor);
                self.stream_items(this,|vm,item|{
                    update(vm,accept,stats,&[item])?;
                    Ok(true)
                })?;
                stats
            }
            (INT|LONG|DOUBLE,"average")=>{
                let mut count=0_u64;
                let mut total=0_i64;
                let (mut sum,mut correction,mut simple)=(0.0,0.0,0.0);
                self.stream_items(this,|_,item|{
                    count+=1;
                    match item{
                        Int(n)=>total=total.wrapping_add(i64::from(n)),
                        Long(n)=>total=total.wrapping_add(n),
                        Value::Double(n)=>{
                            simple+=n;
                            let adjusted=n-correction;
                            let next=sum+adjusted;
                            correction=(next-sum)-adjusted;
                            sum=next;
                        }
                        _=>return Err(Fault::missing(&m)),
                    }
                    Ok(true)
                })?;
                let sum=if m.class!=DOUBLE{total as f64}else if (sum-correction).is_nan()&&simple.is_infinite(){simple}else{sum-correction};
                self.boxed(output,if count==0{Null}else{Value::Double(sum/count as f64)})?
            }
            (_, "sum") => {
                let mut sum = Value::zero(m.result());
                self.stream_items(this, |_, item| {
                    sum = match sum {
                        Int(n) => Int(n.wrapping_add(item.int()?)),
                        Long(n) => Long(n.wrapping_add(item.long()?)),
                        Value::Double(n) => Value::Double(n + item.double()?),
                        _ => return Err(Fault::missing(&m)),
                    };
                    Ok(true)
                })?;
                sum
            }
            (_, "anyMatch" | "noneMatch" | "allMatch") => {
                let mut result = m.name != "anyMatch";
                let op = first()?;
                self.stream_items(this, |vm, item| {
                    let matched = vm.virtual_call(op, "test", &format!("({elem})Z"), &[item])?.truth();
                    let stop = matched != (m.name == "allMatch");
                    if stop { result = !result; }
                    Ok(!stop)
                })?;
                result.into()
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::{Handle, test_plugins};
    use ristretto_classfile::ReferenceKind;
    use Value::{Int, Long, Double, Null};

    fn for_each(vm: &mut Execution<'_>, class: &str, kind: &str) -> Result<Value> {
        let target = Handle {
            method: Some(("accept".into(), "(Ljava/lang/Object;Ljava/lang/Object;)V".into())),
            kind: ReferenceKind::InvokeInterface,
            class: class.into(),
            name: "forEach".into(),
            descriptor: format!("(Ljava/util/function/{kind};)V"),
        };
        vm.allocate("java/util/function/BiConsumer", Data::Lambda(target.into(), Vec::new()))
    }

    fn expand(vm: &mut Execution<'_>, values: Vec<Vec<Value>>) -> Result<Value> {
        let inputs = values.into_iter().map(|v|vm.value_stream(STREAM, v)).collect::<Result<_>>()?;
        let source = vm.value_stream(STREAM, inputs)?;
        let mapper = for_each(vm, STREAM, "Consumer")?;
        vm.virtual_call(source, "mapMulti", "(Ljava/util/function/BiConsumer;)Ljava/util/stream/Stream;", &[mapper])
    }

    #[test]
    fn map_multi_preserves_order_duplicates_and_nulls() -> Result<()> {
        let mut plugins = test_plugins();
        let mut vm = Execution::new(&mut plugins, None, 0);
        let a = vm.string("a")?;
        let b = vm.string("b")?;
        let stream = expand(&mut vm, vec![vec![], vec![a], vec![b, Null, b, a]])?;
        assert_eq!(vm.stream_values(stream)?, [a, b, Null, b, a]);
        assert_eq!(vm.stream_values(stream).unwrap_err().class, "java/lang/IllegalStateException");
        Ok(())
    }

    #[test]
    fn map_multi_uses_primitive_consumers() -> Result<()> {
        let mut plugins = test_plugins();
        let mut vm = Execution::new(&mut plugins, None, 0);
        for (ty, kind, value) in [(INT, "Int", Int(-8)), (LONG, "Long", Long(i64::MAX)), (DOUBLE, "Double", Double(0.25))] {
            let inner = vm.value_stream(ty, vec![value, value])?;
            let stream = vm.value_stream(STREAM, vec![inner])?;
            let mapper = for_each(&mut vm, ty, &format!("{kind}Consumer"))?;
            let output = vm.virtual_call(stream, &format!("mapMultiTo{kind}"), &format!("(Ljava/util/function/BiConsumer;)L{ty};"), &[mapper])?;
            assert_eq!(vm.stream_values(output)?, [value, value]);
        }
        Ok(())
    }

    #[test]
    fn map_multi_short_circuits_and_propagates_mapper_exceptions() -> Result<()> {
        let mut plugins = test_plugins();
        let mut vm = Execution::new(&mut plugins, None, 0);
        let word = vm.string("first")?;
        let predicate = Handle {
            method: Some(("test".into(), "(Ljava/lang/Object;)Z".into())),
            class: "java/util/Objects".into(),
            name: "nonNull".into(),
            descriptor: "(Ljava/lang/Object;)Z".into(),
            kind: ReferenceKind::InvokeStatic,
        };
        let predicate = vm.allocate("java/util/function/Predicate", Data::Lambda(predicate.into(), Vec::new()))?;
        for limit in [0, 1, 2] {
            let first = vm.value_stream(STREAM, vec![Null, word, word])?;
            let stream = vm.value_stream(STREAM, vec![first, first])?;
            let mapper = for_each(&mut vm, STREAM, "Consumer")?;
            let mapped = vm.virtual_call(stream, "mapMulti", "(Ljava/util/function/BiConsumer;)Ljava/util/stream/Stream;", &[mapper])?;
            let filtered = vm.virtual_call(mapped, "filter", "(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;", &[predicate])?;
            let limited = vm.virtual_call(filtered, "limit", "(J)Ljava/util/stream/Stream;", &[Long(limit)])?;
            let found = vm.virtual_call(limited, "findFirst", "()Ljava/util/Optional;", &[])?;
            assert_eq!(vm.field(found, "value"), if limit == 0 { Null } else { word });
            assert_eq!(vm.field(first, "used").truth(), limit != 0);
        }
        let inner = vm.value_stream(STREAM, vec![])?;
        let stream = vm.value_stream(STREAM, vec![inner, inner])?;
        let mapper = for_each(&mut vm, STREAM, "Consumer")?;
        let desc = "(Ljava/util/function/BiConsumer;)Ljava/util/stream/Stream;";
        assert_eq!(vm.virtual_call(stream, "mapMulti", desc, &[Null]).unwrap_err().class, "java/lang/NullPointerException");
        let mapped = vm.virtual_call(stream, "mapMulti", desc, &[mapper])?;
        assert_eq!(vm.stream_values(mapped).unwrap_err().class, "java/lang/IllegalStateException");
        Ok(())
    }
}
