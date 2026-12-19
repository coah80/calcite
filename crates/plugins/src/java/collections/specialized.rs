use super::{arg,kind};
use crate::vm::{Data,Execution,Fault,Member,Result,Value,reference_type};

const ROOT:&str="it/unimi/dsi/fastutil/";
const PRIMITIVES:[&str;10]=["Object","Reference","Int","Long","Short","Byte","Boolean","Char","Float","Double"];

fn family(class:&str)->Option<&str>{
    let (_,short)=class.strip_prefix(ROOT)?.split_once('/')?;
    Some(short.strip_prefix("Abstract").unwrap_or(short))
}

fn strip_type(name:&str)->Option<&str>{
    PRIMITIVES.into_iter().find_map(|ty|name.strip_prefix(ty))
}

pub(in crate::java) fn fastutil(class:&str)->Option<&'static str>{
    if let Some(name)=class.strip_prefix("io/netty/util/collection/"){
        return matches!(strip_type(name),Some("ObjectHashMap"|"ObjectMap")).then_some("Map");
    }
    let tail=strip_type(family(class)?)?;
    Some(if let Some(value)=tail.strip_prefix('2'){
        match strip_type(value)?{
            "Map"|"OpenHashMap"|"OpenCustomHashMap"|"ArrayMap"|"LinkedOpenHashMap"|"AVLTreeMap"|"RBTreeMap"|"SortedMap"|"Function"=>"Map",
            "Map$Entry"|"SortedMap$Entry"|"Map$BasicEntry"=>"Map$Entry",
            "Map$FastEntrySet"|"SortedMap$FastSortedEntrySet"=>"Set",
            "Maps"|"SortedMaps"=>"Maps",
            _=>return None,
        }
    }else{match tail{
        "Set"|"OpenHashSet"|"LinkedOpenHashSet"|"ArraySet"|"AVLTreeSet"|"RBTreeSet"|"SortedSet"|"OpenCustomHashSet"=>"Set",
        "ArrayList"|"List"|"ImmutableList"=>"List",
        "Collection"=>"Collection",
        "Iterator"|"BidirectionalIterator"=>"Iterator",
        "ListIterator"=>"ListIterator",
        "Sets"|"Lists"|"Collections"=>"Collections",
        "Collections$SynchronizedCollection"|"Sets$SynchronizedSet"|"Lists$SynchronizedList"=>"Collection",
        _=>return None,
    }})
}

pub(super) fn assignable(ty:&str,target:&str,base:&str)->bool{
    if let Some(kind)=target.strip_prefix("io/netty/util/collection/").and_then(|name|name.strip_suffix("ObjectMap")){
        return ty.strip_prefix("io/netty/util/collection/").and_then(|name|name.strip_suffix("ObjectHashMap"))==Some(kind);
    }
    let Some(name)=family(target)else{return false};
    let k=kind(ty);
    if matches!(base,"Iterator"|"ListIterator"){return k==base||k=="ListIterator";}
    if base=="Map$Entry"{return k==base;}
    let Some(actual)=family(ty)else{return false};
    let prefix=name.strip_suffix(base).unwrap_or(name);
    if !actual.starts_with(prefix){return false;}
    match base{
        "Map"|"Set"|"List"=>k==base,
        "Collection"=>matches!(k,"List"|"Set"|"Collection"),
        _=>false,
    }
}

fn operation(name:&str)->&str{
    match name{
        "rem"=>"remove",
        "fastIterator"=>"iterator",
        _ if name.ends_with("EntrySet")=>"entrySet",
        _ if name.ends_with("Iterator")&&!name.ends_with("ListIterator")=>"iterator",
        _=>{
            for ty in PRIMITIVES{
                if let Some(suffix)=name.strip_prefix("get").and_then(|s|s.strip_prefix(ty)){
                    match suffix{""=>return "get","Key"=>return "getKey","Value"=>return "getValue",_=>{}}
                }
                if let Some(prefix)=name.strip_suffix(ty)&&matches!(prefix,"next"|"previous"|"remove"|"pop"|"push"|"peek"|"first"|"last"){
                    return prefix;
                }
            }
            name
        }
    }
}

fn generic(base:&str)->&'static str{
    match base{
        "Map"=>"java/util/Map",
        "Map$Entry"=>"java/util/Map$Entry",
        "List"=>"java/util/List",
        "Set"=>"java/util/Set",
        "Collection"=>"java/util/Collection",
        "ListIterator"=>"java/util/ListIterator",
        "Iterator"=>"java/util/Iterator",
        _=>"java/util/Collections",
    }
}

