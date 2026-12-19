mod views;
pub(super) const KEY_VIEW:&str="java/util/concurrent/ConcurrentHashMap$KeySetView";
use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};

mod specialized;
pub(super) use specialized::fastutil;

pub(super) fn kind(ty: &str) -> &str {
    if let Some(kind)=fastutil(ty){return kind;}
    match ty.rsplit('/').next().unwrap_or_default() {
        "PrimitiveIterator"|"PrimitiveIterator$OfInt"|"PrimitiveIterator$OfLong"|"PrimitiveIterator$OfDouble"=>"Iterator",
        "OptionalInt" | "OptionalLong" | "OptionalDouble" => "Optional",
        "AbstractMap$SimpleEntry"|"AbstractMap$SimpleImmutableEntry"=>"Map$Entry",
        "Collections$UnmodifiableCollection" | "AbstractCollection" | "SequencedCollection" => "Collection",
        "AbstractList" | "AbstractSequentialList" | "List" | "ArrayList" | "LinkedList" | "Vector" | "CopyOnWriteArrayList" | "Stack" => "List",
        "ConcurrentHashMap$KeySetView" | "Collections$SetFromMap" | "AbstractSet" | "SequencedSet" | "SortedSet" | "NavigableSet" | "Set" | "EnumSet" | "HashSet" | "LinkedHashSet" | "TreeSet" | "ConcurrentSkipListSet" | "CopyOnWriteArraySet" => "Set",
        "AbstractMap" | "SequencedMap" | "SortedMap" | "NavigableMap" | "Map" | "EnumMap" | "HashMap" | "LinkedHashMap" | "TreeMap" | "IdentityHashMap"
        | "ConcurrentSkipListMap" | "ConcurrentHashMap" | "ConcurrentMap" | "WeakHashMap" | "Properties" | "Hashtable" => "Map",
        "AbstractQueue" | "BlockingQueue" | "BlockingDeque" | "SynchronousQueue" | "LinkedBlockingQueue" | "LinkedBlockingDeque" | "ArrayBlockingQueue" | "ConcurrentLinkedDeque"
        | "Queue" | "Deque" | "EvictingQueue" | "MinMaxPriorityQueue" | "ArrayDeque" | "ConcurrentLinkedQueue" | "PriorityQueue" | "PriorityBlockingQueue" => "Queue",
        other => other,
    }
}

pub fn assignable(ty: &str, target: &str) -> bool {
    if ty==super::gson::LINKED_TREE_MAP{return matches!(target,"java/util/Map"|"java/util/AbstractMap"|"java/io/Serializable");}
    if !ty.starts_with("java/util/")&&fastutil(ty).is_none(){return false;}
    if let Some(base)=fastutil(target){
        return specialized::assignable(ty,target,base);
    }
    let k = kind(ty);
    let sequenced_set=matches!(ty,"java/util/SortedSet"|"java/util/NavigableSet"|"java/util/LinkedHashSet"|"java/util/TreeSet"|"java/util/concurrent/ConcurrentSkipListSet");
    match target {
        "java/lang/Iterable" | "java/util/Collection" => matches!(k, "List" | "Set" | "Queue" | "Collection"),
        "java/util/Iterator"|"java/util/PrimitiveIterator"=>ty.starts_with("java/util/PrimitiveIterator$"),
        "java/util/HashMap" => ty == "java/util/LinkedHashMap",
        "java/util/HashSet" => ty == "java/util/LinkedHashSet",
        "java/io/Serializable" if ty=="java/util/Collections$UnmodifiableCollection"=>true,
        "java/util/Queue" if ty == "java/util/LinkedList" => true,
        "java/util/Map" | "java/util/Set" | "java/util/List" | "java/util/Queue" => k == kind(target),
        "java/util/SequencedCollection"=>k=="List"||ty.ends_with("Deque")||ty=="java/util/SequencedSet"||sequenced_set,
        "java/util/SequencedSet"=>sequenced_set,
        "java/util/SequencedMap"=>matches!(ty,"java/util/SortedMap"|"java/util/NavigableMap"|"java/util/LinkedHashMap"|"java/util/TreeMap"),
        "java/util/Deque"=>ty.ends_with("Deque")||ty=="java/util/LinkedList",
        "java/util/concurrent/BlockingQueue"=>matches!(ty,"java/util/concurrent/ArrayBlockingQueue"|"java/util/concurrent/PriorityBlockingQueue"|"java/util/concurrent/LinkedBlockingQueue"|"java/util/concurrent/LinkedBlockingDeque"|"java/util/concurrent/SynchronousQueue"),
        "java/util/concurrent/BlockingDeque"=>ty=="java/util/concurrent/LinkedBlockingDeque",
        "java/util/SortedMap"|"java/util/NavigableMap"=>matches!(ty,"java/util/TreeMap"|"java/util/concurrent/ConcurrentSkipListMap"),
        "java/util/SortedSet"|"java/util/NavigableSet"=>matches!(ty,"java/util/TreeSet"|"java/util/concurrent/ConcurrentSkipListSet"),
        "java/util/Map$Entry"=>k=="Map$Entry",
        "java/util/concurrent/ConcurrentMap" => ty == "java/util/concurrent/ConcurrentHashMap",
        _ => false,
    }
}

fn index_error() -> Fault {
    Fault::new("java/lang/IndexOutOfBoundsException", "index out of bounds")
}

