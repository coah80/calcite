mod keys;
use std::collections::HashMap;
use std::sync::Arc;

use super::{Data, Fault, Object, Result, Value};
use super::value::UNMEASURED;

const MAX_OBJECTS: usize = 8_388_608;
const MAX_STORAGE: usize = (512 << 20) + crate::java::io::MAX_TRANSFER;
const MAX_STRING: usize = 32 << 20;
const OBJECT_INTERVAL: usize = 196_608;
const STORAGE_INTERVAL: usize = 48 << 20;
pub(crate) const EXACT_UNITS: &str = "exactUnits";

#[derive(Default)]
pub(crate) struct Heap {
    keys:keys::KeyIndexes,
    objects: Vec<Option<Object>>,
    free: Vec<usize>,
    types: HashMap<String, Arc<str>>,
    field_names: HashMap<String,Arc<String>>,
    pub interned: HashMap<String, Value>,
    exact_literals: HashMap<Vec<u16>, Value>,
    types_by_name: HashMap<usize, HashMap<String, Value>>,
    pub entities: HashMap<u128, Value>,
    pub boxed:HashMap<(u8,i8),Value>,
    pub cleanables:HashMap<usize,usize>,
    pub weak_numbers:HashMap<(usize,u8,u32),Value>,
    pub archive_systems:HashMap<(usize,std::path::PathBuf),Value>,
    pub constants: HashMap<(String, String), Value>,
    used: usize,
    allocations: usize,
    requested: bool,
    handles:Vec<Value>,
    since_gc:usize,
    pub collected:bool,
}

fn size(data: &Data) -> usize {
    match data {
        Data::Text(text) => text.capacity(),
        Data::Rich(text) => text.size(),
        Data::Hit(hit)=>size_of_val(&**hit),
        Data::Item(item) => size_of::<crate::Item>() + item.kind.capacity() + item.encoded.capacity(),
        Data::Bytes(bytes) => bytes.capacity(),
        Data::PackedArray(values)=>values.size(),
        Data::Buffer(buffer)=>size_of_val(&**buffer),
        Data::ObjectStream(state)=>state.size(),
        Data::Zlib(_)|Data::Compressor(_)=>512<<10,
        Data::Random(generator)=>size_of_val(&**generator),
        Data::Chunk(chunk)=>chunk.storage_size(),
        Data::Container(_)=>size_of::<crate::BlockInventory>(),
        Data::Paths(paths)=>paths.capacity()*size_of::<Vec<[f64;2]>>()+paths.iter().map(|p|p.capacity()*size_of::<[f64;2]>()).sum::<usize>(),
        Data::Archive(jar)=>jar.storage_size(),
        Data::Database(connection)=>if connection.is_closed(){0}else{512*1024},
        Data::Rows(result)=>result.storage_size(),
        Data::Values(items) | Data::Lambda(_, items) => items.capacity() * size_of::<Value>(),
        Data::Map(items) => items.capacity() * size_of::<(Value, Value)>(),
        _ => 0,
    }
}

impl Heap {
    pub fn object(&self, value: Value) -> Result<&Object> {
        self.objects.get(value.index()?).and_then(Option::as_ref).ok_or_else(|| Fault::invalid("stale object"))
    }

    pub fn object_mut(&mut self, value: Value) -> Result<&mut Object> {
        let id = value.index()?;
        let keys = &mut self.keys;
        let object = self
            .objects
            .get_mut(id)
            .and_then(Option::as_mut)
            .ok_or_else(|| Fault::invalid("stale object"))?;
        if matches!(object.data, Data::Map(_) | Data::Values(_)) {
            keys.remove(id);
        }
        object.units = UNMEASURED;
        Ok(object)
    }

    pub fn class(&self, value: Value) -> Result<&str> {
        Ok(&self.object(value)?.class)
    }

    pub fn field(&self, value: Value, name: &str) -> Value {
        self.object(value).ok().and_then(|object| object.get(name)).unwrap_or_default()
    }

