use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::arg;

pub(super) fn supported(kind:&str)->bool {
    matches!(kind,"MultimapBuilder"|"MultimapBuilder$MultimapBuilderWithKeys"|"MultimapBuilder$ListMultimapBuilder"
        |"MultimapBuilder$SetMultimapBuilder"|"MultimapBuilder$SortedSetMultimapBuilder"|"SortedSetMultimap"|"Multimaps"|"Multimap"|"SetMultimap"|"ListMultimap"|"ImmutableMultimap"|"ImmutableListMultimap"
        |"ImmutableSetMultimap"|"LinkedHashMultimap"|"HashMultimap"|"ArrayListMultimap"|"LinkedListMultimap")
}

fn unique(kind:&str)->bool {
    matches!(kind,"SortedSetMultimap"|"SetMultimap"|"HashMultimap"|"LinkedHashMultimap"|"ImmutableSetMultimap")
}

pub(super) fn assignable(kind:&str,target:&str)->bool {
    if !supported(kind)||kind=="Multimaps" { return false; }
    if kind.starts_with("MultimapBuilder"){
        return target=="com/google/common/collect/MultimapBuilder" && kind!="MultimapBuilder$MultimapBuilderWithKeys";
    }
    match target {
        "com/google/common/collect/Multimap" => true,
        "com/google/common/collect/SetMultimap" => unique(kind),
        "com/google/common/collect/ListMultimap" => !unique(kind),
        "com/google/common/collect/ImmutableMultimap" => kind.starts_with("Immutable"),
        _ => false,
    }
}

