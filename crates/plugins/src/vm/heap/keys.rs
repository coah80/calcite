use std::collections::{HashMap,hash_map::RandomState};
use std::hash::BuildHasher;
use super::{Data,Fault,Heap,Result,Value};

const THRESHOLD:usize=128;
const JAVA_THRESHOLD:usize=12;
const MAX_KEYS:usize=1<<20;

#[derive(Hash,PartialEq,Eq)]
enum Scalar<'a>{
    Null,
    String(&'a str),
    Identity(usize),
    Int(i32),
    Long(i64),
    Boxed(&'a str,i64),
    Uuid(u128)
}

trait Index{
    fn size(&self)->usize;
    fn used(&self)->u64;
}

#[derive(Default)]
struct JavaIndex{
    head:HashMap<i32,u32>,
    previous:Vec<u32>,
    used:u64,
}

impl Index for JavaIndex{
    fn size(&self)->usize{self.previous.len()}
    fn used(&self)->u64{self.used}
}

struct ScalarIndex{
    positions:HashMap<u64,usize>,
    used:u64,
}

impl Index for ScalarIndex{
    fn size(&self)->usize{self.positions.len()}
    fn used(&self)->u64{self.used}
}

fn make_room<T:Index>(indexes:&mut HashMap<usize,T>,count:&mut usize,keep:usize,needed:usize)->bool{
    if needed>MAX_KEYS{return false;}
    if *count+needed<=MAX_KEYS{return true;}
    let mut cold=indexes.iter().filter(|&(&id,_)|id!=keep).map(|(&id,index)|(index.used(),id)).collect::<Vec<_>>();
    cold.sort_unstable();
    for (_,id) in cold{
        if let Some(index)=indexes.remove(&id){*count-=index.size();}
        if *count+needed<=MAX_KEYS{return true;}
    }
    false
}

#[derive(Default)]
pub(super) struct KeyIndexes{
    hashes:RandomState,
    maps:HashMap<usize,ScalarIndex>,
    count:usize,
    hashed:HashMap<usize,JavaIndex>,
    hashed_count:usize,
    clock:u64,
}

impl KeyIndexes{
    pub(super) fn remove(&mut self,id:usize){
        if self.hashed_count!=0&&let Some(index)=self.hashed.remove(&id){self.hashed_count-=index.size();}
        if self.count!=0&&let Some(index)=self.maps.remove(&id){self.count-=index.size();}
    }

    fn tick(&mut self)->u64{
        self.clock+=1;
        self.clock
    }
}

impl Heap{
    pub(crate) fn first_missing_key(&self,collection:Value,size:usize)->Option<usize>{
        if size<JAVA_THRESHOLD||size>MAX_KEYS{return None;}
        let done=self.keys.hashed.get(&collection.index().ok()?).map_or(0,JavaIndex::size);
        (size>=done).then_some(done)
    }

    pub(crate) fn index_java_keys(&mut self,collection:Value,from:usize,hashes:&[i32],lookup:i32)->Result<Option<Vec<usize>>>{
        let id=collection.index()?;
        let keys=&mut self.keys;
        if !make_room(&mut keys.hashed,&mut keys.hashed_count,id,hashes.len()){return Ok(None);}
        let used=keys.tick();
        let index=keys.hashed.entry(id).or_default();
        if index.previous.len()!=from{return Ok(None);}
        index.used=used;
        for &hash in hashes{
            let position=index.previous.len() as u32;
            index.previous.push(index.head.insert(hash,position).unwrap_or(u32::MAX));
        }
        keys.hashed_count+=hashes.len();
        let mut matches=Vec::new();
        let mut current=index.head.get(&lookup).copied();
        while let Some(position)=current{
            matches.push(position as usize);
            current=index.previous.get(position as usize).filter(|&&v|v!=u32::MAX).copied();
        }
        matches.reverse();
        Ok(Some(matches))
    }

    fn scalar(&self,key:Value,identity:bool)->Option<Scalar<'_>>{
        Some(match key{
            Value::Null=>Scalar::Null,
            Value::Int(v)=>Scalar::Int(v),
            Value::Long(v)=>Scalar::Long(v),
            Value::Ref(id) if identity=>Scalar::Identity(id),
            Value::Ref(_)=>{
                let object=self.object(key).ok()?;
                let class=object.class.as_ref();
                match class{
                    "java/lang/String"=>Scalar::String(object.string()?),
                    "java/lang/Integer"|"java/lang/Character"|"java/lang/Byte"|"java/lang/Short"|"java/lang/Boolean"=>
                        Scalar::Boxed(class,i64::from(object.get("value")?.int().ok()?)),
                    "java/lang/Long"=>Scalar::Boxed(class,object.get("value")?.long().ok()?),
                    "java/util/UUID"=>if let Data::Id(id)=object.data{Scalar::Uuid(id)}else{return None},
                    _=>return None
                }
            }
            _=>return None
        })
    }

    pub(crate) fn indexed_position(&mut self,collection:Value,key:Value)->Option<Option<usize>>{
        let id=collection.index().ok()?;
        let object=self.objects.get(id)?.as_ref()?;
        let identity=object.class.as_ref()=="java/util/IdentityHashMap";
        let data=&object.data;
        let len=match data {
            Data::Map(entries)=>entries.len(),
            Data::Values(entries)=>entries.len(),
            _=>return None,
        };
        if !(THRESHOLD..=MAX_KEYS).contains(&len){return None;}
        let at=|i:usize|match data {
            Data::Map(entries)=>entries.get(i).map(|pair|pair.0),
            Data::Values(entries)=>entries.get(i).copied(),
            _=>None,
        };
        let hash=self.keys.hashes.hash_one(self.scalar(key,identity)?);
        if !self.keys.maps.contains_key(&id){
            let mut positions=HashMap::with_capacity(len);
            for i in 0..len{
                if let Some(value)=self.scalar(at(i)?,identity){positions.entry(self.keys.hashes.hash_one(value)).or_insert(i);}
            }
            let keys=&mut self.keys;
            if !make_room(&mut keys.maps,&mut keys.count,id,positions.len()){return None;}
            keys.count+=positions.len();
            keys.maps.insert(id,ScalarIndex{positions,used:0});
        }
        let used=self.keys.tick();
        let index=self.keys.maps.get_mut(&id)?;
        index.used=used;
        let Some(&index)=index.positions.get(&hash)else{return Some(None);};
        let object=self.objects.get(id)?.as_ref()?;
        let stored=match &object.data {
            Data::Map(entries)=>entries.get(index).map(|pair|pair.0),
            Data::Values(entries)=>entries.get(index).copied(),
            _=>None,
        }?;
        (stored==key||self.scalar(stored,identity)?==self.scalar(key,identity)?).then_some(Some(index))
    }

    fn appended(&mut self,id:usize,position:usize,key:Value){
        if !self.keys.maps.contains_key(&id){return;}
        let keys=&mut self.keys;
        if !make_room(&mut keys.maps,&mut keys.count,id,1){keys.remove(id);return;}
        let identity=self.class(Value::Ref(id)).ok()==Some("java/util/IdentityHashMap");
        if let Some(hash)=self.scalar(key,identity).map(|k|self.keys.hashes.hash_one(k))
            && let Some(index)=self.keys.maps.get_mut(&id)
            && let std::collections::hash_map::Entry::Vacant(entry)=index.positions.entry(hash){
            entry.insert(position);
            self.keys.count+=1;
        }
    }

    pub(crate) fn append_element(&mut self,collection:Value,value:Value)->Result<()>{
        let id=collection.index()?;
        self.reserve(size_of::<Value>())?;
        let Some(Data::Values(entries))=self.objects.get_mut(id).and_then(Option::as_mut).map(|object|&mut object.data)else{
            return Err(Fault::invalid("expected collection"));
        };
        let position=entries.len();
        entries.push(value);
        self.appended(id,position,value);
        Ok(())
    }

    pub(crate) fn put_pair(&mut self,map:Value,index:Option<usize>,key:Value,value:Value)->Result<Value>{
        let id=map.index()?;
        if index.is_none(){self.reserve(size_of::<(Value,Value)>())?;}
        let Some(Data::Map(entries))=self.objects.get_mut(id).and_then(Option::as_mut).map(|object|&mut object.data)else{
            return Err(Fault::invalid("expected map"));
        };
        if let Some(i)=index{
            let entry=entries.get_mut(i).ok_or_else(||Fault::invalid("stale key"))?;
            return Ok(std::mem::replace(&mut entry.1,value));
        }
        let position=entries.len();
        entries.push((key,value));
        self.appended(id,position,key);
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn boxed_integers_and_identity_maps_use_distinct_rules(){
        let mut heap=Heap::default();
        let map=heap.allocate(0,"java/util/HashMap",Data::Map(Vec::new())).unwrap();
        let identity=heap.allocate(0,"java/util/IdentityHashMap",Data::Map(Vec::new())).unwrap();
        let mut last=Value::Null;
        for i in 0..256{
            last=heap.allocate(0,"java/lang/Integer",Data::Empty).unwrap();
            heap.put(last,"value",Value::Int(i)).unwrap();
            for m in [map,identity]{heap.put_pair(m,None,last,Value::Int(i)).unwrap();}
        }
        let equal=heap.allocate(0,"java/lang/Integer",Data::Empty).unwrap();
        heap.put(equal,"value",Value::Int(255)).unwrap();
        assert_eq!(heap.indexed_position(map,equal),Some(Some(255)));
        assert_eq!(heap.indexed_position(identity,equal),Some(None));
        assert_eq!(heap.indexed_position(identity,last),Some(Some(255)));
        heap.put_pair(identity,None,equal,Value::Int(9)).unwrap();
        assert_eq!(heap.indexed_position(identity,equal),Some(Some(256)));
    }

    #[test]
    fn indexed_lookups_keep_first_duplicate_and_survive_list_edits(){
        let mut heap=Heap::default();
        let set=heap.allocate(0,"java/util/LinkedHashSet",Data::Values(Vec::new())).unwrap();
        let query=heap.string("word-190").unwrap();
        for i in 0..250{
            let key=heap.string(format!("word-{i}")).unwrap();
            if i==169{assert_eq!(heap.indexed_position(set,query),Some(None));}
            heap.append_element(set,key).unwrap();
        }
        assert_eq!(heap.indexed_position(set,query),Some(Some(190)));
        let late=heap.string("word-190").unwrap();
        heap.append_element(set,late).unwrap();
        assert_eq!(heap.indexed_position(set,query),Some(Some(190)));
        heap.values_mut(set).unwrap().remove(190);
        assert_eq!(heap.indexed_position(set,query),Some(Some(249)));
        heap.collect(vec![set,query]);
        assert_eq!(heap.indexed_position(set,query),Some(Some(249)));
    }

    #[test]
    fn overwrite_remove_append_and_gc_keep_the_ordered_index_correct(){
        let mut heap=Heap::default();
        let map=heap.allocate(0,"java/util/HashMap",Data::Map(Vec::new())).unwrap();
        let key=heap.string("item-127").unwrap();
        for i in 0..160{
            let k=heap.string(format!("item-{i}")).unwrap();
            heap.put_pair(map,None,k,Value::Int(i)).unwrap();
        }
        assert_eq!(heap.indexed_position(map,key),Some(Some(127)));
        assert_eq!(heap.put_pair(map,Some(127),key,Value::Int(-1)).unwrap(),Value::Int(127));
        let next=heap.string("next").unwrap();
        assert_eq!(heap.indexed_position(map,next),Some(None));
        heap.put_pair(map,None,next,Value::Int(99)).unwrap();
        assert_eq!(heap.indexed_position(map,next),Some(Some(160)));
        let Data::Map(entries)=&mut heap.object_mut(map).unwrap().data else{panic!()};
        entries.remove(0);
        assert_eq!(heap.indexed_position(map,key),Some(Some(126)));
        heap.collect(vec![map,key]);
        assert_eq!(heap.indexed_position(map,next),Some(Some(159)));
    }
}