    pub fn put(&mut self, value: Value, key: &str, field: Value) -> Result<()> {
        let object=self.object_mut(value)?;
        if let Some((_,old))=object.fields.iter_mut().find(|(k,_)|&**k==key){
            *old=field;
            return Ok(());
        }
        let extra=if object.fields.capacity()==object.fields.len(){object.fields.len().max(1)}else{0};
        if extra!=0{
            let bytes=(object.fields.len()+extra)*size_of::<(Arc<String>,Value)>()-object.field_bytes();
            self.reserve(bytes)?;
        }
        let key=if let Some(name)=self.field_names.get(key){Arc::clone(name)}else{
            let name=Arc::new(key.to_owned());
            self.field_names.insert(key.to_owned(),name.clone());
            name
        };
        let fields=&mut self.object_mut(value)?.fields;
        fields.reserve_exact(extra);
        fields.push((key,field));
        Ok(())
    }

    fn symbol(&mut self,name:&str)->Arc<str>{
        if let Some(shared)=self.types.get(name){return Arc::clone(shared);}
        let shared=Arc::<str>::from(name);
        self.types.insert(name.into(),shared.clone());
        shared
    }

    pub fn scope(&self)->usize{self.handles.len()}

    pub fn retain(&mut self,values:&[Value]){
        self.handles.extend(values.iter().copied().filter(|v|matches!(v,Value::Ref(_))));
    }

    pub fn leave(&mut self,scope:usize){self.handles.truncate(scope);}

    pub fn pressure(&self)->bool{
        self.requested || self.allocations >= OBJECT_INTERVAL || self.since_gc >= STORAGE_INTERVAL ||
            self.allocations >= 4096 && (self.objects.len() - self.free.len() > MAX_OBJECTS - OBJECT_INTERVAL ||
                self.used > MAX_STORAGE - STORAGE_INTERVAL)
    }

    pub fn allocate(&mut self, owner: usize, class: &str, data: Data) -> Result<Value> {
        self.reserve(size(&data))?;
        if self.objects.len() - self.free.len() >= MAX_OBJECTS {
            return Err(Fault::invalid("plugin object limit reached"));
        }
        let class = self.symbol(class);
        let object = Object { owner, class, fields: Default::default(), data, units: UNMEASURED };
        self.allocations += 1;
        let reference=if let Some(index) = self.free.pop() {
            self.objects[index] = Some(object);
            Value::Ref(index)
        } else {
            self.objects.push(Some(object));
            Value::Ref(self.objects.len() - 1)
        };
        self.handles.push(reference);
        Ok(reference)
    }

    pub fn reserve(&mut self, size: usize) -> Result<()> {
        if size > MAX_STORAGE.saturating_sub(self.used) {
            return Err(Fault::invalid("plugin storage limit reached"));
        }
        self.used += size;
        self.since_gc+=size;
        Ok(())
    }

    pub fn string(&mut self, value: impl Into<String>) -> Result<Value> {
        let text = value.into();
        if text.len() > MAX_STRING {
            return Err(Fault::invalid("plugin string exceeds 32 MiB"));
        }
        self.allocate(0, "java/lang/String", Data::Text(text))
    }

    pub fn intern(&mut self, text: &str) -> Result<Value> {
        if let Some(&existing) = self.interned.get(text) {
            return Ok(existing);
        }
        let value = self.string(text)?;
        self.interned.insert(text.into(), value);
        Ok(value)
    }

    pub fn intern_units(&mut self, units: Vec<u16>) -> Result<Value> {
        if char::decode_utf16(units.iter().copied()).all(|c|c.is_ok()) {
            return self.intern(&String::from_utf16_lossy(&units));
        }
        if let Some(&existing) = self.exact_literals.get(&units) {
            return Ok(existing);
        }
        let value = self.utf16_string(&units)?;
        self.exact_literals.insert(units, value);
        Ok(value)
    }

    pub fn utf16_string(&mut self, units: &[u16]) -> Result<Value> {
        let value = self.string(String::from_utf16_lossy(units))?;
        if char::decode_utf16(units.iter().copied()).any(|c|c.is_err()) {
            let array = self.allocate(0, "[C", Data::Values(units.iter().map(|&unit|Value::Int(i32::from(unit))).collect()))?;
            self.put(value, EXACT_UNITS, array)?;
        }
        Ok(value)
    }