impl Execution<'_> {
    fn bucket(&mut self,table:Value,key:Value,insert:bool) -> Result<Value> {
        if let Some(index)=self.collection_index(table,key)?{return Ok(self.pairs(table)?[index].1);}
        let class=self.vm.heap.class(table)?.trim_end_matches("$Builder");
        let set=unique(class.rsplit('/').next().unwrap_or_default());
        let immutable=self.field(table,"immutable").truth();
        let ty=match (set,immutable) {
            (true,true)=>"com/google/common/collect/ImmutableSet",
            (false,true)=>"com/google/common/collect/ImmutableList",
            (true,false) if class.ends_with("/SortedSetMultimap")=>"java/util/TreeSet",
            (true,false)=>"java/util/LinkedHashSet",
            (false,false)=>"java/util/ArrayList",
        };
        let supplier=self.field(table,"supplier");
        let values=if supplier!=Value::Null{self.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?}
            else{self.allocate(ty,Data::Values(Vec::new()))?};
        if ty=="java/util/TreeSet"{self.put(values,"comparator",self.field(table,"valueComparator"))?;}
        if immutable { self.put(values,"immutable",true.into())?; }
        else if insert { self.map_put(table,key,values)?; }
        Ok(values)
    }

    pub(crate) fn multi_add(&mut self,table:Value,key:Value,value:Value) -> Result<bool> {
        let list=self.bucket(table,key,true)?;
        let added=self.virtual_call(list,"add","(Ljava/lang/Object;)Z",&[value])?;
        Ok(added.truth())
    }

    pub(crate) fn multi_pairs(&self, table:Value) -> Result<Vec<(Value,Value)>> {
        let backing=self.field(table,"singleMap");
        if backing!=Value::Null{return Ok(self.pairs(backing)?.to_vec());}
        let mut result=Vec::new();
        for &(key,items) in self.pairs(table)? {
            for &item in self.vm.heap.values(items)?.iter(){ result.push((key,item)); }
        }
        Ok(result)
    }

    pub(crate) fn freeze_multi(&mut self,table:Value) -> Result<()> {
        let set=unique(self.vm.heap.class(table)?.rsplit('/').next().unwrap_or_default());
        let ty=if set { "com/google/common/collect/ImmutableSet" } else { "com/google/common/collect/ImmutableList" };
        let key_order=self.field(table,"keyComparator");
        let value_order=self.field(table,"valueComparator");
        let mut entries=std::mem::take(self.pairs_mut(table)?);
        if key_order!=Value::Null{self.sort_by_value(&mut entries,key_order,|entry|entry.0)?;}
        for (_,items) in &mut entries {
            let mut values=self.vm.heap.values(*items)?.into_owned();
            if value_order!=Value::Null{self.sort_values(&mut values,value_order)?;}
            *items=self.allocate(ty,Data::Values(values))?;
            self.put(*items,"immutable",true.into())?;
        }
        *self.pairs_mut(table)?=entries;
        self.put(table,"immutable",true.into())
    }

    pub(crate) fn guava_multimap(&mut self,m:Member<'_>,this:Value,args:&[Value],kind:&str,builder:bool)->Result<Option<Value>> {
        use Value::{Int,Null};
        let first=||arg(args,0);
        let second=||arg(args,1);
        if kind.starts_with("MultimapBuilder"){
            if m.name=="build"{
                let ty=match self.vm.heap.class(this)?.rsplit('$').next(){
                    Some("SortedSetMultimapBuilder")=>"SortedSetMultimap",
                    Some("SetMultimapBuilder")=>"SetMultimap",
                    Some("ListMultimapBuilder")=>"ListMultimap",
                    _=>return Ok(None)
                };
                let map=self.allocate(&format!("com/google/common/collect/{ty}"),Data::Map(Vec::new()))?;
                self.put(map,"valueComparator",self.field(this,"valueComparator"))?;
                if let Some(&source)=args.first(){
                    for (key,value) in self.multi_pairs(source)?{self.multi_add(map,key,value)?;}
                }
                return Ok(Some(map));
            }
            if !matches!(m.name,"hashKeys"|"linkedHashKeys"|"arrayListValues"|"linkedListValues"|"hashSetValues"|"linkedHashSetValues"|"treeSetValues"){return Ok(None);}
            if matches!(args.first(),Some(Int(n)) if *n<0){return Err(Fault::new("java/lang/IllegalArgumentException","negative expected size"));}
            let ty=crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
            let next=self.allocate(ty,Data::Values(Vec::new()))?;
            if m.name=="treeSetValues"&&!args.is_empty(){
                if first()?==Null{return Err(Fault::null());}
                self.put(next,"valueComparator",first()?)?;
            }
            return Ok(Some(next));
        }
        if kind=="Multimaps"{
            if m.name=="forMap"{
                let map=first()?;
                self.pairs(map)?;
                let table=self.allocate("com/google/common/collect/SetMultimap",Data::Map(Vec::new()))?;
                self.put(table,"singleMap",map)?;
                return Ok(Some(table));
            }
            if matches!(m.name,"synchronizedSetMultimap"|"synchronizedListMultimap"|"synchronizedMultimap"|"synchronizedSortedSetMultimap"){
                return first().map(Some);
            }
            if matches!(m.name,"newSetMultimap"|"newListMultimap"|"newMultimap"){
                if !self.pairs(first()?)?.is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","expected an empty backing map"));}
                let ty=crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                let table=self.allocate(ty,Data::Map(Vec::new()))?;
                self.put(table,"supplier",second()?)?;
                return Ok(Some(table));
            }
            if !matches!(m.name,"asMap"|"asMapView"){return Ok(None);}
            return self.virtual_call(first()?,"asMap","()Ljava/util/Map;",&[]).map(Some);
        }
        let backing=self.field(this,"singleMap");
        if backing!=Null{
            match m.name{
                "put"|"putAll"|"replaceValues"=>return Err(Fault::new("java/lang/UnsupportedOperationException","single-value multimap")),
                "containsKey"|"containsValue"|"keySet"|"size"|"isEmpty"|"clear"|"remove"|"values"=>{
                    return self.virtual_call(backing,m.name,m.descriptor,args).map(Some);
                }
                "entries"=>return self.virtual_call(backing,"entrySet","()Ljava/util/Set;",&[]).map(Some),
                "get"|"removeAll"|"containsEntry"=>{
                    let key=first()?;
                    let value=match self.collection_index(backing,key)?{
                        Some(index)=>Some(self.pairs(backing)?[index].1),
                        None=>None,
                    };
                    if m.name=="containsEntry"{
                        let other=second()?;
                        return Ok(Some(matches!(value,Some(v) if self.java_equals(v,other)?).into()));
                    }
                    if m.name=="removeAll"{self.virtual_call(backing,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;}
                    let items=self.allocate("java/util/LinkedHashSet",Data::Values(value.into_iter().collect()))?;
                    if m.name=="get"{self.put(items,"immutable",true.into())?;}
                    return Ok(Some(items));
                }
                "asMap"=>{
                    let mut entries=Vec::new();
                    for (k,v) in self.pairs(backing)?.to_vec(){
                        let set=self.allocate("java/util/LinkedHashSet",Data::Values(vec![v]))?;
                        self.put(set,"immutable",true.into())?;
                        entries.push((k,set));
                    }
                    return self.allocate("java/util/LinkedHashMap",Data::Map(entries)).map(Some);
                }
                _=>{}
            }
        }
        let immutable=self.field(this,"immutable").truth();
        if immutable && matches!(m.name,"remove"|"removeAll"|"replaceValues"|"clear"|"put"|"putAll") {
            return Err(Fault::new("java/lang/UnsupportedOperationException","immutable multimap"));
        }
        let result=match m.name {
            "valueComparator"=>self.field(this,"valueComparator"),
            "builder" => self.allocate(&format!("{}$Builder",m.class),Data::Map(Vec::new()))?,
            "<init>" if builder=> { self.object_mut(this)?.data=Data::Map(Vec::new()); Null }
            "orderKeysBy"|"orderValuesBy" if builder=>{
                let comparator=first()?;
                if comparator==Null{return Err(Fault::null());}
                self.put(this,if m.name=="orderKeysBy"{"keyComparator"}else{"valueComparator"},comparator)?;
                this
            }
            "build"|"buildOrThrow" if builder=>{
                let ty=self.vm.heap.class(this)?.trim_end_matches("$Builder").to_owned();
                let table=self.guava_copy(&ty,this,false)?;
                for key in ["keyComparator","valueComparator"]{
                    if let Some(value)=self.object(this)?.get(key){self.put(table,key,value)?;}
                }
                self.freeze_multi(table)?;
                table
            }
            "create"|"of"|"copyOf"|"inverse"=>{
                let ty=if m.name=="inverse" {self.vm.heap.class(this)?}else{m.class}.to_owned();
                let table=self.allocate(&ty,Data::Map(Vec::new()))?;
                if m.name=="inverse" {
                    for (key,v) in self.multi_pairs(this)? {self.multi_add(table,v,key)?;}
                } else if m.name=="of" {
                    for kv in args.chunks_exact(2) {self.multi_add(table,kv[0],kv[1])?;}
                } else if let Some(&v @ Value::Ref(_))=args.first() {
                    for (key,item) in self.multi_pairs(v)? {self.multi_add(table,key,item)?;}
                }
                if kind.starts_with("Immutable") { self.freeze_multi(table)?; }
                table
            }
            "put"|"putAll"=>{
                let mut changed=false;
                if m.name=="putAll" && args.len()==1 {
                    for (key,item) in self.multi_pairs(first()?)? {changed|=self.multi_add(this,key,item)?;}
                } else if m.name=="putAll" {
                    for item in self.iterable_items(second()?)? { changed|=self.multi_add(this,first()?,item)?; }
                } else if args.len()==1 {
                    let pair=first()?;
                    changed=self.multi_add(this,self.field(pair,"key"),self.field(pair,"value"))?;
                } else {changed=self.multi_add(this,first()?,second()?)?;}
                if builder {this} else {changed.into()}
            }
            "get"=>self.bucket(this,first()?,true)?,
            "remove" | "containsEntry" => {
                let values=self.bucket(this,first()?,false)?;
                let op=if m.name=="remove" {"remove"} else {"contains"};
                self.virtual_call(values,op,"(Ljava/lang/Object;)Z",&[second()?])?
            }
            "removeAll"=>{
                let values=self.bucket(this,first()?,false)?;
                let copy=self.guava_copy(&self.vm.heap.class(values)?.to_owned(),values,false)?;
                self.vm.heap.values_mut(values)?.clear();
                copy
            }
            "clear"=>{ self.pairs_mut(this)?.clear();Null }
            "containsKey"=>{
                let key=first()?;
                matches!(self.collection_index(this,key)?,Some(index) if !self.vm.heap.values(self.pairs(this)?[index].1)?.is_empty()).into()
            }
            "containsValue"=>{
                let item=first()?;
                for (_,v) in self.multi_pairs(this)?{
                    if self.java_equals(item,v)?{return Ok(Some(true.into()));}
                }
                false.into()
            }
            "size"|"isEmpty"=>{
                let n=self.pairs(this)?.iter().try_fold(0usize,|n,(_,v)|self.vm.heap.values(*v).map(|a|a.len()+n))?;
                if m.name=="isEmpty" {(n==0).into()}else{Int(n as i32)}
            }
            "asMap"|"keySet"=>{
                let pairs=self.pairs(this)?.iter().copied().filter(|&(_,v)|self.vm.heap.values(v).is_ok_and(|a|!a.is_empty())).collect::<Vec<_>>();
                let view=if m.name=="asMap" {
                    let ty=if immutable {"com/google/common/collect/ImmutableMap"}else{"java/util/LinkedHashMap"};
                    self.allocate(ty,Data::Map(pairs))?
                } else {
                    let ty=if immutable {"com/google/common/collect/ImmutableSet"}else{"java/util/LinkedHashSet"};
                    self.allocate(ty,Data::Values(pairs.into_iter().map(|p|p.0).collect()))?
                };
                if immutable {self.put(view,"immutable",true.into())?;}
                view
            }
            "entries"|"values"|"keys"=>{
                let mut items=Vec::new();
                for (k,v) in self.multi_pairs(this)? {
                    items.push(match m.name {
                        "entries"=>self.entry(k,v)?,
                        "keys"=>k,
                        _=>v,
                    });
                }
                let set=m.name=="entries" && unique(kind);
                let ty=match (set,immutable) {
                    (true,true)=>"com/google/common/collect/ImmutableSet",
                    (false,true)=>"com/google/common/collect/ImmutableList",
                    (true,false)=>"java/util/LinkedHashSet",
                    (false,false)=>"java/util/ArrayList",
                };
                let view=self.allocate(ty,Data::Values(items))?;
                if immutable {self.put(view,"immutable",true.into())?;}
                view
            }
            "forEach"=>{
                for (k,v) in self.multi_pairs(this)? {
                    self.virtual_call(first()?,"accept","(Ljava/lang/Object;Ljava/lang/Object;)V",&[k,v])?;
                }
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