impl Execution<'_> {
    pub(super) fn typed_array(&mut self,m:Member<'_>,args:&[Value],values:Vec<Value>,stream:bool)->Result<Value>{
        let Some(&target)=args.first() else{return self.allocate(m.result(),Data::Values(values))};
        let array=if m.descriptor.starts_with("(Ljava/util/function/IntFunction;"){
            let scope=self.vm.heap.scope();
            self.vm.heap.retain(&values);
            let capacity=if stream{values.len() as i32}else{0};
            let created=self.virtual_call(target,"apply","(I)Ljava/lang/Object;",&[Value::Int(capacity)]);
            self.vm.heap.leave(scope);
            created?
        }else{target};
        let class=self.vm.heap.class(array)?.to_owned();
        let kind=class.strip_prefix('[').and_then(|ty|if ty.starts_with('['){Some(ty)}else{reference_type(ty)})
            .ok_or_else(||Fault::new("java/lang/ArrayStoreException","expected reference array"))?;
        if kind!="java/lang/Object"{
            for &v in &values {
                if v!=Value::Null && !self.is_instance(v,kind)? {
                    return Err(Fault::new("java/lang/ArrayStoreException",kind));
                }
            }
        }
        let destination=self.vm.heap.values_mut(array)?;
        if stream && destination.len()!=values.len() {
            return Err(Fault::new("java/lang/IllegalStateException","array generator returned wrong size"));
        }
        if destination.len()<values.len(){return self.allocate(&class,Data::Values(values));}
        destination[..values.len()].copy_from_slice(&values);
        if let Some(end)=destination.get_mut(values.len()){*end=Value::Null;}
        Ok(array)
    }

    pub fn list(&mut self, items: Vec<Value>) -> Result<Value> {
        self.allocate("java/util/ArrayList", Data::Values(items))
    }

    pub fn set(&mut self, items: Vec<Value>) -> Result<Value> {
        self.allocate("java/util/LinkedHashSet", Data::Values(items))
    }

    pub(super) fn empty_collection(&mut self, descriptor: &str) -> Result<Value> {
        match reference_type(descriptor).map(kind) {
            Some("Map") => self.allocate("java/util/HashMap", Data::Map(Vec::new())),
            Some("Set") => self.set(Vec::new()),
            _ => self.list(Vec::new()),
        }
    }

    pub fn pairs(&self, value: Value) -> Result<&[(Value, Value)]> {
        if let Data::Map(pairs) = &self.object(value)?.data { Ok(pairs) }
        else { Err(Fault::invalid("expected a map")) }
    }

    pub fn pairs_mut(&mut self, value: Value) -> Result<&mut Vec<(Value, Value)>> {
        if let Data::Map(pairs) = &mut self.object_mut(value)?.data { Ok(pairs) }
        else { Err(Fault::invalid("expected a mutable map")) }
    }

    pub(super) fn array_hash(&mut self,array:Value,deep:bool,depth:usize)->Result<i32>{
        if array==Value::Null{return Ok(0);}
        if depth>32{return Err(Fault::invalid("array nesting too deep"));}
        let mut hash=1i32;
        let class=self.object(array)?.class.clone();
        let descriptor=class.strip_prefix('[').unwrap_or("Ljava/lang/Object;");
        if let Data::Bytes(bytes)=&self.object(array)?.data{
            for &v in bytes{
                let element=if descriptor=="Z"{if v==0{1237}else{1231}}else{i32::from(v as i8)};
                hash=hash.wrapping_mul(31).wrapping_add(element);
            }
            let length=bytes.len();
            self.charge(length)?;
            return Ok(hash);
        }
        let items=self.vm.heap.values(array)?.into_owned();
        self.charge(items.len())?;
        for v in items{
            let element=if deep&&self.vm.heap.class(v).is_ok_and(|name|name.starts_with('[')){
                self.array_hash(v,true,depth+1)?
            }else{self.component_hash(v,descriptor)?};
            hash=hash.wrapping_mul(31).wrapping_add(element);
        }
        Ok(hash)
    }

    pub(super) fn arrays_equal(&mut self,a:Value,b:Value,deep:bool,depth:usize)->Result<bool>{
        if a==b{return Ok(true);}
        if depth>32{return Err(Fault::invalid("array nesting too deep"));}
        let array=|v|self.vm.heap.class(v).is_ok_and(|name|name.starts_with('['));
        if !array(a)||!array(b){return self.java_equals(a,b);}
        let left=self.vm.heap.class(a)?;
        let right=self.vm.heap.class(b)?;
        if left!=right&&(left.len()==2||right.len()==2){return Ok(false);}
        let len=self.object(a)?.data.array_len()?;
        if self.object(b)?.data.array_len()?!=len{return Ok(false);}
        self.charge(len)?;
        if let (Data::Bytes(x),Data::Bytes(y))=(&self.object(a)?.data,&self.object(b)?.data){return Ok(x==y);}
        for i in 0..len{
            let x=self.object(a)?.data.array_get(i)?;
            let y=self.object(b)?.data.array_get(i)?;
            let equal=match (x,y){
                (Value::Float(x),Value::Float(y))=>x.to_bits()==y.to_bits()||x.is_nan()&&y.is_nan(),
                (Value::Double(x),Value::Double(y))=>x.to_bits()==y.to_bits()||x.is_nan()&&y.is_nan(),
                _ if deep=>self.arrays_equal(x,y,true,depth+1)?,
                _=>self.java_equals(x,y)?,
            };
            if !equal{return Ok(false);}
        }
        Ok(true)
    }

    pub(super) fn value_equals(&mut self,a:Value,b:Value)->Result<bool>{
        if a==b{return Ok(true);}
        let (Ok(left),Ok(right))=(self.vm.heap.class(a),self.vm.heap.class(b))else{return Ok(false)};
        let a_kind=kind(left);
        if a_kind==kind(right)&&matches!(a_kind,"Map"|"List"|"Set")&&self.object(a)?.class.starts_with("java/util/"){
            if a_kind=="Map"{
                let (Ok(entries),Ok(other))=(self.pairs(a),self.pairs(b))else{return Ok(false)};
                if entries.len()!=other.len(){return Ok(false);}
                for (key,item) in entries.to_vec(){
                    let Some(index)=self.collection_index(b,key)?else{return Ok(false)};
                    if !self.java_equals(item,self.pairs(b)?[index].1)?{return Ok(false);}
                }
            }else{
                let (Ok(entries),Ok(other))=(self.vm.heap.values(a),self.vm.heap.values(b))else{return Ok(false)};
                if entries.len()!=other.len(){return Ok(false);}
                let set=a_kind=="Set";
                for (index,item) in entries.to_vec().into_iter().enumerate(){
                    if set{if self.collection_index(b,item)?.is_none(){return Ok(false);}}
                    else if !self.java_equals(item,self.vm.heap.values(b)?[index])?{return Ok(false);}
                }
            }
            return Ok(true);
        }
        Ok(self.equal(a,b))
    }

    pub(crate) fn java_equals(&mut self,a:Value,b:Value)->Result<bool>{
        if a==b{return Ok(true);}
        if let Value::Ref(_)=a && self.custom_equality(a)?{
            return Ok(self.virtual_call(a,"equals","(Ljava/lang/Object;)Z",&[b])?.truth());
        }
        Ok(self.equal(a,b))
    }

    fn custom_equality(&mut self,value:Value)->Result<bool>{
        let Some(object)=self.object(value).ok() else{return Ok(false)};
        let class=object.class.clone();
        if object.get("annotationType").is_some()||&*class==super::proxy::PROXY{return Ok(true);}
        if class.as_ref()==crate::api::CHUNK_POS||crate::api::nbt::tag_class(&class){return Ok(true);}
        if class.starts_with("java/")||class.starts_with('['){return Ok(class.starts_with("java/util/")&&matches!(kind(&class),"Map"|"List"|"Set"));}
        let owner=object.owner;
        if self.is_instance(value,super::configurate::TOKEN)?{return Ok(true);}
        Ok(self.vm.classes.resolve(owner,&class,Member::new(&class,"equals","(Ljava/lang/Object;)Z"))?.is_some())
    }

    pub(crate) fn map_items(&mut self,map:Value)->Result<Vec<(Value,Value)>>{
        if self.field(map,"keySource")!=Value::Null{self.sync_linked_map(map,false)?;}
        if self.field(map,"forwarding")==Value::Null&&!self.field(map,"abstractView").truth()
            && let Ok(pairs)=self.pairs(map){return Ok(pairs.to_vec());}
        let entries=self.virtual_call(map,"entrySet","()Ljava/util/Set;",&[])?;
        let entries=self.iterable_items(entries)?;
        let mut result=Vec::with_capacity(entries.len());
        for entry in entries{
            self.charge(3)?;
            let key=self.virtual_call(entry,"getKey","()Ljava/lang/Object;",&[])?;
            let value=self.virtual_call(entry,"getValue","()Ljava/lang/Object;",&[])?;
            result.push((key,value));
        }
        Ok(result)
    }

    fn abstract_list(&mut self,source:Value)->Result<Option<Vec<Value>>>{
        if !self.is_instance(source,"java/util/List")?{return Ok(None);}
        let Some(size)=self.override_call(source,"size","()I",&[])? else{return Ok(None)};
        let size=size.int()?;
        if !(0..=524288).contains(&size){return Err(Fault::invalid("invalid list size"));}
        self.charge(size as usize)?;
        let mut items=Vec::with_capacity(size as usize);
        for i in 0..size{items.push(self.virtual_call(source,"get","(I)Ljava/lang/Object;",&[Value::Int(i)])?);}
        Ok(Some(items))
    }

    pub(crate) fn iterable_items(&mut self, source:Value) -> Result<Vec<Value>> {
        self.refresh_list(source)?;
        let custom=if self.field(source,"abstractView").truth(){
            let iterator=self.override_call(source,"iterator","()Ljava/util/Iterator;",&[])?;
            if iterator.is_none()&&let Some(items)=self.abstract_list(source)?{return Ok(items);}
            iterator
        }else{None};
        if custom.is_none() && let Ok(items) = self.vm.heap.values(source) {
            let cursor = self.field(source,"cursor");
            if cursor == Value::Null { return Ok(items.to_vec()); }
            let n = items.len() as i32;
            let items = items.get(cursor.int()? as usize..).ok_or_else(||Fault::invalid("invalid iterator index"))?.to_vec();
            self.put(source,"cursor",Value::Int(n))?;
            return Ok(items);
        }
        let iterator = if let Some(iterator)=custom{iterator}else if self.is_instance(source,"java/util/Iterator")? { source } else {
            self.virtual_call(source,"iterator","()Ljava/util/Iterator;",&[])?
        };
        let mut items = Vec::new();
        while self.virtual_call(iterator,"hasNext","()Z",&[])?.truth() {
            self.charge(8)?;
            items.push(self.virtual_call(iterator,"next","()Ljava/lang/Object;",&[])?);
        }
        Ok(items)
    }

    fn collection_key(&self,collection:Value,index:usize)->Result<Value>{
        match &self.object(collection)?.data{
            Data::Map(items)=>items.get(index).map(|&(k,_)|k),
            Data::Values(items)=>items.get(index).copied(),
            _=>None,
        }.ok_or_else(||Fault::new("java/util/ConcurrentModificationException","collection changed during lookup"))
    }

    fn is_set(&mut self,collection:Value)->Result<bool>{
        let object=self.object(collection)?;
        let (mut owner,mut class)=(object.owner,object.class.to_string());
        while let Some(info)=self.vm.classes.find(owner,&class)?{
            let Some(parent)=&info.parent else{break};
            (owner,class)=(info.owner,parent.clone());
        }
        Ok(kind(&class)=="Set" || super::guava::assignable(class.trim_end_matches("$Builder"), "java/util/Set"))
    }

    fn hash_candidates(&mut self,collection:Value,item:Value,size:usize)->Result<Option<Vec<usize>>>{
        let Some(from)=self.vm.heap.first_missing_key(collection,size)else{return Ok(None)};
        if !matches!(self.object(collection)?.data,Data::Map(_))&&!self.is_set(collection)?{return Ok(None);}
        let hash=self.component_hash(item,"Ljava/lang/Object;")?;
        self.charge(size-from)?;
        let mut hashes=Vec::with_capacity(size-from);
        for i in from..size{
            let key=self.collection_key(collection,i)?;
            hashes.push(self.component_hash(key,"Ljava/lang/Object;")?);
            if self.collection_key(collection,i)?!=key{
                return Err(Fault::new("java/util/ConcurrentModificationException","collection changed while hashing"));
            }
        }
        self.vm.heap.index_java_keys(collection,from,&hashes,hash)
    }

    pub(super) fn collection_hash(&mut self,collection:Value)->Result<i32>{
        let mut hash=0i32;
        if let Ok(entries)=self.pairs(collection){
            for (key,value) in entries.to_vec(){
                let key=self.component_hash(key,"Ljava/lang/Object;")?;
                hash=hash.wrapping_add(key^self.component_hash(value,"Ljava/lang/Object;")?);
            }
        }else{
            for key in self.vm.heap.values(collection)?.into_owned(){
                hash=hash.wrapping_add(self.component_hash(key,"Ljava/lang/Object;")?);
            }
        }
        Ok(hash)
    }

    pub(super) fn collection_index(&mut self,collection:Value,item:Value)->Result<Option<usize>>{
        let identity=self.vm.heap.class(collection)?=="java/util/IdentityHashMap"||self.field(collection,"identityKeys").truth()||self.field(collection,"weakKeys").truth();
        if self.ordered(collection){return Ok(self.ordered_index(collection,item)?.ok());}
        let comparator=self.field(collection,"comparator");
        let custom=comparator!=Value::Null || !identity&&self.custom_equality(item)?;
        let size=match &self.object(collection)?.data{
            Data::Map(entries)=>entries.len(),
            Data::Values(items)=>items.len(),
            _=>return Err(Fault::invalid("not a collection")),
        };
        if !custom&&(!identity||self.vm.heap.class(collection)?=="java/util/IdentityHashMap")
            &&let Some(position)=self.vm.heap.indexed_position(collection,item){return Ok(position);}
        let candidates=if custom&&comparator==Value::Null{self.hash_candidates(collection,item,size)?}else{None};
        self.charge(candidates.as_ref().map_or(size,Vec::len)/16)?;
        if !custom{
            let same=|value|if identity{item==value}else{self.equal(item,value)};
            return Ok(match &self.object(collection)?.data{
                Data::Map(items)=>items.iter().position(|&(key,_)|same(key)),
                Data::Values(items)=>items.iter().position(|&v|same(v)),
                _=>None,
            });
        }
        for offset in 0..candidates.as_ref().map_or(size,Vec::len) {
            let i=candidates.as_ref().map_or(offset,|indices|indices[offset]);
            let candidate=self.collection_key(collection,i)?;
            if item==candidate||if comparator!=Value::Null{self.order(comparator,item,candidate)?.is_eq()}
                else{self.virtual_call(item,"equals","(Ljava/lang/Object;)Z",&[candidate])?.truth()}{
                let unchanged=match &self.object(collection)?.data {
                    Data::Map(items)=>items.get(i).is_some_and(|&(k,_)|k==candidate),
                    Data::Values(items)=>items.get(i)==Some(&candidate),
                    _=>false,
                };
                if !unchanged{return Err(Fault::new("java/util/ConcurrentModificationException","collection changed during comparison"));}
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    fn ordered_index(&mut self,map:Value,key:Value)->Result<std::result::Result<usize,usize>>{
        let cmp=self.field(map,"comparator");
        let entry=|exec:&Self,i:usize|->Result<(usize,Option<Value>)>{
            match &exec.object(map)?.data{
                Data::Map(entries)=>Ok((entries.len(),entries.get(i).map(|v|v.0))),
                Data::Values(values)=>Ok((values.len(),values.get(i).copied())),
                _=>Err(Fault::invalid("invalid sorted collection")),
            }
        };
        let len=entry(self,0)?.0;
        let (mut low,mut high)=(0,len);
        while low<high{
            let mid=low+(high-low)/2;
            let other=entry(self,mid)?.1.ok_or_else(index_error)?;
            let position=self.order(cmp,key,other)?;
            if entry(self,mid)?!=(len,Some(other)){
                return Err(Fault::new("java/util/ConcurrentModificationException","collection changed during comparison"));
            }
            match position{
                std::cmp::Ordering::Less=>high=mid,
                std::cmp::Ordering::Greater=>low=mid+1,
                std::cmp::Ordering::Equal=>return Ok(Ok(mid))
            }
        }
        Ok(Err(low))
    }

    fn neighbor_index(&mut self,collection:Value,key:Value,name:&str)->Result<Option<usize>>{
        let position=self.ordered_index(collection,key)?;
        let i=position.unwrap_or_else(|n|n);
        Ok(if name.starts_with("lower")||name.starts_with("floor")&&position.is_err(){i.checked_sub(1)}
            else if name.starts_with("higher")&&position.is_ok(){Some(i+1)}else{Some(i)})
    }

    fn ordered(&self,map:Value)->bool{
        matches!(self.vm.heap.class(map),Ok("java/util/TreeSet"|"java/util/concurrent/ConcurrentSkipListSet"|"java/util/TreeMap"|"java/util/concurrent/ConcurrentSkipListMap"
            |"com/google/common/collect/ImmutableSortedSet"|"com/google/common/collect/ImmutableSortedSet$Builder"
            |"com/google/common/collect/ImmutableSortedMap"|"com/google/common/collect/ImmutableSortedMap$Builder"))
    }

    pub(crate) fn add_element(&mut self,collection:Value,item:Value,set:bool)->Result<bool>{
        if self.vm.heap.class(collection)?=="java/util/ArrayDeque"{
            let loader=self.field(collection,"libraryLoader");
            if loader!=Value::Null{self.add_class_url(self.object(loader)?.owner,loader,item)?;}
        }
        let index=if matches!(self.vm.heap.class(collection)?,"com/google/common/collect/MinMaxPriorityQueue"|"java/util/PriorityQueue"|"java/util/concurrent/PriorityBlockingQueue"){
            if item==Value::Null{return Err(Fault::null());}
            self.ordered_index(collection,item)?.unwrap_or_else(|i|i)
        }else if self.ordered(collection){
            match self.ordered_index(collection,item)?{
                Ok(_)=>return Ok(false),
                Err(i)=>i,
            }
        }else{
            if set&&self.collection_index(collection,item)?.is_some(){return Ok(false);}
            self.vm.heap.append_element(collection,item)?;
            return Ok(true)
        };
        self.vm.heap.reserve(size_of::<Value>())?;
        let maximum=self.field(collection,"maximumSize").int().unwrap_or(i32::MAX) as usize;
        let values=self.vm.heap.values_mut(collection)?;
        values.insert(index,item);
        if values.len()>maximum{return Ok(values.pop()!=Some(item));}
        Ok(true)
    }

    pub fn map_put(&mut self, map: Value, key: Value, value: Value) -> Result<Value> {
        let index=if self.ordered(map){
            match self.ordered_index(map,key)?{
                Ok(i)=>Some(i),
                Err(i)=>{
                    self.vm.heap.reserve(size_of::<(Value,Value)>())?;
                    self.pairs_mut(map)?.insert(i,(key,value));
                    return Ok(Value::Null)
                }
            }
        }else{self.collection_index(map,key)?};
        self.vm.heap.put_pair(map,index,key,value)
    }

    pub(super) fn entry(&mut self,key:Value,value:Value)->Result<Value>{
        let entry = self.allocate("java/util/Map$Entry", Data::Empty)?;
        self.put(entry, "key", key)?;
        self.put(entry, "value", value)?;
        Ok(entry)
    }

    fn refresh_map_view(&mut self,view:Value,map:Value,mode:i32)->Result<()>{
        self.sync_linked_map(map,false)?;
        let size=self.pairs(map)?.len();
        self.charge(size)?;
        self.vm.heap.reserve(size.saturating_sub(self.vm.heap.values(view)?.len())*size_of::<Value>())?;
        let entries=self.pairs(map)?;
        let items=match mode{
            1=>entries.iter().map(|pair|pair.0).collect(),
            2=>entries.iter().map(|pair|pair.1).collect(),
            _=>{
                let mut items=Vec::with_capacity(entries.len());
                for (key,value) in entries.to_vec(){
                    let entry=self.entry(key,value)?;
                    self.put(entry,"entryMap",map)?;
                    items.push(entry);
                }
                items
            }
        };
        *self.vm.heap.values_mut(view)?=items;
        Ok(())
    }

    fn sync_attachment_map(&mut self,map:Value,attachment:Value,write:bool)->Result<()>{
        let current=self.virtual_call(attachment,"getPermissions","()Ljava/util/Map;",&[])?;
        if !write{
            let entries=self.pairs(current)?.to_vec();
            *self.pairs_mut(map)?=entries;
            return Ok(());
        }
        for (key,_) in self.pairs(current)?.to_vec(){
            if !self.pairs(map)?.iter().any(|&(other,_)|self.equal(key,other)){
                self.virtual_call(attachment,"unsetPermission","(Ljava/lang/String;)V",&[key])?;
            }
        }
        for (key,value) in self.pairs(map)?.to_vec(){
            if !self.pairs(current)?.iter().any(|&(other,old)|self.equal(key,other)&&self.equal(value,old)){
                let enabled=self.adapt(value,"Z")?;
                self.virtual_call(attachment,"setPermission","(Ljava/lang/String;Z)V",&[key,enabled])?;
            }
        }
        Ok(())
    }

    fn sync_linked_map(&mut self,map:Value,write:bool)->Result<()>{
        let source=self.field(map,"persistentSource");
        let cache=self.field(map,"cacheSource");
        let keys=self.field(map,"keySource");
        if keys!=Value::Null{
            let function=self.field(map,"valueFunction");
            let items=self.iterable_items(keys)?;
            if write{
                for key in items{
                    if self.collection_index(map,key)?.is_none(){self.virtual_call(keys,"remove","(Ljava/lang/Object;)Z",&[key])?;}
                }
            }else{
                let mut entries=Vec::with_capacity(items.len());
                for key in items{
                    let value=self.virtual_call(function,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;
                    entries.push((key,value));
                }
                self.vm.heap.reserve(entries.len().saturating_sub(self.pairs(map)?.len())*size_of::<(Value,Value)>())?;
                *self.pairs_mut(map)?=entries;
            }
        }else if cache!=Value::Null{
            self.sync_cache_view(map,cache,write)?;
        }else if self.field(map,"rangeSource")!=Value::Null{
            self.sync_range_map(map,write)?;
        }else if source!=Value::Null{
            self.sync_persistent_map(map,source,write)?;
        }else if let attachment=self.field(map,"permissionAttachment")&&attachment!=Value::Null{
            self.sync_attachment_map(map,attachment,write)?;
        }else if self.field(map,"commandView").truth(){
            self.sync_command_map(map,write)?;
        }
        Ok(())
    }

    fn map_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let keys=self.field(this,"keySource");
        if keys!=Value::Null{
            match m.name{
                "size"|"isEmpty"|"clear"=>return self.virtual_call(keys,m.name,m.descriptor,args).map(Some),
                "get"|"containsKey"|"getOrDefault"|"remove" if m.name!="remove"||args.len()==1=>{
                    let key=arg(args,0)?;
                    let exists=self.virtual_call(keys,if m.name=="remove"{"remove"}else{"contains"},"(Ljava/lang/Object;)Z",&[key])?;
                    if m.name=="containsKey"{return Ok(Some(exists));}
                    if !exists.truth(){return Ok(Some(args.get(1).copied().unwrap_or_default()));}
                    return self.virtual_call(self.field(this,"valueFunction"),"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[key]).map(Some);
                }
                "put"|"putAll"|"putIfAbsent"|"replace"|"replaceAll"|"compute"|"computeIfAbsent"|"computeIfPresent"|"merge"=>return Err(Fault::new("java/lang/UnsupportedOperationException","computed map value")),
                _=>()
            }
        }else if self.field(this,"cacheSource")==Value::Null&&self.field(this,"rangeSource")==Value::Null&&self.field(this,"persistentSource")==Value::Null&&self.field(this,"permissionAttachment")==Value::Null&&!self.field(this,"commandView").truth(){
            return self.map_operation(m,this,args)
        }
        self.sync_linked_map(this,false)?;
        let result=self.map_operation(m,this,args)?;
        if matches!(m.name,"clear"|"put"|"putAll"|"putIfAbsent"|"remove"|"replace"|"replaceAll"|"compute"|"computeIfAbsent"|"computeIfPresent"|"pollFirstEntry"|"pollLastEntry"|"merge"){
            self.sync_linked_map(this,true)?;
        }
        Ok(result)
    }

    fn map_operation(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let m=if m.name=="contains"&&matches!(m.class,"java/util/Hashtable"|"java/util/Properties"|"java/util/concurrent/ConcurrentHashMap"){
            Member::new(m.class,"containsValue",m.descriptor)
        }else{m};
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let second = || arg(args, 1);
        if (self.field(this,"abstractView").truth() || !matches!(self.object(this)?.data,Data::Map(_)))
            && matches!(m.name,"size"|"isEmpty"|"get"|"getOrDefault"|"containsKey"|"containsValue"|"values"|"keySet"|"forEach"){
            if matches!(m.name,"size"|"isEmpty"){
                let entries=self.virtual_call(this,"entrySet","()Ljava/util/Set;",&[])?;
                return self.virtual_call(entries,m.name,m.descriptor,&[]).map(Some);
            }
            let items=self.map_items(this)?;
            let view=self.allocate("java/util/LinkedHashMap",Data::Map(items))?;
            return self.map_operation(m,view,args);
        }
        if m.name=="computeIfAbsent"{
            let key=first()?;
            let old=self.invoke(Member::new("java/util/Map","get","(Ljava/lang/Object;)Ljava/lang/Object;"),Some(this),&[key],false)?;
            if old!=Null{return Ok(Some(old));}
            let next=self.apply_fn(second()?,key)?;
            if next!=Null{
                self.invoke(Member::new("java/util/Map","put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"),Some(this),&[key,next],false)?;
            }
            return Ok(Some(next))
        }
        let index = if !args.is_empty()&&!matches!(m.name,"put"|"putAll"|"setProperty"|"containsValue"|"forEach"|"replaceAll"){
            self.collection_index(this,first()?)?
        }else{None};
        let map=self.pairs(this)?;
        let existing = index.map(|i| map[i].1);
        let value = match m.name {
            "putAndMoveToFirst"|"putAndMoveToLast"|"getAndMoveToFirst"|"getAndMoveToLast"=>{
                let pos=index.unwrap_or(map.len());
                if m.name.starts_with("put"){
                    self.vm.heap.put_pair(this,index,first()?,second()?)?;
                }else if index.is_none(){
                    return Ok(Some(Null));
                }
                let entries=self.pairs_mut(this)?;
                if m.name.ends_with("First"){entries[..=pos].rotate_right(1);}else{entries[pos..].rotate_left(1);}
                existing.unwrap_or(Null)
            }
            "removeFirst"|"removeLast"=>{
                if map.is_empty(){return Err(Fault::new("java/util/NoSuchElementException","empty map"));}
                let pos=if m.name=="removeFirst"{0}else{map.len()-1};
                self.pairs_mut(this)?.remove(pos).1
            }
            "firstKey"|"lastKey"|"firstEntry"|"lastEntry"|"pollFirstEntry"|"pollLastEntry"=>{
                let first=matches!(m.name,"firstKey"|"firstEntry"|"pollFirstEntry");
                let entry=if first{map.first()}else{map.last()};
                if let Some(&(key,value))=entry{
                    if m.name.starts_with("poll"){
                        let pos=if first{0}else{map.len()-1};
                        self.pairs_mut(this)?.remove(pos);
                    }
                    if m.name.ends_with("Entry"){self.entry(key,value)?}else{key}
                }else if m.name.ends_with("Entry"){Null}
                else{return Err(Fault::new("java/util/NoSuchElementException","empty map"));}
            }
            "headMap"|"tailMap"|"subMap"=>self.range_map(this,m.name,args)?,
            "floorKey"|"ceilingKey"|"lowerKey"|"higherKey"|"floorEntry"|"ceilingEntry"|"lowerEntry"|"higherEntry"=>{
                let selected=self.neighbor_index(this,first()?,m.name)?;
                if let Some(&(key,value))=selected.and_then(|n|self.pairs(this).ok()?.get(n)){
                    if m.name.ends_with("Entry"){self.entry(key,value)?}else{key}
                }else{Null}
            }
            "mappingCount"=>Value::Long(map.len() as i64),
            "size" => Int(map.len() as i32),
            "isEmpty" => map.is_empty().into(),
            "containsKey" => index.is_some().into(),
            "containsValue"=>{
                let values=map.iter().map(|&(_,v)|v).collect::<Vec<_>>();
                let mut found=false;
                for value in values{if self.java_equals(first()?,value)?{found=true;break;}}
                found.into()
            }
            "get" | "getProperty" => existing.or_else(|| args.get(1).copied()).unwrap_or_default(),
            "getOrDefault" => existing.unwrap_or(second()?),
            "put" | "setProperty" => self.map_put(this, first()?, second()?)?,
            "putAll" => {
                for (key, value) in self.map_items(first()?)? {
                    self.map_put(this, key, value)?;
                }
                Null
            }
            "putIfAbsent" => match existing {
                Some(v) if v != Null => v,
                _ => self.map_put(this, first()?, second()?)?,
            }
            "compute"|"computeIfPresent"|"merge"=>{
                let key=first()?;
                let old=existing.unwrap_or_default();
                if old==Null && m.name=="computeIfPresent" {return Ok(Some(Null));}
                let (function,values)=if m.name=="merge" {
                    let v=second()?;
                    if v==Null{return Err(Fault::null());}
                    if old==Null {self.map_put(this,key,v)?;return Ok(Some(v));}
                    (arg(args,2)?,[old,v])
                }else{(second()?,[key,old])};
                let size=map.len();
                let value=self.virtual_call(function,"apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&values)?;
                if size!=self.pairs(this)?.len(){return Err(Fault::new("java/util/ConcurrentModificationException","map modified during computation"));}
                if value!=Null {self.map_put(this,key,value)?;}
                else if let Some(i)=index {self.pairs_mut(this)?.remove(i);}
                value
            }
            "replace"=>{
                let matched=existing.is_some()&&(args.len()==2||self.equal(existing.unwrap_or_default(),second()?));
                if matched {self.map_put(this,first()?,arg(args,if args.len()==3{2}else{1})?)?;}
                if m.result()=="Z" {matched.into()}else{existing.unwrap_or_default()}
            }
            "remove" => {
                let remove = index.is_some() && (args.len() < 2 || self.equal(existing.unwrap_or_default(), second()?));
                if remove { self.pairs_mut(this)?.remove(index.ok_or_else(index_error)?); }
                if m.result() == "Z" { remove.into() } else { existing.unwrap_or_default() }
            }
            "clear" => {
                self.pairs_mut(this)?.clear();
                Null
            }
            "keys"|"elements"=>self.enumeration(map.iter().map(|&(key,value)|if m.name=="keys"{key}else{value}).collect())?,
            "keySet" | "stringPropertyNames" | "values" | "entrySet" => {
                let mode=match m.name{"values"=>2,"entrySet"=>3,_=>1};
                let view=if mode==2{self.list(Vec::new())?}
                    else if mode==1&&self.vm.heap.class(this)?=="java/util/concurrent/ConcurrentHashMap"{self.allocate(KEY_VIEW,Data::Values(Vec::new()))?}
                    else{self.set(Vec::new())?};
                self.put(view,"map",this)?;
                if m.name!="stringPropertyNames"{self.put(view,"mapView",Int(mode))?;}
                self.refresh_map_view(view,this,mode)?;
                view
            }
            "replaceAll"=>{
                let action=first()?;
                if action==Null{return Err(Fault::new("java/lang/NullPointerException","mapping function"));}
                let count=map.len();
                for (i,(key,value)) in map.to_vec().into_iter().enumerate(){
                    let next=self.virtual_call(action,"apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[key,value])?;
                    let entries=self.pairs_mut(this)?;
                    if count!=entries.len()||entries[i].0!=key{return Err(Fault::new("java/util/ConcurrentModificationException","map changed"));}
                    entries[i].1=next;
                }
                Null
            }
            "forEach" => {
                for (k, v) in map.to_vec() {
                    self.virtual_call(first()?, "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[k,v])?;
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn array_text(&mut self, value: Value, deep: bool, path: &mut Vec<Value>) -> Result<String> {
        if value == Value::Null { return Ok("null".into()); }
        if path.contains(&value) { return Ok("[...]".into()); }
        if path.len() > 64 { return Err(Fault::invalid("nested arrays exceed 64")); }
        path.push(value);
        let array = self.object(value)?;
        let ty = array.class.clone();
        let items = match &array.data {
            Data::Values(values) => values.clone(),
            Data::PackedArray(values)=>values.values()?,
            Data::Bytes(bytes) => bytes.iter().map(|&b| Value::Int(i32::from(b as i8))).collect(),
            _ => return Err(Fault::invalid("expected an array")),
        };
        let mut result = String::from("[");
        let desc = ty.strip_prefix('[').unwrap_or_default();
        for (index, item) in items.into_iter().enumerate() {
            if index != 0 { result.push_str(", "); }
            let part = if deep && self.vm.heap.class(item).is_ok_and(|name| name.starts_with('[')) {
                self.array_text(item, true, path)?
            } else { self.describe(item, desc)? };
            self.charge(part.len() + 1)?;
            result.push_str(&part);
        }
        path.pop();
        result.push(']');
        Ok(result)
    }

    fn iterator_item(&mut self,cursor:Value,index:i32)->Result<Value>{
        let item=self.vm.heap.values(cursor)?.get(index as usize).copied()
            .ok_or_else(||Fault::new("java/util/NoSuchElementException","iterator exhausted"))?;
        let inventory=self.field(cursor,"inventory");
        if inventory==Value::Null{return Ok(item);}
        self.virtual_call(inventory,"getItem","(I)Lorg/bukkit/inventory/ItemStack;",&[Value::Int(index)])
    }

    pub(crate) fn iterator_of(&mut self,items:Vec<Value>)->Result<Value>{
        self.cursor("java/util/Iterator",items)
    }

    fn enumeration_iterator(&mut self,enumeration:Value)->Result<Value>{
        if enumeration==Value::Null{return Err(Fault::null());}
        let iterator=self.new_object("java/util/Iterator")?;
        self.put(iterator,"enumeration",enumeration)?;
        Ok(iterator)
    }

    pub(super) fn enumeration(&mut self,items:Vec<Value>)->Result<Value>{
        self.cursor("java/util/Enumeration",items)
    }

    pub(super) fn cursor(&mut self,class:&str,items:Vec<Value>)->Result<Value>{
        let iterator=self.allocate(class,Data::Values(items))?;
        self.put(iterator,"cursor",Value::Int(0))?;
        Ok(iterator)
    }

    pub(super) fn forward_collection(&mut self,this:Value,m:Member<'_>,args:&[Value])->Result<Value>{
        let descriptor=self.text(self.field(this,"forwarding"))?.to_owned();
        let object=self.virtual_call(this,"delegate",&descriptor,&[])?;
        if object==this{return Err(Fault::new("java/lang/IllegalStateException","collection delegates to itself"));}
        self.virtual_call(object,m.name,m.descriptor,args)
    }

    fn set_from_map(&mut self,map:Value,m:Member<'_>,args:&[Value])->Result<Value>{
        let key=||arg(args,0);
        match m.name{
            "add"=>{
                let present=self.boxed("java/lang/Boolean",true.into())?;
                let old=self.virtual_call(map,"put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[key()?,present])?;
                Ok((old==Value::Null).into())
            }
            "addAll"=>{
                let mut changed=false;
                let add=Member::new("java/util/Set","add","(Ljava/lang/Object;)Z");
                for item in self.iterable_items(key()?)?{changed|=self.set_from_map(map,add,&[item])?.truth();}
                Ok(changed.into())
            }
            "remove"=>Ok((self.virtual_call(map,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key()?])?!=Value::Null).into()),
            "contains"=>self.virtual_call(map,"containsKey","(Ljava/lang/Object;)Z",&[key()?]),
            "isEmpty"|"size"|"clear"=>self.virtual_call(map,m.name,m.descriptor,args),
            _=>{
                let keys=self.virtual_call(map,"keySet","()Ljava/util/Set;",&[])?;
                self.virtual_call(keys,m.name,m.descriptor,args)
            }
        }
    }

    fn collection_operation(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let second = || arg(args, 1);
        let k = kind(m.class);
        if fastutil(m.class).is_some(){return self.specialized_collection(m,this,args,k);}
        if this!=Null && self.vm.heap.class(this).ok()==Some("net/minecraft/core/NonNullList")
            && let Some(value)=self.native_list(m,this,args)? {return Ok(Some(value));}
        if this!=Null&&self.field(this,"setMap")!=Null{
            return self.set_from_map(self.field(this,"setMap"),m,args).map(Some);
        }
        if this!=Null&&self.field(this,"forwarding")!=Null&&m.name!="<init>"{
            return self.forward_collection(this,m,args).map(Some);
        }
        if matches!(k,"Iterator"|"ListIterator") && m.name=="forEachRemaining" {
            let action=first()?;
            if action==Null{return Err(Fault::new("java/lang/NullPointerException","consumer"));}
            while self.virtual_call(this,"hasNext","()Z",&[])?.truth(){
                self.charge(1)?;
                let item=self.virtual_call(this,"next","()Ljava/lang/Object;",&[])?;
                self.virtual_call(action,"accept","(Ljava/lang/Object;)V",&[item])?;
            }
            return Ok(Some(Null));
        }
        if k=="Iterator"&&this!=Null&&self.vm.heap.class(this).ok()==Some(crate::api::RECIPE_ITERATOR){return Ok(None);}
        if k=="Iterator" && self.vm.heap.class(this).ok()==Some("com/google/common/collect/UnmodifiableIterator") && self.field(this,"delegate")!=Null{
            return self.unmodifiable_iterator(m,this,args);
        }
        if k=="Iterator" && this!=Null && self.field(this,"iteratorState")!=Null {
            return self.guava_iterator(m,this);
        }
        if this != Null && self.field(this,"immutable").truth()
            && matches!(m.name,"putAndMoveToFirst"|"putAndMoveToLast"|"getAndMoveToFirst"|"getAndMoveToLast"|"removeFirst"|"removeLast"|"add" | "addAll" | "set" | "clear" | "remove" | "removeAll" | "removeIf" | "put" | "putAll" | "replace" | "replaceAll" | "putIfAbsent" | "compute" | "computeIfAbsent" | "computeIfPresent" | "merge" | "retainAll") {
            return Err(Fault::new("java/lang/UnsupportedOperationException","immutable collection"));
        }
        if this!=Null&&let Int(mode)=self.field(this,"mapView"){
            let map=self.field(this,"map");
            self.refresh_map_view(this,map,mode)?;
            if matches!(m.name,"add"|"addAll"|"set"){
                return Err(Fault::new("java/lang/UnsupportedOperationException","cannot insert into map view"));
            }
            if matches!(m.name,"clear"|"remove"|"removeIf"|"removeAll"|"retainAll"){
                if self.field(map,"immutable").truth(){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable map"));}
                let items=self.vm.heap.values(this)?.to_vec();
                let mut deleted=Vec::new();
                for (i,item) in items.iter().copied().enumerate(){
                    let remove=match m.name{
                        "clear"=>true,
                        "remove"=>self.java_equals(first()?,item)?,
                        "removeIf"=>self.virtual_call(first()?,"test","(Ljava/lang/Object;)Z",&[item])?.truth(),
                        _=>self.virtual_call(first()?,"contains","(Ljava/lang/Object;)Z",&[item])?.truth()!=(m.name=="retainAll"),
                    };
                    if remove{deleted.push(i);if m.name=="remove"{break;}}
                }
                let changed=!deleted.is_empty();
                if self.pairs(map)?.len()!=items.len(){return Err(Fault::new("java/util/ConcurrentModificationException","map changed"));}
                for i in deleted.into_iter().rev(){self.pairs_mut(map)?.remove(i);}
                if changed{self.sync_linked_map(map,true)?;}
                return Ok(Some(if m.name=="clear"{Null}else{changed.into()}));
            }
        }
        if this!=Null&&self.field(this,"collectionSource")!=Null{
            return self.collection_operation(m,self.field(this,"collectionSource"),args);
        }
        let value = match (k, m.name) {
            ("Random" | "ThreadLocalRandom", "<init>") | ("Random", "setSeed")
                if m.name == "<init>" || m.descriptor == "(J)V" => {
                let seed = args.first().copied().map_or_else(
                    || super::numbers::random_unit().map(|v| (v * i64::MAX as f64) as i64), Value::long)?;
                self.put(this, "seed", Value::Long((seed ^ 0x5deece66d) & ((1 << 48) - 1)))?;
                Null
            }
            ("ThreadLocalRandom", "current") => {
                let rng = self.named(m.class, "current")?;
                if self.field(rng, "seed") == Null {
                    self.virtual_call(rng, "<init>", "()V", &[])?;
                }
                rng
            }
            ("Random" | "ThreadLocalRandom", "nextBytes") => {
                if self.vm.heap.class(this)?==super::random::RANDOM{return self.secure_random(m,this,args);}
                let array=first()?;
                let size=self.bytes(array)?.len();
                self.charge(size)?;
                for start in (0..size).step_by(4) {
                    let bytes=self.virtual_call(this,"nextInt","()I",&[])?.int()?.to_le_bytes();
                    self.write_slice(array,start,&bytes[..(size-start).min(4)])?;
                }
                Null
            }
            ("Random" | "ThreadLocalRandom", "nextInt" | "nextLong" | "nextDouble" | "nextFloat" | "nextBoolean") => {
                let secure=self.vm.heap.class(this)?==super::random::RANDOM;
                let mut next = |bits:u32| -> Result<i32> {
                    if secure{return self.secure_bits(this,bits);}
                    let seed = self.field(this, "seed").long()?;
                    let seed = seed.wrapping_mul(0x5deece66d).wrapping_add(11) & ((1 << 48) - 1);
                    self.put(this, "seed", Value::Long(seed))?;
                    Ok((seed >> (48 - bits)) as i32)
                };
                match m.name {
                    "nextLong" => Value::Long(super::random::bounded_long(args,||{
                        Ok((i64::from(next(32)?)<<32).wrapping_add(i64::from(next(32)?)))
                    })?),
                    "nextDouble" => Value::Double(((i64::from(next(26)?) << 27) + i64::from(next(27)?)) as f64
                        / (1u64 << 53) as f64),
                    "nextFloat" => Value::Float(next(24)? as f32 / (1u32 << 24) as f32),
                    "nextBoolean" => Int(next(1)?),
                    _ if args.is_empty() => Int(next(32)?),
                    _ => {
                        let start = if args.len() == 2 { first()?.int()? } else { 0 };
                        let bound = args[args.len()-1].int()?.checked_sub(start).filter(|&b| b > 0)
                            .ok_or_else(|| Fault::new("java/lang/IllegalArgumentException", "invalid random bound"))?;
                        let mut bits = next(31)?;
                        let value = if bound & (bound - 1) == 0 {
                            ((i64::from(bound) * i64::from(bits)) >> 31) as i32
                        } else {
                            while (bits - bits % bound).wrapping_add(bound - 1) < 0 { bits = next(31)?; }
                            bits % bound
                        };
                        Int(start + value)
                    }
                }
            }
            ("Map", "load") if m.class == "java/util/Properties" => {
                let bytes = self.remaining_bytes(first()?)?;
                let input = if m.descriptor.starts_with("(Ljava/io/InputStream;") {
                    calcite_java_core::properties::decode_latin1(&bytes)
                } else { String::from_utf8_lossy(&bytes).into_owned() };
                let properties = calcite_java_core::properties::parse(&input)
                    .map_err(|_| Fault::new("java/lang/IllegalArgumentException", "malformed Unicode escape"))?;
                for (key, value) in properties {
                    let key = self.string(key)?;
                    let value = self.string(value)?;
                    self.map_put(this, key, value)?;
                }
                Null
            }
            ("Map", "store") if m.class == "java/util/Properties" => {
                let entries = self.pairs(this)?.iter().map(|&(k,v)| {
                    Ok((self.text(k)?.to_owned(), self.text(v)?.to_owned()))
                }).collect::<Result<_>>()?;
                let bytes = m.descriptor.starts_with("(Ljava/io/OutputStream;");
                let date = jiff::Zoned::now().strftime("%a %b %d %H:%M:%S %Z %Y").to_string();
                let comment = self.text(second()?).unwrap_or_default();
                let text = calcite_java_core::properties::store(&entries, comment, &date, bytes);
                self.stream_write(first()?, text.as_bytes())?;
                self.stream_flush(first()?)?;
                Null
            }
            ("Map","propertyNames")=>{
                let keys=self.pairs(this)?.iter().map(|pair|pair.0).collect();
                self.enumeration(keys)?
            }
            ("Map", "stringPropertyNames") => {
                let values = self.pairs(this)?.iter().map(|(k, _)| *k).collect();
                self.set(values)?
            }
            ("Map"|"Set", "comparator")=>self.field(this,"comparator"),
            ("Map","newLinkedHashMap"|"newHashMap")=>{
                if first()?.int()?<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative size"));}
                self.allocate(m.class,Data::Map(Vec::new()))?
            }
            ("Map", "<init>") => {
                if m.class=="java/util/IdentityHashMap"&&self.vm.heap.class(this)?!=m.class{self.put(this,"identityKeys",true.into())?;}
                if m.class=="java/util/AbstractMap"{self.put(this,"abstractView",true.into())?;}
                if m.descriptor.starts_with("(Ljava/util/Comparator;"){self.put(this,"comparator",first()?)?;}
                let items = match args.first() {
                    Some(&v) if matches!(v, Value::Ref(_)) && matches!(self.object(v)?.data, Data::Map(_)) =>
                        self.map_items(v)?,
                    _ => Vec::new(),
                };
                if self.ordered(this){
                    self.object_mut(this)?.data=Data::Map(Vec::new());
                    for (key,value) in items{self.map_put(this,key,value)?;}
                }else{self.object_mut(this)?.data=Data::Map(items);}
                Null
            }
            ("Queue", "drainTo") => {
                let dest = first()?;
                if dest == this { return Err(Fault::new("java/lang/IllegalArgumentException","self drain")); }
                let n = args.get(1).map_or(Ok(i32::MAX),|v|v.int())?.max(0) as usize;
                let count = n.min(self.vm.heap.values(this)?.len());
                let items: Vec<_> = self.vm.heap.values_mut(this)?.drain(..count).collect();
                for item in items { self.virtual_call(dest,"add","(Ljava/lang/Object;)Z",&[item])?; }
                Int(count as i32)
            }
            ("List", "trimToSize") => {
                self.vm.heap.values_mut(this)?.shrink_to_fit();
                Null
            }
            ("List", "ensureCapacity") => {
                let capacity = first()?.int()?.max(0) as usize;
                let extra = capacity.saturating_sub(self.vm.heap.values(this)?.len());
                if extra > 0 && self.vm.heap.values_mut(this)?.capacity() < capacity {
                    self.vm.heap.reserve(extra.saturating_mul(size_of::<Value>()))?;
                    self.vm.heap.values_mut(this)?.reserve_exact(extra);
                }
                Null
            }
            ("List" | "Set" | "Queue" | "Collection", "<init>") => {
                if m.class.starts_with("java/util/Abstract"){self.put(this,"abstractView",true.into())?;}
                if matches!(m.class,"java/util/concurrent/ArrayBlockingQueue"|"java/util/concurrent/LinkedBlockingQueue"|"java/util/concurrent/LinkedBlockingDeque")&&m.descriptor.starts_with("(I"){
                    let capacity=first()?.int()?;
                    if capacity<=0{return Err(Fault::new("java/lang/IllegalArgumentException","queue capacity must be positive"));}
                    self.put(this,"capacity",Int(capacity))?;
                }
                let items = if m.descriptor.starts_with("(Ljava/util/Comparator;"){
                    self.put(this,"comparator",first()?)?;
                    Vec::new()
                }else if let Some(&v) = args.first() && matches!(v, Value::Ref(_)) {
                    self.iterable_items(v)?
                } else { Vec::new() };
                if m.descriptor.starts_with("(ILjava/util/Comparator;"){self.put(this,"comparator",second()?)?;}
                if matches!(self.vm.heap.class(this)?,"java/util/TreeSet"|"java/util/concurrent/ConcurrentSkipListSet"|"java/util/PriorityQueue"|"java/util/concurrent/PriorityBlockingQueue")&&!items.is_empty(){
                    self.object_mut(this)?.data=Data::Values(Vec::new());
                    for item in items{self.virtual_call(this,"add","(Ljava/lang/Object;)Z",&[item])?;}
                }else{self.object_mut(this)?.data = Data::Values(items);}
                Null
            }
            ("Set","ceiling"|"higher"|"floor"|"lower")=>{
                let index=self.neighbor_index(this,first()?,m.name)?;
                index.and_then(|i|self.vm.heap.values(this).ok()?.get(i).copied()).unwrap_or(Null)
            }
            ("Arrays","compare") if m.descriptor=="([I[I)I"=>{
                let (a,b)=(first()?,second()?);
                if a==b{Int(0)}else if a==Null{Int(-1)}else if b==Null{Int(1)}else{
                    let (a,b)=(self.vm.heap.values(a)?,self.vm.heap.values(b)?);
                    let mut result=a.len() as i32-b.len() as i32;
                    for (&x,&y) in a.iter().zip(b.iter()){
                        if x!=y{result=x.int()?.cmp(&y.int()?) as i32;break;}
                    }
                    Int(result)
                }
            }
            ("Arrays","hashCode"|"deepHashCode")=>Int(self.array_hash(first()?,m.name=="deepHashCode",0)?),
            ("Arrays","setAll"|"parallelSetAll")=>{
                let array=first()?;
                let generator=second()?;
                if generator==Null{return Err(Fault::null());}
                let (method,desc)=match self.vm.heap.class(array)?{
                    "[I"=>("applyAsInt","(I)I"),
                    "[J"=>("applyAsLong","(I)J"),
                    "[D"=>("applyAsDouble","(I)D"),
                    _=>("apply","(I)Ljava/lang/Object;"),
                };
                for index in 0..self.object(array)?.data.array_len()?{
                    let value=self.virtual_call(generator,method,desc,&[Int(index as i32)])?;
                    self.object_mut(array)?.data.array_set(index,value)?;
                }
                Null
            }
            ("Arrays","fill") => {
                let array = first()?;
                let value = *args.last().ok_or_else(index_error)?;
                let range = if args.len() == 4 {
                    Some(second()?.int()? as usize..arg(args,2)?.int()? as usize)
                } else { None };
                let n = match &mut self.object_mut(array)?.data {
                    Data::Bytes(data) => {
                        let indices = range.unwrap_or(0..data.len());
                        let slice = data.get_mut(indices).ok_or_else(index_error)?;
                        slice.fill(value.int()? as u8);
                        slice.len()
                    }
                    Data::PackedArray(data)=>data.fill(range.unwrap_or(0..data.len()),value)?,
                    Data::Values(data) => {
                        let indices = range.unwrap_or(0..data.len());
                        let slice = data.get_mut(indices).ok_or_else(index_error)?;
                        slice.fill(value);
                        slice.len()
                    }
                    _ => return Err(index_error()),
                };
                self.charge(n/8)?;
                Null
            }
            ("Arrays", "toString" | "deepToString") => {
                let result = self.array_text(first()?, m.name == "deepToString", &mut Vec::new())?;
                self.string(result)?
            }
            ("Arrays","equals"|"deepEquals") if args.len()==2=>self.arrays_equal(first()?,second()?,m.name=="deepEquals",0)?.into(),
            ("Arrays","copyOfRange" | "copyOf") => {
                let source = first()?;
                let from = if m.name == "copyOfRange" { second()?.int()? } else { 0 };
                let end_index = if m.name == "copyOfRange" { 2 } else { 1 };
                let end = arg(args,end_index)?.int()?;
                let n = end.checked_sub(from).filter(|n| *n >= 0)
                    .ok_or_else(|| Fault::new("java/lang/IllegalArgumentException","invalid array range"))?;
                let ty = if let Some(&t) = args.get(end_index+1) { self.text(t)? } else { self.vm.heap.class(source)? }.to_owned();
                let target = self.array(&ty,&[Int(n)])?;
                let start=from as usize;
                let available=self.object(source)?.data.array_len()?.checked_sub(start).ok_or_else(index_error)?;
                self.array_copy(source,start,target,0,available.min(n as usize))?;
                target
            }
            ("Set","of"|"copyOf"|"noneOf"|"allOf"|"complementOf"|"range") if m.class=="java/util/EnumSet"=>{
                let input=first()?;
                let mut items=match m.name{
                    "copyOf"|"complementOf"=>self.iterable_items(input)?,
                    "of"=>{
                        let mut values=Vec::new();
                        for (desc,&item) in m.arguments().zip(args){
                            if desc.starts_with('['){values.extend_from_slice(&self.vm.heap.values(item)?);}else{values.push(item);}
                        }
                        values
                    }
                    "range"=>vec![input,second()?],
                    _=>Vec::new()
                };
                let ty=if matches!(m.name,"allOf"|"noneOf"){input}
                    else if self.field(input,"enumType")!=Null{self.field(input,"enumType")}
                    else if let Some(&value)=items.first(){self.virtual_call(value,"getClass","()Ljava/lang/Class;",&[])?}
                    else{return Err(Fault::new("java/lang/IllegalArgumentException","Collection is empty"));};
                if matches!(m.name,"allOf"|"complementOf"|"range"){
                    let values=self.virtual_call(ty,"getEnumConstants","()[Ljava/lang/Object;",&[])?;
                    if values==Null{return Err(Fault::new("java/lang/ClassCastException",format!("{} is not an enum",self.text(ty)?)));}
                    let all=self.vm.heap.values(values)?;
                    if m.name=="range"{
                        let start=all.iter().position(|&v|v==input);
                        let end=all.iter().position(|&v|v==items[1]);
                        let Some((a,b))=start.zip(end).filter(|(a,b)|a<=b) else{return Err(Fault::new("java/lang/IllegalArgumentException","invalid enum range"));};
                        items=all[a..=b].to_vec();
                    }else{
                        let exclude=items.into_iter().map(Value::index).collect::<Result<std::collections::HashSet<_>>>()?;
                        items=all.iter().copied().filter(|v|v.index().is_ok_and(|id|!exclude.contains(&id))).collect();
                    }
                }else{
                    items.sort_by_key(|v|self.field(*v,"ordinal").int().unwrap_or_default());
                    items.dedup();
                }
                let set=self.allocate(m.class,Data::Values(items))?;
                self.put(set,"enumType",ty)?;
                set
            }
            ("Arrays","asList")=>{
                let parent=first()?;
                self.list_view(parent,0,self.vm.heap.values(parent)?.len(),true)?
            }
            ("List" | "Set" | "Arrays", "of" | "copyOf") => {
                let items = if m.name == "copyOf" || m.descriptor.starts_with("([") {
                    self.iterable_items(first()?)?
                } else { args.to_vec() };
                if k == "Set" { self.set(items)? } else { self.list(items)? }
            }
            ("Collections","disjoint"|"frequency")=>{
                let items=self.iterable_items(first()?)?;
                let other=arg(args,1)?;
                if m.name=="frequency"{
                    let mut count=0;
                    for item in items{count+=i32::from(self.java_equals(other,item)?);}
                    Int(count)
                }else{
                    let mut disjoint=true;
                    for item in items{
                        if self.virtual_call(other,"contains","(Ljava/lang/Object;)Z",&[item])?.truth(){disjoint=false;break;}
                    }
                    disjoint.into()
                }
            }
            ("Collections","reverse"|"swap"|"rotate"|"fill"|"shuffle")=>{
                let collection=first()?;
                if self.field(collection,"immutable").truth(){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable list"));}
                let n=self.vm.heap.values(collection)?.len();
                self.charge(n)?;
                if m.name=="shuffle"{
                    let rng=if let Some(&random)=args.get(1){random}else{
                        let random=self.new_object("java/util/Random")?;
                        self.collections(Member::new("java/util/Random","<init>","()V"),random,&[])?;
                        random
                    };
                    for i in (1..n).rev(){
                        let index=self.virtual_call(rng,"nextInt","(I)I",&[Int((i+1) as i32)])?.int()? as usize;
                        if index>i{return Err(Fault::invalid("random selection outside range"));}
                        self.vm.heap.values_mut(collection)?.swap(i,index);
                    }
                }else{
                    let list=self.vm.heap.values_mut(collection)?;
                    match m.name{
                        "reverse"=>list.reverse(),
                        "rotate" if n>0=>list.rotate_right(second()?.int()?.rem_euclid(n as i32) as usize),
                        "swap"=>{
                            let i=second()?.int()? as usize;
                            let j=arg(args,2)?.int()? as usize;
                            if i>=n||j>=n{return Err(Fault::new("java/lang/IndexOutOfBoundsException","swap index"));}
                            list.swap(i,j);
                        }
                        "fill"=>list.fill(second()?),
                        _=>{}
                    }
                }
                Null
            }
            ("Collections", "addAll") => {
                let mut changed = false;
                for v in self.vm.heap.values(second()?)?.to_vec() {
                    changed |= self.virtual_call(first()?,"add","(Ljava/lang/Object;)Z",&[v])?.truth();
                }
                changed.into()
            }
            ("Collections","emptyIterator")=>self.iterator_of(Vec::new())?,
            ("Collections","list")=>{
                let iterator=self.enumeration_iterator(first()?)?;
                let values=self.iterable_items(iterator)?;
                self.list(values)?
            }
            ("Enumeration","asIterator")=>self.enumeration_iterator(this)?,
            ("Iterator","hasNext"|"next") if self.field(this,"enumeration")!=Null=>{
                let (name,desc)=if m.name=="hasNext"{("hasMoreElements","()Z")}else{("nextElement","()Ljava/lang/Object;")};
                self.virtual_call(self.field(this,"enumeration"),name,desc,&[])?
            }
            ("Collections","enumeration")=>{
                let values=self.iterable_items(first()?)?;
                self.enumeration(values)?
            }
            ("Collections","emptyEnumeration")=>self.enumeration(Vec::new())?,
            ("Collections","emptyListIterator")=>self.cursor("java/util/ListIterator",Vec::new())?,
            ("Collections","emptyNavigableSet"|"emptySortedSet")=>{
                let set=self.allocate("java/util/TreeSet",Data::Values(Vec::new()))?;
                self.put(set,"immutable",true.into())?;
                set
            }
            ("Collections", "emptyList" | "emptyMap" | "emptySet") =>
                self.empty_collection(m.result())?,
            ("Collections", "singleton") => self.set(vec![first()?])?,
            ("Collections", "singletonList") => self.list(vec![first()?])?,
            ("Collections","nCopies")=>{
                let count=usize::try_from(first()?.int()?).map_err(|_|Fault::new("java/lang/IllegalArgumentException","List length is negative"))?;
                self.charge(count.saturating_mul(8))?;
                let list=self.list(vec![second()?;count])?;
                self.put(list,"immutable",true.into())?;
                list
            }
            ("Map","entry") => {
                let (k,v)=(first()?,second()?);
                if k==Null||v==Null{return Err(Fault::null());}
                self.entry(k,v)?
            }
            ("Map","ofEntries")=>{
                let map=self.empty_collection("Ljava/util/Map;")?;
                for entry in self.vm.heap.values(first()?)?.to_vec(){
                    let k=self.field(entry,"key");
                    let v=self.field(entry,"value");
                    if k==Null||v==Null{return Err(Fault::null());}
                    if self.map_put(map,k,v)?!=Null {return Err(Fault::new("java/lang/IllegalArgumentException","duplicate key"));}
                }
                self.put(map,"immutable",true.into())?;
                map
            }
            ("Map","copyOf") => {
                let pairs = self.map_items(first()?)?;
                let result = self.allocate("java/util/Map",Data::Map(pairs))?;
                self.put(result,"immutable",true.into())?;
                result
            }
            ("Collections", "singletonMap") | ("Map", "of") => {
                let map = self.empty_collection("Ljava/util/Map;")?;
                for pair in args.chunks_exact(2) { self.map_put(map, pair[0], pair[1])?; }
                map
            }
            ("Collections","unmodifiableCollection")=>{
                let source=first()?;
                if self.vm.heap.class(source)?=="java/util/Collections$UnmodifiableCollection"{return Ok(Some(source));}
                let view=self.new_object("java/util/Collections$UnmodifiableCollection")?;
                self.put(view,"collectionSource",source)?;
                self.put(view,"immutable",true.into())?;
                view
            }
            ("Collections","unmodifiableSequencedCollection"|"unmodifiableSequencedSet"|"unmodifiableSequencedMap" | "unmodifiableList" | "unmodifiableSet"
                | "unmodifiableMap" | "unmodifiableSortedMap" | "unmodifiableNavigableMap" | "unmodifiableSortedSet" | "unmodifiableNavigableSet"
                | "synchronizedMap" | "synchronizedCollection" | "synchronizedList" | "synchronizedSet"
                | "synchronizedSortedSet" | "synchronizedSortedMap" | "synchronizedNavigableSet" | "synchronizedNavigableMap") => {
                let source=first()?;
                if source==Null{return Err(Fault::null());}
                source
            }
            ("Collections","newSetFromMap")=>{
                let map=first()?;
                if !self.virtual_call(map,"isEmpty","()Z",&[])?.truth(){return Err(Fault::new("java/lang/IllegalArgumentException","map is non-empty"));}
                let set=self.new_object("java/util/Collections$SetFromMap")?;
                self.put(set,"setMap",map)?;
                set
            }
            ("Map","newKeySet")=>self.allocate(KEY_VIEW,Data::Values(Vec::new()))?,
            ("Map$Entry","<init>")=>{
                let (key,value)=if args.len()==1{
                    (self.virtual_call(first()?,"getKey","()Ljava/lang/Object;",&[])?,
                        self.virtual_call(first()?,"getValue","()Ljava/lang/Object;",&[])?)
                }else{(first()?,second()?)};
                self.put(this,"key",key)?;
                self.put(this,"value",value)?;
                Null
            }
            ("Map$Entry","setValue")=>{
                if self.field(this,"immutable").truth(){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable entry"));}
                if self.vm.heap.class(this)?.ends_with("SimpleImmutableEntry"){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable entry"));}
                let map=self.field(this,"entryMap");
                let old=if map!=Null{
                    if self.field(map,"immutable").truth(){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable map"));}
                    self.sync_linked_map(map,false)?;
                    let previous=self.map_put(map,self.field(this,"key"),first()?)?;
                    self.sync_linked_map(map,true)?;
                    previous
                }else{self.field(this,"value")};
                self.put(this,"value",first()?)?;
                old
            }
            ("Map$Entry", "getKey") => self.field(this, "key"),
            ("Map$Entry", "getValue") => self.field(this, "value"),
            ("Map", _) if this != Null => return self.map_method(m, this, args),
            ("ListIterator","hasPrevious")=>(self.field(this,"cursor").int()?>0).into(),
            ("ListIterator","previousIndex")=>Int(self.field(this,"cursor").int()?-1),
            ("ListIterator","nextIndex")=>self.field(this,"cursor"),
            ("ListIterator","previous")=>{
                let index=self.field(this,"cursor").int()?-1;
                let value=self.iterator_item(this,index)?;
                self.put(this,"cursor",Int(index))?;
                self.put(this,"last",Int(index))?;
                value
            }
            ("ListIterator","set") if self.field(this,"inventory")!=Null=>{
                let slot=self.field(this,"last");
                if slot==Null{return Err(Fault::new("java/lang/IllegalStateException","no current item"));}
                self.virtual_call(self.field(this,"inventory"),"setItem","(ILorg/bukkit/inventory/ItemStack;)V",&[slot,first()?])?
            }
            ("ListIterator","add"|"set")=>{
                let source=self.field(this,"source");
                if source==Null||self.field(source,"immutable").truth(){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable iterator"));}
                let value=first()?;
                let add=m.name=="add";
                let index=self.field(this,if add{"cursor"}else{"last"}).int().map_err(|_|Fault::new("java/lang/IllegalStateException","no current element"))? as usize;
                let n=self.vm.heap.values(this)?.len();
                if n!=self.vm.heap.values(source)?.len()||index>n||!add&&index==n{
                    return Err(Fault::new("java/util/ConcurrentModificationException","collection changed"));
                }
                if add {self.vm.heap.reserve(2*size_of::<Value>())?;}
                for target in [source,this] {
                    let items=self.vm.heap.values_mut(target)?;
                    if add {items.insert(index,value);}else{items[index]=value;}
                }
                if add {self.put(this,"cursor",Int(index as i32+1))?;self.put(this,"last",Null)?;}
                Null
            }
            ("Iterator" | "ListIterator" | "Enumeration", "hasNext" | "hasMoreElements") => {
                let items = self.vm.heap.values(this)?;
                ((self.field(this, "cursor").int()? as usize) < items.len()).into()
            }
            ("Iterator" | "ListIterator" | "Enumeration", "next" | "nextElement" | "nextInt" | "nextLong" | "nextDouble") => {
                let n = self.field(this, "cursor").int()?;
                let item=self.iterator_item(this,n)?;
                self.put(this, "cursor", Int(n + 1))?;
                self.put(this, "last",Int(n))?;
                if m.name=="next"&&self.vm.heap.class(this)?.starts_with("java/util/PrimitiveIterator$"){
                    self.adapt(item,"Ljava/lang/Object;")?
                }else{item}
            }
            ("Iterator" | "ListIterator","remove") => {
                let i = self.field(this,"last").int().map_err(|_|Fault::new("java/lang/IllegalStateException","no recent next"))?;
                let source = self.field(this,"source");
                if source == Null || self.field(source,"immutable").truth() { return Err(Fault::new("java/lang/UnsupportedOperationException","immutable iterator")); }
                if self.vm.heap.values(this)?.len() != self.vm.heap.values(source)?.len() {
                    return Err(Fault::new("java/util/ConcurrentModificationException","collection changed"));
                }
                let source_index = if self.field(this, "descending").truth() {
                    self.vm.heap.values(this)?.len()-1-i as usize
                } else { i as usize };
                let map = self.field(source,"map");
                if map != Null {
                    if self.pairs(map)?.len() != self.vm.heap.values(source)?.len() {
                        return Err(Fault::new("java/util/ConcurrentModificationException","map changed"));
                    }
                    self.pairs_mut(map)?.remove(source_index);
                    self.sync_linked_map(map,true)?;
                }
                self.vm.heap.values_mut(source)?.remove(source_index);
                self.vm.heap.values_mut(this)?.remove(i as usize);
                self.put(this,"last",Null)?;
                self.put(this,"cursor",Int(i))?;
                Null
            }
            ("Optional", "empty" | "ofNullable" | "of") => {
                if m.name == "of" && first()? == Null { return Err(Fault::null()); }
                self.boxed(m.class, args.first().copied().unwrap_or_default())?
            }
            ("Optional", "isPresent" | "isEmpty") => ((self.field(this, "value") == Null) == (m.name == "isEmpty")).into(),
            ("Optional", "get" | "getAsInt" | "getAsDouble" | "getAsLong" | "orElse" | "orElseGet" | "orElseThrow") => {
                let inner = self.field(this, "value");
                if inner != Null { inner } else if m.name == "orElse" { first()? }
                else if m.name == "orElseGet" { self.virtual_call(first()?, "get", "()Ljava/lang/Object;", &[])? }
                else if m.name=="orElseThrow"&&!args.is_empty(){
                    let error=self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?;
                    return Err(self.throwable(error)?)
                }else { return Err(Fault::new("java/util/NoSuchElementException", "empty Optional")); }
            }
            ("Optional", "or") => {
                if self.field(this,"value") != Null { this } else { self.virtual_call(first()?, "get", "()Ljava/lang/Object;", &[])? }
            }
            ("Optional", "flatMap") => {
                let inner = self.field(this,"value");
                if inner == Null { this } else { self.apply_fn(first()?,inner)? }
            }
            ("Optional","stream")=>{
                let inner=self.field(this,"value");
                self.value_stream(reference_type(m.result()).ok_or_else(||Fault::missing(&m))?,if inner==Null{Vec::new()}else{vec![inner]})?
            }
            ("Optional","ifPresent"|"ifPresentOrElse")=>{
                let inner=self.field(this,"value");
                if inner!=Null{
                    let descriptor=match m.class{
                        "java/util/OptionalInt"=>"(I)V",
                        "java/util/OptionalLong"=>"(J)V",
                        "java/util/OptionalDouble"=>"(D)V",
                        _=>"(Ljava/lang/Object;)V"
                    };
                    self.virtual_call(first()?,"accept",descriptor,&[inner])?;
                }else if m.name=="ifPresentOrElse"{self.virtual_call(arg(args,1)?,"run","()V",&[])?;}
                Null
            }
            ("Optional", "map" | "filter") => {
                let inner = self.field(this, "value");
                match (m.name, inner != Null) {
                    (_, false) => this,
                    ("map", true) => {
                        let mapped = self.virtual_call(first()?, "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", &[inner])?;
                        self.boxed(m.class, mapped)?
                    }
                    (_, true) => {
                        let keep = self.virtual_call(first()?, "test", "(Ljava/lang/Object;)Z", &[inner])?.truth();
                        if keep { this } else { self.boxed(m.class, Null)? }
                    }
                }
            }
            ("List" | "Queue" | "Iterable" | "Collection" | "Set", _) if this != Null => {
                if self.field(this,"abstractView").truth() {
                    match m.name {
                        "getFirst"|"getLast"|"first"|"last"|"isEmpty"=>{
                            let size=self.virtual_call(this,"size","()I",&[])?.int()?;
                            if m.name=="isEmpty"{return Ok(Some((size==0).into()));}
                            if size==0{return Err(Fault::new("java/util/NoSuchElementException","empty collection"));}
                            let index=if matches!(m.name,"getFirst"|"first"){0}else{size-1};
                            return self.virtual_call(this,"get","(I)Ljava/lang/Object;",&[Int(index)]).map(Some);
                        }
                        "iterator"|"listIterator"|"descendingIterator"=>{
                            if let Some(items)=self.abstract_list(this)?{
                                let view=self.list(items)?;
                                let iterator=self.collections(Member::new("java/util/List",m.name,m.descriptor),view,args)?;
                                if let Some(iter)=iterator{self.put(iter,"source",this)?;}
                                return Ok(iterator);
                            }
                        }
                        "toArray"|"contains"|"indexOf"|"lastIndexOf"=>{
                            let values=self.iterable_items(this)?;
                            let view=self.list(values)?;
                            return self.collections(Member::new("java/util/List",m.name,m.descriptor),view,args);
                        }
                        _=>{}
                    }
                }
                if m.class=="java/util/LinkedHashSet"&&matches!(self.object(this)?.data,Data::Empty){
                    self.object_mut(this)?.data=Data::Values(Vec::new());
                }
                let Ok(list)=self.vm.heap.values(this) else {
                    if m.name=="forEach"{
                        let action=first()?;
                        for value in self.iterable_items(this)? {
                            self.virtual_call(action,"accept","(Ljava/lang/Object;)V",&[value])?;
                        }
                        return Ok(Some(Null));
                    }
                    return Ok(None);
                };
                match m.name {
                    "size" => Int(list.len() as i32),
                    "isEmpty"|"empty" => list.is_empty().into(),
                    "subSet"|"headSet"|"tailSet" if k=="Set"=>self.range_map(this,m.name,args)?,
                    "clear" => { self.vm.heap.values_mut(this)?.clear(); Null }
                    "reversed" if k=="List"=>self.reversed_list(this)?,
                    "removeRange" if k=="List"=>{
                        let start=first()?.int()? as usize;
                        let end=arg(args,1)?.int()? as usize;
                        if start>end||end>list.len(){return Err(index_error());}
                        self.vm.heap.values_mut(this)?.drain(start..end);
                        Null
                    }
                    "descendingSet" if k=="Set"=>{
                        if self.field(this,"reversed").truth(){return Ok(Some(self.field(this,"sliceParent")));}
                        let view=self.reversed_view(this,"java/util/TreeSet")?;
                        let comparator=self.field(this,"comparator");
                        let reversed=self.invoke(Member::new("java/util/Collections","reverseOrder","(Ljava/util/Comparator;)Ljava/util/Comparator;"),None,&[comparator],false)?;
                        self.put(view,"comparator",reversed)?;
                        view
                    }
                    "subList" => {
                        let start=first()?.int()? as usize;
                        let end=arg(args,1)?.int()? as usize;
                        if start>end{return Err(Fault::new("java/lang/IllegalArgumentException","invalid list range"));}
                        self.list_view(this,start,end,false)?
                    }
                    "copyInto"=>{
                        let n=list.len();
                        let source=self.allocate("[Ljava/lang/Object;",Data::Values(list.to_vec()))?;
                        self.array_copy(source,0,first()?,0,n)?;
                        Null
                    }
                    "elements" if m.class=="java/util/Vector"=>self.enumeration(list.to_vec())?,
                    "elementAt" => *list.get(first()?.int()? as usize).ok_or_else(||Fault::new("java/lang/ArrayIndexOutOfBoundsException","vector index"))?,
                    "get" => *list.get(first()?.int()? as usize).ok_or_else(index_error)?,
                    "remainingCapacity" if k=="Queue"=>Int(self.field(this,"capacity").int().unwrap_or(i32::MAX)-list.len() as i32),
                    "take"|"takeFirst"|"takeLast"|"poll"|"pollFirst"|"pollLast" if k=="Queue"&&(!args.is_empty()||m.name.starts_with("take"))=>{
                        let delay=if args.is_empty(){None}else{Some(crate::api::scheduler::time_ticks(self.text(arg(args,1)?)?,first()?.long()?)?)};
                        let count=self.await_queue(this,delay)?;
                        if count==0{Null}else{self.vm.heap.values_mut(this)?.remove(if m.name.ends_with("Last"){count-1}else{0})}
                    }
                    "poll" | "pollFirst" | "pollLast" | "pop" | "removeFirst" | "removeLast" | "remove" if args.is_empty() => {
                        if list.is_empty() {
                            if m.name.starts_with("poll") { Null } else { return Err(Fault::new("java/util/NoSuchElementException","empty deque")); }
                        } else {
                            let i = if m.name.ends_with("Last") { list.len()-1 } else { 0 };
                            self.vm.heap.values_mut(this)?.remove(i)
                        }
                    }
                    "containsAll"=>{
                        let mut found=true;
                        for item in self.iterable_items(first()?)?{
                            if !self.virtual_call(this,"contains","(Ljava/lang/Object;)Z",&[item])?.truth(){found=false;break;}
                        }
                        found.into()
                    }
                    "removeAll"|"retainAll"=>{
                        let n=list.len();
                        let mut kept=Vec::new();
                        for item in list.to_vec(){
                            if self.virtual_call(first()?,"contains","(Ljava/lang/Object;)Z",&[item])?.truth()==(m.name=="retainAll"){kept.push(item);}
                        }
                        let changed=n!=kept.len();
                        *self.vm.heap.values_mut(this)?=kept;
                        changed.into()
                    }
                    "replaceAll" if k=="List"=>{
                        let function=first()?;
                        let n=list.len();
                        for (i,value) in list.to_vec().into_iter().enumerate(){
                            let next=self.virtual_call(function,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[value])?;
                            let items=self.vm.heap.values_mut(this)?;
                            if items.len()!=n{return Err(Fault::new("java/util/ConcurrentModificationException","list changed"));}
                            items[i]=next;
                        }
                        Null
                    }
                    "removeIf" => {
                        let original = list.to_vec();
                        let mut kept = Vec::with_capacity(original.len());
                        for &item in &original {
                            if !self.virtual_call(first()?,"test","(Ljava/lang/Object;)Z",&[item])?.truth() { kept.push(item); }
                        }
                        let changed = kept.len() != original.len();
                        *self.vm.heap.values_mut(this)? = kept;
                        changed.into()
                    }
                    "element"|"firstElement"|"lastElement"|"getFirst"|"getLast"|"first"|"last" if list.is_empty()=>return Err(Fault::new("java/util/NoSuchElementException","empty collection")),
                    "element" | "firstElement" | "first" | "getFirst" | "peek" | "peekFirst" => list.first().copied().unwrap_or_default(),
                    "lastElement" | "last" | "getLast" | "peekLast" => list.last().copied().unwrap_or_default(),
                    "lastIndexOf"=>{
                        let item=first()?;
                        let mut index=-1;
                        for i in (0..list.len()).rev(){
                            let value=self.vm.heap.values(this)?.get(i).copied().ok_or_else(index_error)?;
                            if self.java_equals(item,value)?{index=i as i32;break;}
                        }
                        Int(index)
                    }
                    "contains" | "indexOf" => {
                        let item = first()?;
                        let index = self.collection_index(this,item)?;
                        if m.name == "indexOf" { Int(index.map_or(-1, |i| i as i32)) } else { index.is_some().into() }
                    }
                    "set" => {
                        let v = self.vm.heap.values_mut(this)?.get_mut(first()?.int()? as usize)
                            .ok_or_else(index_error)?;
                        std::mem::replace(v, second()?)
                    }
                    "add"|"offer" if self.vm.heap.class(this)?=="com/google/common/collect/EvictingQueue"=>{
                        let item=first()?;
                        if item==Null{return Err(Fault::null());}
                        let capacity=self.field(this,"capacity").int()? as usize;
                        if capacity!=0 {
                            if list.len()>=capacity {self.vm.heap.values_mut(this)?.remove(0);}
                            self.add_element(this,item,false)?;
                        }
                        true.into()
                    }
                    "add"|"addFirst"|"addLast"|"offer"|"offerFirst"|"offerLast" if k=="Queue"&&list.len()>=self.field(this,"capacity").int().unwrap_or(i32::MAX) as usize=>{
                        if !m.name.starts_with("offer"){return Err(Fault::new("java/lang/IllegalStateException","queue full"));}
                        false.into()
                    }
                    "put"|"putFirst"|"putLast" if k=="Queue"=>{
                        let item=first()?;
                        if item==Null{return Err(Fault::null());}
                        let full=list.len()>=self.field(this,"capacity").int().unwrap_or(i32::MAX) as usize;
                        self.check_interrupted()?;
                        if full{return Err(self.pause_worker(1,true));}
                        if m.name=="putFirst"{self.vm.heap.values_mut(this)?.insert(0,item);}
                        else{self.add_element(this,item,false)?;}
                        Null
                    }
                    "addFirst" | "offerFirst" | "push" if k == "Queue" || (k == "List" && m.name == "addFirst") => {
                        self.vm.heap.reserve(size_of::<Value>())?;
                        self.vm.heap.values_mut(this)?.insert(0,first()?);
                        if m.result() == "Z" { true.into() } else { Null }
                    }
                    "addIfAbsent" if k=="List"=>self.add_element(this,first()?,true)?.into(),
                    "addAllAbsent" if k=="List"=>{
                        let mut count=0;
                        for item in self.vm.heap.values(first()?)?.to_vec(){
                            count+=i32::from(self.add_element(this,item,true)?);
                        }
                        Int(count)
                    }
                    "add" | "addElement" | "addLast" | "offer" | "offerLast" | "push" => {
                        let item = first()?;
                        if args.len() == 2 {
                            let index = item.int()? as usize;
                            if index > list.len() { return Err(index_error()); }
                            self.vm.heap.values_mut(this)?.insert(index, second()?);
                            Null
                        }else{
                            let set=self.is_set(this)?;
                            let added=self.add_element(this,item,set)?;
                            if m.result()=="V"{Null}else{added.into()}
                        }
                    }
                    "remove" if m.descriptor.starts_with("(I") => {
                        let index = first()?.int()? as usize;
                        if index >= list.len() { return Err(index_error()); }
                        self.vm.heap.values_mut(this)?.remove(index)
                    }
                    "remove" | "removeElement" => {
                        let item = first()?;
                        let index = self.collection_index(this,item)?;
                        if let Some(i) = index { self.vm.heap.values_mut(this)?.remove(i); }
                        index.is_some().into()
                    }
                    "addAll" if args.len()==2=>{
                        let index=first()?.int()? as usize;
                        if index>list.len(){return Err(Fault::new("java/lang/IndexOutOfBoundsException","list insertion index"));}
                        let items=self.iterable_items(second()?)?;
                        let changed=!items.is_empty();
                        self.vm.heap.reserve(items.len()*size_of::<Value>())?;
                        self.vm.heap.values_mut(this)?.splice(index..index,items);
                        changed.into()
                    }
                    "addAll" => {
                        let mut changed=false;
                        for item in self.iterable_items(first()?)?{
                            changed|=self.virtual_call(this, "add", "(Ljava/lang/Object;)Z", &[item])?.truth();
                        }
                        changed.into()
                    }
                    "iterator" | "listIterator" | "descendingIterator" => {
                        let mut items = list.to_vec();
                        let descending = m.name == "descendingIterator";
                        if descending { items.reverse(); }
                        let start=args.first().copied().map_or(Ok(0),Value::int)?;
                        if start<0||start as usize>items.len(){return Err(Fault::new("java/lang/IndexOutOfBoundsException","iterator start"));}
                        let kind=if m.name=="listIterator"{"java/util/ListIterator"}else{"java/util/Iterator"};
                        let iterator = self.allocate(kind, Data::Values(items))?;
                        if descending { self.put(iterator,"descending",true.into())?; }
                        self.put(iterator,"source",this)?;
                        self.put(iterator, "cursor", Int(start))?;
                        iterator
                    }
                    "toArray" => self.typed_array(m,args,list.to_vec(),false)?,
                    _ => return Ok(None),
                }
            }
            ("System", "arraycopy") => {
                let source = first()?;
                let target = arg(args, 2)?;
                let from = second()?.int()? as usize;
                let to = arg(args, 3)?.int()? as usize;
                let length = arg(args, 4)?.int()? as usize;
                self.array_copy(source,from,target,to,length)?;
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