impl Execution<'_>{
    fn fastutil_array(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        let values=self.iterable_items(this)?;
        let array=if let Some(&array)=args.first()&&array!=Value::Null&&self.object(array)?.data.array_len()?>=values.len(){
            array
        }else{self.array(m.result(),&[Value::Int(values.len() as i32)])?};
        for (index,value) in values.into_iter().enumerate(){
            let primitive=self.adapt(value,&m.result()[1..])?;
            self.object_mut(array)?.data.array_set(index,primitive)?;
        }
        Ok(array)
    }

    fn fastutil_factory(&mut self,m:Member<'_>,args:&[Value],base:&str)->Result<Option<Value>>{
        let result=reference_type(m.result()).unwrap_or(m.class);
        let value=match m.name{
            "synchronize"=>arg(args,0)?,
            "unmodifiable"=>{
                let source=arg(args,0)?;
                let view=self.new_object(result)?;
                self.put(view,"immutable",true.into())?;
                self.put(view,"collectionSource",source)?;
                view
            }
            "singleton"|"of"|"emptyMap"|"emptyList"|"emptySet"|"wrap"=>{
                let data=if base=="Maps"||base=="Map"{
                    Data::Map(args.chunks_exact(2).map(|pair|(pair[0],pair[1])).collect())
                }else{
                    let items=if m.descriptor.starts_with("(["){
                        let array=arg(args,0)?;
                        let descriptor=m.arguments().next().and_then(|v|v.strip_prefix('[')).ok_or_else(||Fault::missing(&m))?;
                        let mut items=Vec::new();
                        for value in self.vm.heap.values(array)?.into_owned(){
                            items.push(self.adapt_result(value,descriptor,"Ljava/lang/Object;")?);
                        }
                        items
                    }else{args.to_vec()};
                    Data::Values(items)
                };
                let value=self.allocate(result,data)?;
                if m.name!="wrap"{self.put(value,"immutable",true.into())?;}
                value
            }
            "fastIterator"|"fastIterable"=>{
                let map=arg(args,0)?;
                let entries=self.collections(Member::new("java/util/Map","entrySet","()Ljava/util/Set;"),map,&[])?.ok_or_else(||Fault::missing(&m))?;
                if m.name=="fastIterator"{let items=self.iterable_items(entries)?;self.iterator_of(items)?}else{entries}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn specialized_collection(&mut self,m:Member<'_>,this:Value,args:&[Value],base:&str)->Result<Option<Value>>{
        use Value::Null;
        let name=operation(m.name);
        if m.name=="clone"{
            let ty=self.object(this)?.class.clone();
            return self.copy_object(this,&ty).map(Some);
        }
        if m.name=="trim"&&args.len()<=1{
            return Ok(Some(if m.result()=="Z"{true.into()}else{Null}));
        }
        let default_value=|exec:&Self|{
            let mut source=this;
            while exec.field(source,"collectionSource")!=Null{
                source=exec.field(source,"collectionSource");
            }
            exec.field(source,"defaultReturnValue")
        };
        if name=="defaultReturnValue"{
            if let Some(&value)=args.first(){
                if self.field(this,"immutable").truth(){
                    return Err(Fault::new("java/lang/UnsupportedOperationException","immutable map"));
                }
                self.put(this,"defaultReturnValue",value)?;
                return Ok(Some(Null));
            }
            let value=default_value(self);
            return Ok(Some(if value==Null{Value::zero(m.result())}else{value}));
        }
        if name.starts_with("to")&&name.ends_with("Array")&&m.result().starts_with('[')&&m.result().len()==2{
            return self.fastutil_array(m,this,args).map(Some);
        }
        if name=="forEachRemaining"&&base=="Iterator"&&m.descriptor.contains("Consumer;")&&!m.descriptor.contains("/Consumer;"){
            let action=arg(args,0)?;
            let signature=if m.descriptor.contains("IntConsumer;"){"I"}else if m.descriptor.contains("LongConsumer;"){"J"}else{"D"};
            let descriptor=format!("({signature})V");
            while self.virtual_call(this,"hasNext","()Z",&[])?.truth(){
                self.charge(1)?;
                let item=self.virtual_call(this,"next","()Ljava/lang/Object;",&[])?;
                let value=self.adapt(item,signature)?;
                self.virtual_call(action,"accept",&descriptor,&[value])?;
            }
            return Ok(Some(Null));
        }
        let mut values=Vec::with_capacity(args.len());
        for (i,(&value,descriptor)) in args.iter().zip(m.arguments()).enumerate(){
            let index=base=="List"&&i==0&&(matches!(name,"get"|"set"|"remove"|"subList"|"listIterator"|"ensureCapacity")||name=="add"&&args.len()>1)||name=="subList";
            let item=if descriptor.len()==1&&!index&&m.name!="<init>"{
                self.adapt_result(value,descriptor,"Ljava/lang/Object;")?
            }else{value};
            values.push(item);
        }
        if this==Null{return self.fastutil_factory(m,&values,base);}
        let descriptor=match name{
            "remove" if m.name=="rem"||base=="Set"=>"(Ljava/lang/Object;)Z",
            "remove" if base=="Map"&&args.len()==1=>"(Ljava/lang/Object;)Ljava/lang/Object;",
            _=>m.descriptor,
        };
        let normalized=Member::new(generic(base),name,descriptor);
        let Some(mut result)=self.collections(normalized,this,&values)?else{return Ok(None)};
        if result==Null&&base=="Map"&&matches!(name,"putAndMoveToFirst"|"putAndMoveToLast"|"getAndMoveToFirst"|"getAndMoveToLast"|"get"|"put"|"putIfAbsent"|"remove"|"replace"|"compute"|"computeIfPresent"){
            result=default_value(self);
        }
        if m.result().len()==1&&m.result()!="V"{
            result=if result==Null{Value::zero(m.result())}else{self.adapt(result,m.result())?};
        }
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn specializes_only_collection_classes(){
        for (name,kind) in [("ints/Int2ObjectArrayMap","Map"),("longs/LongArrayList","List"),("objects/Object2LongMap$Entry","Map$Entry"),("ints/Int2IntMap$FastEntrySet","Set")]{
            assert_eq!(fastutil(&format!("{ROOT}{name}")),Some(kind));
        }
        assert_eq!(fastutil("it/unimi/dsi/fastutil/objects/Object2StringMap"),None);
        assert_eq!(operation("removeLong"),"remove");
        assert_eq!(operation("getIntValue"),"getValue");
        assert_eq!(operation("getOrDefault"),"getOrDefault");
    }
}