    pub fn units(&self, value: Value) -> Result<Vec<u16>> {
        match self.field(value, EXACT_UNITS) {
            Value::Null => Ok(self.text(value)?.encode_utf16().collect()),
            array => self.values(array)?.iter().map(|unit|unit.int().map(|n|n as u16)).collect(),
        }
    }

    pub fn unit_at(&self, value: Value, index: usize) -> Result<Option<u16>> {
        match self.field(value, EXACT_UNITS) {
            Value::Null => Ok(self.text(value)?.encode_utf16().nth(index)),
            array => self.values(array)?.get(index).map(|unit|unit.int().map(|n|n as u16)).transpose(),
        }
    }

    pub fn class_object(&mut self, owner: usize, name: &str) -> Result<Value> {
        let leaf=name.trim_start_matches('[');
        let base=if leaf!=name{leaf.strip_prefix('L').and_then(|x|x.strip_suffix(';')).unwrap_or(leaf)}else{leaf};
        let primitive = leaf.len() <= 7 && crate::java::PRIMITIVES.iter()
            .any(|&(ty,code,_)| name == ty || leaf != name && leaf == code);
        let owner=if primitive||super::class::Classes::platform(base){0}else{owner};
        if let Some(&value) = self.types_by_name.get(&owner).and_then(|types|types.get(name)) {
            return Ok(value);
        }
        let value = self.allocate(owner, "java/lang/Class", Data::Text(name.into()))?;
        self.types_by_name.entry(owner).or_default().insert(name.to_owned(),value);
        Ok(value)
    }

    pub fn text(&self, value: Value) -> Result<&str> {
        let object = self.object(value)?;
        object.string().ok_or_else(|| Fault::invalid(format!("expected a string, got {}", object.class)))
    }

    pub fn utf16_len(&mut self, value: Value) -> Result<usize> {
        let object = self.objects.get_mut(value.index()?).and_then(Option::as_mut)
            .ok_or_else(|| Fault::invalid("stale object"))?;
        if object.units == UNMEASURED {
            let text = object.string().ok_or_else(|| Fault::invalid(format!("expected a string, got {}", object.class)))?;
            let units = if text.is_ascii() { text.len() } else { text.encode_utf16().count() };
            object.units = u32::try_from(units).map_err(|_| Fault::invalid("plugin string too long"))?;
        }
        Ok(object.units as usize)
    }

