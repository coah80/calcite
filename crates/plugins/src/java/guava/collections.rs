use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};
use super::{arg,multimap,table};

const LIST: &str = "java/util/List";
const SET: &str = "java/util/Set";
const MAP: &str = "java/util/Map";
const IMMUTABLE: &str = "com/google/common/collect/ImmutableCollection";

fn delegate(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "Queues"|"EvictingQueue"|"MinMaxPriorityQueue"=>"java/util/Queue",
        "ForwardingCollection"|"ImmutableCollection" => "java/util/Collection",
        "ForwardingList"|"ImmutableList" | "Lists" => LIST,
        "ForwardingSet"|"ImmutableSet" | "ImmutableSortedSet" | "Sets" | "Sets$SetView" => SET,
        "ForwardingMap"|"ForwardingConcurrentMap"|"ImmutableMap" | "ImmutableSortedMap" | "ImmutableBiMap" | "BiMap" | "HashBiMap" | "Maps" | "ClassToInstanceMap" | "ImmutableClassToInstanceMap" | "MutableClassToInstanceMap" => MAP,
        _ => return None,
    })
}

pub(super) fn supported(kind: &str) -> bool {
    let kind = kind.strip_suffix("$Builder").unwrap_or(kind);
    delegate(kind).is_some()
        || table::supported(kind)
        || multimap::supported(kind)
        || matches!(
            kind,
            "Streams"
                | "Iterables"
                | "Iterators"
                | "Collections2"
                | "UnmodifiableIterator"
                | "AbstractIterator"
                | "MapMaker"
                | "Table$Cell"
                | "ComparisonChain"
                | "Ordering"
        )
}

pub(super) fn assignable(kind: &str, target: &str) -> bool {
    if kind == "Ordering" && target == "java/util/Comparator" {
        return true;
    }
    if table::supported(kind)&&target=="com/google/common/collect/Table"{return true;}
    if let Some(ty) = delegate(kind) {
        if kind.ends_with('s') { return false; }
        return target == ty || match target {
            IMMUTABLE => kind.starts_with("Immutable") && matches!(ty, LIST | SET),
            "java/lang/Iterable" | "java/util/Collection" => matches!(ty, LIST | SET | "java/util/Queue"),
            "java/util/NavigableMap" | "java/util/SortedMap" => kind == "ImmutableSortedMap",
            "java/util/NavigableSet" | "java/util/SortedSet" => kind == "ImmutableSortedSet",
            "com/google/common/collect/ClassToInstanceMap"=>kind.ends_with("ClassToInstanceMap"),
            "com/google/common/collect/BiMap" => kind.ends_with("BiMap"),
            "com/google/common/collect/ImmutableMap" => ty == MAP && kind.starts_with("Immutable"),
            _ => false,
        };
    }
    if matches!(kind,"UnmodifiableIterator"|"AbstractIterator") && target == "java/util/Iterator" { return true; }
    multimap::assignable(kind,target)
}