    pub fn values(&self, value: Value) -> Result<std::borrow::Cow<'_,[Value]>> {
        match &self.object(value)?.data {
            Data::Values(list) => Ok(std::borrow::Cow::Borrowed(list)),
            Data::PackedArray(data)=>Ok(std::borrow::Cow::Owned(data.values()?)),
            _ => Err(Fault::invalid("expected an array or list")),
        }
    }

    pub fn values_mut(&mut self, value: Value) -> Result<&mut Vec<Value>> {
        if let Data::PackedArray(data)=&self.object(value)?.data{
            let n=(data.len()*size_of::<Value>()).saturating_sub(data.size());
            self.reserve(n)?;
            let items=self.values(value)?.into_owned();
            self.object_mut(value)?.data=Data::Values(items);
        }
        match &mut self.object_mut(value)?.data {
            Data::Values(list) => Ok(list),
            _ => Err(Fault::invalid("expected a mutable array or list")),
        }
    }

    pub fn memory(&self) -> (i64, i64, i64) {
        let allocated = self.objects.capacity() * size_of::<Option<Object>>();
        let free = self.free.len() * size_of::<Option<Object>>();
        ((MAX_STORAGE + MAX_OBJECTS * size_of::<Option<Object>>()) as i64, (allocated + self.used) as i64, free as i64)
    }

    pub fn request_gc(&mut self){self.requested=true;}

    pub fn needs_gc(&self) -> bool {
        self.pressure()
            || self.allocations >= 131_072 + (self.objects.len() - self.free.len()) / 4
            || self.since_gc >= 48 << 20
    }

    pub fn enqueue_reference(&mut self,reference:Value)->Result<bool>{
        let queue=self.field(reference,"referenceQueue");
        if queue==Value::Null{return Ok(false);}
        self.reserve(size_of::<Value>())?;
        self.values_mut(queue)?.push(reference);
        self.put(reference,"referenceQueue",Value::Null)?;
        self.put(reference,"enqueued",true.into())?;
        self.put(reference,"weakReferent",Value::Null)?;
        Ok(true)
    }

    pub fn collect(&mut self, mut roots: Vec<Value>) {
        let pressure=self.used>MAX_STORAGE/2 || self.objects.len()-self.free.len()>MAX_OBJECTS/2;
        let mut queued=Vec::new();
        let mut live = vec![false; self.objects.len()];
        roots.extend(self.cleanables.keys().copied().map(Value::Ref));
        roots.extend(self.handles.iter().copied());
        roots.extend(self.interned.values().copied());
        roots.extend(self.exact_literals.values().copied());
        roots.extend(self.boxed.values().copied());
        roots.extend(self.archive_systems.values().copied());
        roots.extend(self.constants.values().copied());
        roots.extend(self.types_by_name.values().flat_map(|types|types.values().copied()));
        while let Some(value) = roots.pop() {
            if let Value::Ref(index) = value
                && !live[index]
            {
                live[index] = true;
                if let Some(object) = &self.objects[index] {
                    object.references(&mut roots,pressure);
                }
            }
        }
        self.entities.retain(|_, value| matches!(value, Value::Ref(index) if live[*index]));
        self.weak_numbers.retain(|_,value|matches!(value,Value::Ref(index) if live[*index]));
        self.used = 0;
        self.requested=false;
        self.allocations = 0;
        self.since_gc=0;
        self.collected=true;
        self.free.clear();
        for (index, slot) in self.objects.iter_mut().enumerate() {
            if live[index] {
                if let Some(object) = slot {
                    let keys=object.weak_keys();
                    let values=object.weak_values(pressure);
                    if (keys||values)&&let Data::Map(items)=&mut object.data{
                        self.keys.remove(index);
                        items.retain(|(key,value)|!(keys&&matches!(key,Value::Ref(id) if !live[*id])
                            ||values&&matches!(value,Value::Ref(id) if !live[*id])));
                    }
                    for (name,value) in &mut object.fields {
                        if &**name=="weakReferent" && matches!(value,Value::Ref(id) if !live[*id]) {
                            *value=Value::Null;
                            queued.push(Value::Ref(index));
                        }
                    }
                    self.used += size(&object.data) + object.field_bytes();
                }
            } else {
                if let Some(object) = slot
                    && matches!(object.data, Data::Map(_) | Data::Values(_))
                {
                    self.keys.remove(index);
                }
                *slot = None;
                self.free.push(index);
            }
        }
        let retained=live.iter().rposition(|v|*v).map_or(0,|i|i+1);
        self.objects.truncate(retained);
        self.free.retain(|&i|i<retained);
        if self.objects.capacity()>8192.max(2*retained){self.objects.shrink_to(retained+2048);}
        if self.field_names.len()>2048{self.field_names.retain(|_,name|Arc::strong_count(name)>1);}
        if self.types.len()>2048{self.types.retain(|_,name|Arc::strong_count(name)>1);}
        for reference in queued {let _=self.enqueue_reference(reference);}
    }
}

#[cfg(test)]
mod tests {
    use super::Heap;

    #[test]
    fn primitive_mirrors_are_shared_between_class_loaders() {
        let mut heap = Heap::default();
        for &(name, code, _) in crate::java::PRIMITIVES {
            assert_eq!(heap.class_object(0, name).unwrap(), heap.class_object(2, name).unwrap());
            if code != "V" {
                let array = format!("[[{code}");
                assert_eq!(heap.class_object(0, &array).unwrap(), heap.class_object(2, &array).unwrap());
            }
        }
        assert_ne!(heap.class_object(0, "[LA;").unwrap(), heap.class_object(2, "[LA;").unwrap());
    }
}