impl Execution<'_> {
    pub(super) fn guava_copy(&mut self,class:&str,value:Value,immutable:bool) -> Result<Value> {
        let data = self.object(value)?.data.clone();
        let copy = self.allocate(class,data)?;
        if let Some(cmp)=self.object(value)?.get("comparator"){self.put(copy,"comparator",cmp)?;}
        if immutable { self.put(copy,"immutable",true.into())?; }
        Ok(copy)
    }

    fn wrap_ordering(&mut self, delegate: Value) -> Result<Value> {
        let ordering = self.new_object(super::ORDERING)?;
        self.put(ordering, "delegate", delegate)?;
        Ok(ordering)
    }

    fn guava_insert(&mut self, target:Value, ty:&str, key:Value, value:Value) -> Result<()> {
        if key == Value::Null || (ty == MAP && value == Value::Null) { return Err(Fault::null()); }
        match ty {
            MAP => { self.map_put(target,key,value)?; }
            _=>{self.add_element(target,key,ty==SET)?;}
        }
        Ok(())
    }

    pub(in crate::java) fn guava_iterator(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>> {
        use Value::{Int,Null};
        let state="iteratorState";
        let value=match m.name {
            "<init>"=>{self.put(this,state,Int(0))?;Null}
            "endOfData"=>{self.put(this,state,Int(2))?;Null}
            "hasNext"|"peek"|"next"=>{
                match self.field(this,state).int()? {
                    0=>{
                        self.put(this,state,Int(3))?;
                        let next=self.virtual_call(this,"computeNext","()Ljava/lang/Object;",&[])?;
                        if self.field(this,state)!=Int(2){
                            self.put(this,state,Int(1))?;
                            self.put(this,"next",next)?;
                        }
                    }
                    3=>return Err(Fault::new("java/lang/IllegalStateException","iterator failed")),
                    _=>{}
                }
                let ready=self.field(this,state)==Int(1);
                if m.name=="hasNext" {ready.into()}
                else if ready {
                    let value=self.field(this,"next");
                    if m.name=="next" {
                        self.put(this,state,Int(0))?;
                        self.put(this,"next",Null)?;
                    }
                    value
                } else{return Err(Fault::new("java/util/NoSuchElementException","iterator exhausted"));}
            }
            "remove"=>return Err(Fault::new("java/lang/UnsupportedOperationException","unmodifiable iterator")),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(in crate::java) fn unmodifiable_iterator(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.name=="remove"{return Err(Fault::new("java/lang/UnsupportedOperationException","read-only iterator"));}
        let iter=self.field(this,"delegate");
        self.invoke(Member::new("java/util/Iterator",m.name,m.descriptor),Some(iter),args,false).map(Some)
    }

    fn guava_iterables(&mut self,m:Member<'_>,args:&[Value]) -> Result<Option<Value>> {
        use Value::Int;
        let first = arg(args,0)?;
        match m.name {
            "forArray"|"singletonIterator"|"unmodifiableIterator"=>{
                let wrapper=self.new_object("com/google/common/collect/UnmodifiableIterator")?;
                let delegate=match m.name{
                    "forArray"=>{
                        let array=self.vm.heap.values(first)?;
                        let range=if args.len()==1{0..array.len()}else{
                            let start=arg(args,1)?.int()? as usize;
                            start..start.saturating_add(arg(args,2)?.int()? as usize)
                        };
                        let items=array.get(range).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","iterator range"))?.to_vec();
                        let index=args.get(3).copied().unwrap_or(Int(0));
                        if index.int()? as usize>items.len(){return Err(Fault::new("java/lang/IndexOutOfBoundsException","iterator index"));}
                        let iter=self.iterator_of(items)?;
                        self.put(iter,"cursor",index)?;
                        iter
                    }
                    "singletonIterator"=>self.iterator_of(vec![first])?,
                    _=>first
                };
                self.put(wrapper,"delegate",delegate)?;
                return Ok(Some(wrapper));
            }
            "getNext"=>{
                let value=if self.virtual_call(first,"hasNext","()Z",&[])?.truth() {
                    self.virtual_call(first,"next","()Ljava/lang/Object;",&[])?
                }else{arg(args,1)?};
                return Ok(Some(value));
            }
            "get" | "getFirst" | "getLast" | "getOnlyElement" | "size" | "isEmpty" | "contains" | "toArray"
            | "concat" | "addAll" | "filter" | "transform" => (),
            _ => return Ok(None),
        }
        let source = if m.name == "addAll" { arg(args,1)? } else { first };
        let items = self.iterable_items(source)?;
        Ok(Some(match m.name {
            "size" => Int(items.len() as i32),
            "isEmpty" => items.is_empty().into(),
            "get" => {
                let i = arg(args,1)?.int()?;
                if i < 0 { return Err(Fault::new("java/lang/IndexOutOfBoundsException","negative index")); }
                items.get(i as usize).or_else(||args.get(2)).copied()
                    .ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","index outside iterable"))?
            }
            "getFirst" | "getLast" | "getOnlyElement" => {
                if m.name == "getOnlyElement" && items.len()>1 {
                    return Err(Fault::new("java/lang/IllegalArgumentException","multiple elements"));
                }
                let v = if m.name == "getLast" { items.last() } else { items.first() };
                v.or_else(||args.get(1)).copied().ok_or_else(||Fault::new("java/util/NoSuchElementException","empty iterable"))?
            }
            "contains" => { let key=arg(args,1)?; items.iter().any(|&item|self.equal(item,key)).into() }
            "toArray" => {
                let ty = crate::vm::array_type(if args.len()==1{"java/lang/Object"}else{self.text(arg(args,1)?)?});
                self.allocate(&ty,Data::Values(items))?
            }
            "addAll" => {
                let mut changed = false;
                for item in items { changed |= self.virtual_call(first,"add","(Ljava/lang/Object;)Z",&[item])?.truth(); }
                changed.into()
            }
            "concat" => {
                let mut data = Vec::new();
                if args.len()>1 {
                    data.extend(items);
                    for &value in args.iter().skip(1) { data.extend(self.iterable_items(value)?); }
                } else {
                    for item in items {
                        let values = self.iterable_items(item)?;
                        self.charge(values.len()+1)?;
                        data.extend(values);
                    }
                }
                if m.result()=="Ljava/util/Iterator;"{self.iterator_of(data)?}else{self.list(data)?}
            }
            _ => {
                let function = arg(args,1)?;
                let mut out = Vec::new();
                for item in items {
                    if m.name == "transform" {
                        out.push(self.virtual_call(function,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[item])?);
                    } else if self.vm.heap.class(function)? == "java/lang/Class" {
                        let ty = self.text(function)?.to_owned();
                        if self.is_instance(item,&ty)? { out.push(item); }
                    } else if self.virtual_call(function,"apply","(Ljava/lang/Object;)Z",&[item])?.truth() { out.push(item); }
                }
                if m.result()=="Ljava/util/Iterator;" {
                    self.iterator_of(out)?
                } else { self.list(out)? }
            }
        }))
    }

    pub(super) fn guava_collections(&mut self,m: Member<'_>,this:Value,args:&[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let kind = m.class.rsplit('/').next().unwrap_or_default();
        let base = kind.strip_suffix("$Builder").unwrap_or(kind);
        let builder = kind!=base;
        if let Some(ty)=delegate(base)&&base.starts_with("Forwarding"){
            if m.name=="<init>"{
                let target=if base=="ForwardingConcurrentMap"{"java/util/concurrent/ConcurrentMap"}else{ty};
                let desc=self.string(format!("()L{target};"))?;
                self.put(this,"forwarding",desc)?;
                return Ok(Some(Null));
            }
            if m.name!="delegate"{return self.forward_collection(this,m,args).map(Some);}
        }
        if base=="Maps"&&m.name=="asMap"{
            let set=arg(args,0)?;
            let function=arg(args,1)?;
            if set==Null||function==Null{return Err(Fault::null());}
            let view=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
            self.put(view,"keySource",set)?;
            self.put(view,"valueFunction",function)?;
            return Ok(Some(view));
        }
        if base=="Maps"&&matches!(m.name,"transformValues"|"transformEntries"){
            let function=arg(args,1)?;
            let mut out=Vec::new();
            for (key,value) in self.map_items(arg(args,0)?)?{
                let value=if m.name=="transformValues"{
                    self.virtual_call(function,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[value])?
                }else{
                    self.virtual_call(function,"transformEntry","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[key,value])?
                };
                out.push((key,value));
            }
            return self.allocate("java/util/LinkedHashMap",Data::Map(out)).map(Some);
        }
        if base=="Maps"&&m.name=="immutableEntry"{
            let entry=self.entry(arg(args,0)?,arg(args,1)?)?;
            self.put(entry,"immutable",true.into())?;
            return Ok(Some(entry));
        }
        if base=="Sets" && matches!(m.name,"difference"|"intersection"|"symmetricDifference"|"union"){
            let (a,b)=(arg(args,0)?,arg(args,1)?);
            let mut items=Vec::new();
            for item in self.iterable_items(a)? {
                if m.name=="union" || self.collection_index(b,item)?.is_some()==(m.name=="intersection"){items.push(item);}
            }
            if matches!(m.name,"symmetricDifference"|"union") {
                for item in self.iterable_items(b)? {
                    if self.collection_index(a,item)?.is_none(){items.push(item);}
                }
            }
            let view=self.allocate("com/google/common/collect/Sets$SetView",Data::Values(items))?;
            self.put(view,"immutable",true.into())?;
            return Ok(Some(view));
        }
        if base=="AbstractIterator" {return self.guava_iterator(m,this);}
        if base=="Streams"&&m.name=="concat"{
            let streams=self.vm.heap.values(arg(args,0)?)?.to_vec();
            return self.concat_streams(reference_type(m.result()).ok_or_else(||Fault::missing(&m))?,&streams).map(Some);
        }
        if base=="Streams"&&m.name=="stream"{
            let items=self.iterable_items(arg(args,0)?)?;
            return self.value_stream(crate::java::streams::STREAM,items).map(Some);
        }
        if base=="MapMaker"{
            return Ok(Some(match m.name{
                "<init>"=>Null,
                "weakKeys"|"weakValues"=>{self.put(this,m.name,true.into())?;this}
                "initialCapacity"|"concurrencyLevel"=>return self.guava_cache(m,this,args),
                "makeMap"=>{
                    let map=self.allocate("java/util/concurrent/ConcurrentHashMap",Data::Map(Vec::new()))?;
                    self.object_mut(map)?.fields=self.object(this)?.fields.clone();
                    map
                }
                _=>return Ok(None)
            }));
        }
        if base=="Table$Cell"{
            return Ok(Some(self.field(this,match m.name{"getRowKey"=>"row","getColumnKey"=>"column","getValue"=>"value",_=>return Ok(None)})));
        }
        if base == "ComparisonChain" {
            return Ok(Some(match m.name {
                "start" => {
                    let chain = self.new_object(m.class)?;
                    self.put(chain, "state", Value::Int(0))?;
                    chain
                }
                "result" => self.field(this, "state"),
                "compare" | "compareTrueFirst" | "compareFalseFirst" => {
                    if self.field(this, "state").int()? != 0 {
                        return Ok(Some(this));
                    }
                    let (a, b) = (arg(args, 0)?, arg(args, 1)?);
                    let ord = match m.descriptor.split(')').next().unwrap_or("") {
                        "(II" | "(JJ" | "(FF" | "(DD" => super::super::numbers::compare(a, b)
                            .ok_or_else(|| Fault::new("java/lang/ClassCastException", "mismatched comparison operands"))?,
                        "(ZZ" => {
                            if m.name == "compareTrueFirst" {
                                b.truth().cmp(&a.truth())
                            } else {
                                a.truth().cmp(&b.truth())
                            }
                        }
                        _ if args.len() == 3 => self
                            .virtual_call(arg(args, 2)?, "compare", "(Ljava/lang/Object;Ljava/lang/Object;)I", &[a, b])?
                            .int()?
                            .cmp(&0),
                        _ => self
                            .virtual_call(a, "compareTo", "(Ljava/lang/Object;)I", &[b])?
                            .int()?
                            .cmp(&0),
                    };
                    if ord.is_eq() {
                        this
                    } else {
                        let chain = self.new_object(m.class)?;
                        self.put(chain, "state", Value::Int(ord as i32))?;
                        chain
                    }
                }
                _ => return Ok(None),
            }));
        }
        if base == "Ordering" {
            let result = match m.name {
                "<init>" => Null,
                "natural" | "usingToString" | "allEqual" => {
                    let kind = match m.name {
                        "natural" => "naturalOrder",
                        other => other,
                    };
                    let cmp = self.named("java/util/Comparator", kind)?;
                    self.wrap_ordering(cmp)?
                }
                "from" => {
                    let cmp = arg(args, 0)?;
                    if self.vm.heap.class(cmp).ok() == Some(m.class) {
                        cmp
                    } else {
                        self.wrap_ordering(cmp)?
                    }
                }
                "lexicographical" => {
                    let cmp = self.allocate("java/util/Comparator", Data::Text(m.name.into()))?;
                    self.put(cmp, "parent", this)?;
                    self.wrap_ordering(cmp)?
                }
                "nullsFirst" | "nullsLast" => {
                    let inner = self.field(this, "delegate");
                    let cmp = self
                        .functions(
                            Member::new(
                                "java/util/Comparator",
                                m.name,
                                "(Ljava/util/Comparator;)Ljava/util/Comparator;",
                            ),
                            Null,
                            &[inner],
                        )?
                        .ok_or_else(|| Fault::missing(&m))?;
                    self.wrap_ordering(cmp)?
                }
                "reverse" | "reversed" => {
                    let inner = self.field(this, "delegate");
                    let cmp = self
                        .functions(
                            Member::new("java/util/Comparator", "reversed", "()Ljava/util/Comparator;"),
                            inner,
                            &[],
                        )?
                        .ok_or_else(|| Fault::missing(&m))?;
                    self.wrap_ordering(cmp)?
                }
                "compound" => {
                    let inner = self.field(this, "delegate");
                    let cmp = self
                        .functions(
                            Member::new(
                                "java/util/Comparator",
                                "thenComparing",
                                "(Ljava/util/Comparator;)Ljava/util/Comparator;",
                            ),
                            inner,
                            &[arg(args, 0)?],
                        )?
                        .ok_or_else(|| Fault::missing(&m))?;
                    self.wrap_ordering(cmp)?
                }
                "onResultOf" => {
                    let inner = self.field(this, "delegate");
                    let cmp = self
                        .functions(
                            Member::new(
                                "java/util/Comparator",
                                "comparing",
                                "(Ljava/util/function/Function;Ljava/util/Comparator;)Ljava/util/Comparator;",
                            ),
                            Null,
                            &[arg(args, 0)?, inner],
                        )?
                        .ok_or_else(|| Fault::missing(&m))?;
                    self.wrap_ordering(cmp)?
                }
                "compare" => {
                    let inner = self.field(this, "delegate");
                    Value::Int(self.order(inner, arg(args, 0)?, arg(args, 1)?)? as i32)
                }
                "sortedCopy" | "immutableSortedCopy" => {
                    let mut items = self.iterable_items(arg(args, 0)?)?;
                    let inner = self.field(this, "delegate");
                    self.sort_values(&mut items, inner)?;
                    if m.name == "sortedCopy" {
                        self.list(items)?
                    } else {
                        let list = self.allocate("com/google/common/collect/ImmutableList", Data::Values(items))?;
                        self.put(list, "immutable", true.into())?;
                        list
                    }
                }
                "isOrdered" | "isStrictlyOrdered" => {
                    let items = self.iterable_items(arg(args, 0)?)?;
                    let strict = m.name == "isStrictlyOrdered";
                    let inner = self.field(this, "delegate");
                    let mut ok = true;
                    for pair in items.windows(2) {
                        let ord = self.order(inner, pair[0], pair[1])?;
                        if ord == std::cmp::Ordering::Greater || (strict && ord == std::cmp::Ordering::Equal) {
                            ok = false;
                            break;
                        }
                    }
                    ok.into()
                }
                "min" | "max" => {
                    let want = if m.name == "min" {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Greater
                    };
                    let inner = self.field(this, "delegate");
                    let items = match args.len() {
                        1 => self.iterable_items(arg(args, 0)?)?,
                        2 => vec![arg(args, 0)?, arg(args, 1)?],
                        4 => {
                            let mut all = vec![arg(args, 0)?, arg(args, 1)?, arg(args, 2)?];
                            all.extend(self.vm.heap.values(arg(args, 3)?)?.iter().copied());
                            all
                        }
                        _ => return Ok(None),
                    };
                    let Some((&first_item, rest)) = items.split_first() else {
                        return Err(Fault::new("java/util/NoSuchElementException", "empty collection"));
                    };
                    let mut best = first_item;
                    for &item in rest {
                        if self.order(inner, item, best)? == want {
                            best = item;
                        }
                    }
                    best
                }
                _ if this != Null => {
                    let inner = self.field(this, "delegate");
                    return self.functions(Member::new("java/util/Comparator", m.name, m.descriptor), inner, args);
                }
                _ => return Ok(None),
            };
            return Ok(Some(result));
        }
        if table::supported(base){return self.guava_table(m,this,args);}
        if multimap::supported(base) { return self.guava_multimap(m,this,args,base,builder); }
        if matches!(kind,"Iterables"|"Iterators"|"Collections2") { return self.guava_iterables(m,args); }
        if kind=="UnmodifiableIterator" {
            if m.name=="<init>"{return Ok(Some(Null));}
            if m.name=="remove"{return Err(Fault::new("java/lang/UnsupportedOperationException","unmodifiable iterator"));}
            if self.field(this,"delegate")!=Null{
                return self.unmodifiable_iterator(m,this,args);
            }
            return self.collections(Member::new("java/util/Iterator",m.name,m.descriptor),this,args);
        }
        let Some(ty) = delegate(base) else {return Ok(None)};
        let first = ||arg(args,0);
        let data = ||if ty==MAP { Data::Map(Vec::new()) } else { Data::Values(Vec::new()) };
        let result = match m.name {
            "expectedSize"|"maximumSize"|"orderedBy" if base=="MinMaxPriorityQueue"=>{
                let target=if builder{this}else{self.new_object("com/google/common/collect/MinMaxPriorityQueue$Builder")?};
                let value=first()?;
                if m.name=="orderedBy"{
                    if value==Null{return Err(Fault::null());}
                    self.put(target,"comparator",value)?;
                }else if value.int()? < i32::from(m.name=="maximumSize"){
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid queue size"));
                }else if m.name=="maximumSize"{
                    self.put(target,"maximumSize",value)?;
                }
                target
            }
            "create" if base=="MinMaxPriorityQueue"=>{
                let queue=self.allocate("com/google/common/collect/MinMaxPriorityQueue",data())?;
                if builder{
                    for key in ["comparator","maximumSize"]{self.put(queue,key,self.field(this,key))?;}
                }
                if let Some(&source)=args.first(){
                    for item in self.iterable_items(source)?{self.add_element(queue,item,false)?;}
                }
                queue
            }
            "create" if kind=="EvictingQueue"=>{
                let capacity=first()?.int()?;
                if capacity<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative queue size"));}
                let queue=self.allocate(m.class,data())?;
                self.put(queue,"capacity",Value::Int(capacity))?;
                queue
            }
            "immutableEnumSet" if kind=="Sets"=>{
                let set=self.allocate("com/google/common/collect/ImmutableSet",Data::Values(Vec::new()))?;
                for (desc,&v) in m.arguments().zip(args){
                    if desc.starts_with('[')||desc=="Ljava/lang/Iterable;"{
                        for item in self.iterable_items(v)?{self.guava_insert(set,SET,item,Null)?;}
                    }else{self.guava_insert(set,SET,v,Null)?;}
                }
                self.put(set,"immutable",true.into())?;
                set
            }
            "getInstance"|"putInstance" if base.ends_with("ClassToInstanceMap")=>{
                let method=if m.name=="getInstance"{"get"}else{"put"};
                return self.collections(Member::new(MAP,method,m.descriptor),this,args);
            }
            "toImmutableEnumMap" | "toImmutableMap" | "toImmutableList" | "toImmutableSet" =>
                return self.streams(Member::new("java/util/stream/Collectors",m.name,m.descriptor),this,args),
            "partition" if kind=="Lists"=>{
                let size=arg(args,1)?.int()?;
                if size<=0{return Err(Fault::new("java/lang/IllegalArgumentException","partition size must be positive"));}
                let items=self.vm.heap.values(first()?)?.to_vec();
                let mut slices=Vec::new();
                for part in items.chunks(size as usize){slices.push(self.list(part.to_vec())?);}
                self.list(slices)?
            }
            "orderedBy"|"naturalOrder"|"reverseOrder"=>{
                let builder=self.allocate(&format!("{}$Builder",m.class),data())?;
                let cmp=if m.name=="orderedBy"{first()?}else{self.named("java/util/Comparator",m.name)?};
                self.put(builder,"comparator",cmp)?;
                builder
            }
            "builder" | "builderWithExpectedSize" => self.allocate(&format!("{}$Builder",m.class),data())?,
            "<init>" if builder => {self.object_mut(this)?.data=data(); Null}
            "build" | "buildOrThrow" | "buildKeepingLast" if builder => {
                let class = self.vm.heap.class(this)?.trim_end_matches("$Builder").to_owned();
                self.guava_copy(&class,this,true)?
            }
            "sortedCopyOf" if ty==LIST=>{
                let (cmp,source)=if args.len()==1{(Null,first()?)}else{(first()?,arg(args,1)?)};
                let mut items=self.iterable_items(source)?;
                self.sort_values(&mut items,cmp)?;
                let list=self.allocate(m.class,Data::Values(items))?;
                self.put(list,"immutable",true.into())?;
                list
            }
            "copyOfSorted" if matches!(ty,MAP|SET)=>{
                let source=first()?;
                let target=self.allocate(m.class,data())?;
                let comparator=self.virtual_call(source,"comparator","()Ljava/util/Comparator;",&[])?;
                self.put(target,"comparator",comparator)?;
                if ty==MAP{
                    for(key,value) in self.map_items(source)?{self.guava_insert(target,ty,key,value)?;}
                }else{
                    for value in self.iterable_items(source)?{self.guava_insert(target,ty,value,Null)?;}
                }
                self.put(target,"immutable",true.into())?;
                target
            }
            "of" | "copyOf" | "create" | "add" | "addAll" | "put" | "putAll" if this == Null || builder => {
                let target = if builder {this} else { self.allocate(m.class,data())? };
                if ty == MAP {
                    if matches!(m.name,"copyOf"|"putAll"|"create") && args.first().is_some_and(|v|matches!(v,Value::Ref(_))) {
                        for (k,v) in self.map_items(first()?)? { self.guava_insert(target,ty,k,v)?; }
                    } else if m.name == "put" && args.len()==1 {
                        let entry = first()?;
                        self.guava_insert(target,ty,self.field(entry,"key"),self.field(entry,"value"))?;
                    } else {
                        for kv in args.chunks_exact(2) { self.guava_insert(target,ty,kv[0],kv[1])?; }
                    }
                } else {
                    for (desc,&v) in m.arguments().zip(args) {
                        if desc.starts_with('[') || matches!(m.name,"addAll"|"copyOf") {
                            for item in self.iterable_items(v)? { self.guava_insert(target,ty,item,Null)?; }
                        } else { self.guava_insert(target,ty,v,Null)?; }
                    }
                }
                if !builder && base.starts_with("Immutable") { self.put(target,"immutable",true.into())?; }
                target
            }
            "asList" => self.guava_copy("com/google/common/collect/ImmutableList",this,true)?,
            "inverse" if ty==MAP => {
                let pairs = self.pairs(this)?.iter().map(|&(k,v)|(v,k)).collect();
                let inverse = self.allocate(m.class,Data::Map(pairs))?;
                self.put(inverse,"immutable",self.field(this,"immutable"))?;
                inverse
            }
            "newIdentityHashSet"=>{
                let map=self.allocate("java/util/IdentityHashMap",Data::Map(Vec::new()))?;
                self.invoke(Member::new("java/util/Collections","newSetFromMap","(Ljava/util/Map;)Ljava/util/Set;"),None,&[map],false)?
            }
            "newEnumMap" | "newCopyOnWriteArraySet" | "newConcurrentLinkedQueue" | "newArrayDeque" | "newArrayList" | "newLinkedList" | "newCopyOnWriteArrayList" | "newArrayListWithCapacity"
            | "newArrayListWithExpectedSize" | "newHashSet" | "newHashSetWithExpectedSize" | "newLinkedHashSet"
            | "newTreeSet" | "newConcurrentHashSet" | "newHashMap" | "newIdentityHashMap" | "newLinkedHashMap"
            | "newHashMapWithExpectedSize" | "newLinkedHashMapWithExpectedSize" | "newTreeMap" | "newConcurrentMap" => {
                let class = reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                let target = self.allocate(class,data())?;
                if m.name=="newEnumMap"&&m.descriptor.starts_with("(Ljava/lang/Class;"){
                    self.object(first()?)?;
                    self.put(target,"keyType",first()?)?;
                    return Ok(Some(target));
                }
                if let Some(&v @ Value::Ref(_)) = args.first() {
                    if ty==MAP {
                        if let Ok(pairs) = self.pairs(v) { self.object_mut(target)?.data=Data::Map(pairs.to_vec()); }
                    } else {
                        for item in self.iterable_items(v)? { self.add_element(target,item,ty==SET)?; }
                    }
                }
                target
            }
            "reverse" if kind=="ImmutableList" => {
                let copy=self.guava_copy(m.class,this,true)?;
                self.vm.heap.values_mut(copy)?.reverse();
                copy
            }
            "reverse" if kind=="Lists" => {
                self.reversed_list(first()?)?
            }
            "transform" if kind=="Lists" => return self.guava_iterables(m,args),
            "stream" | "parallelStream" if this != Null => return self.streams(Member::new(ty,m.name,m.descriptor),this,args),
            _ if !builder && this!=Null => return self.collections(Member::new(ty,m.name,m.descriptor),this,args),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
