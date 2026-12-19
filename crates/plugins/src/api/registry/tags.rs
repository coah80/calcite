use calcite_nbt::Tag;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::{KEY,TAG,TYPED,TYPES};

pub(in crate::api) const SET:&str="io/papermc/paper/registry/tag/Tag";
const KEY_SET:&str="io/papermc/paper/registry/set/RegistryKeySetImpl";
const REGISTRY_SET:&str="io/papermc/paper/registry/set/RegistrySet";
const KEYS:&str="io/papermc/paper/registry/keys/tags/";
const VALUE_KEYS:&str="io/papermc/paper/registry/keys/";

pub(in crate::api) fn native(class:&str)->bool{matches!(class,SET|KEY_SET|REGISTRY_SET)||class.starts_with(VALUE_KEYS)}

pub(in crate::api) fn handles(class:&str,ty:&str)->bool{class==REGISTRY_SET||matches!(ty,SET|KEY_SET)}

fn tag_keys(class:&str)->bool{class.starts_with(KEYS)}

fn registry_field(class:&str)->Option<String>{
    let name=match class.strip_prefix(KEYS){
        Some(name)=>name.strip_suffix("TagKeys")?,
        None=>class.strip_prefix(VALUE_KEYS)?.strip_suffix("Keys").filter(|name|!name.contains('/'))?,
    };
    let mut field=String::new();
    for (index,c) in name.char_indices(){
        if index>0&&c.is_ascii_uppercase(){field.push('_');}
        field.push(c.to_ascii_uppercase());
    }
    if !TYPES.iter().any(|t|t.0==field)&&let Some(base)=field.strip_suffix("_TYPE")&&TYPES.iter().any(|t|t.0==base){
        return Some(base.to_owned());
    }
    Some(field)
}

impl Execution<'_>{
    pub(in crate::api) fn tag_key_constant(&mut self,class:&str,field:&str)->Result<Value>{
        let constant=(class.to_owned(),field.to_owned());
        if let Some(&value)=self.vm.heap.constants.get(&constant){return Ok(value);}
        let registry=self.registry_key(&registry_field(class).ok_or_else(||Fault::new("java/lang/NoSuchFieldError",field))?)?;
        let key=if tag_keys(class){
            let name=crate::api::tags::tag_named(self.text(registry)?,field).ok_or_else(||Fault::new("java/lang/NoSuchFieldError",field))?;
            self.key_class(&name,TAG)?
        }else{
            let name=format!("minecraft:{}",field.to_ascii_lowercase());
            if (self.vm.environment.entry_id)(self.text(registry)?,&name).is_none(){return Err(Fault::new("java/lang/NoSuchFieldError",field));}
            self.key_class(&name,TYPED)?
        };
        self.put(key,"registryKey",registry)?;
        self.vm.heap.constants.insert(constant,key);
        Ok(key)
    }

    pub(in crate::api) fn registry_keys_create(&mut self,class:&str,key:Value)->Result<Option<Value>>{
        let Some(field)=registry_field(class) else{return Ok(None)};
        let registry=self.registry_key(&field)?;
        let name=self.text(key)?.to_owned();
        let created=self.key_class(&name,if tag_keys(class){TAG}else{TYPED})?;
        self.put(created,"registryKey",registry)?;
        Ok(Some(created))
    }

    fn set_entries(&self,set:Value)->Result<(String,Vec<String>)>{
        let registry=self.text(self.field(set,"registryKey"))?.to_owned();
        if self.vm.heap.class(set)?==KEY_SET{
            let keys=self.vm.heap.values(set)?.into_owned();
            return Ok((registry,keys.into_iter().map(|key|self.text(key).map(str::to_owned)).collect::<Result<_>>()?));
        }
        let name=self.text(set)?;
        let Some(ids)=calcite_data::tags().get(&registry,name).map(<[u32]>::to_vec)else{
            return Err(Fault::new("java/util/NoSuchElementException",format!("no tag {name} in {registry}")));
        };
        let all=(self.vm.environment.registry)(&registry);
        Ok((registry,ids.into_iter().filter_map(|id|all.get(id as usize).map(|&key|key.to_owned())).collect()))
    }

    fn typed_keys(&mut self,registry:Value,entries:&[String])->Result<Vec<Value>>{
        let mut keys=Vec::with_capacity(entries.len());
        for entry in entries{
            let key=self.key_class(entry,TYPED)?;
            self.put(key,"registryKey",registry)?;
            keys.push(key);
        }
        Ok(keys)
    }

    fn key_set_of(&mut self,registry:Value,keys:Vec<Value>)->Result<Value>{
        let set=self.allocate(KEY_SET,Data::Values(keys))?;
        self.put(set,"registryKey",registry)?;
        Ok(set)
    }

    fn registry_tag_set(&mut self,key:Value)->Result<Value>{
        let set=self.allocate(SET,Data::Text(self.text(key)?.to_owned()))?;
        let registry=self.field(key,"registryKey");
        self.put(set,"tagKey",key)?;
        self.put(set,"registryKey",registry)?;
        Ok(set)
    }

    pub(in crate::api) fn registry_tags(&mut self,field:&str,registry:&str)->Result<Value>{
        let key=self.registry_key(field)?;
        let names=calcite_data::tags().names(registry).map(str::to_owned).collect::<Vec<_>>();
        let mut sets=Vec::with_capacity(names.len());
        for name in names{
            let tag=self.key_class(&name,TAG)?;
            self.put(tag,"registryKey",key)?;
            sets.push(self.registry_tag_set(tag)?);
        }
        self.list(sets)
    }

    pub(in crate::api) fn registry_tag(&mut self,op:&str,class:&str,key:Value)->Result<Value>{
        if key==Value::Null{return Err(Fault::null());}
        let set=self.registry_tag_set(key)?;
        if op=="hasTag"{return Ok(self.set_entries(set).is_ok().into());}
        let (_,entries)=self.set_entries(set)?;
        if op=="getTagValues"{
            let values=entries.iter().map(|entry|self.registry_entry(class,entry)).collect::<Result<Vec<_>>>()?;
            return self.list(values);
        }
        Ok(set)
    }

    pub(in crate::api) fn key_set_value(&mut self,field:&str,tag:&Tag)->Result<Value>{
        let registry=self.registry_key(field)?;
        if let Tag::String(id)=tag&&let Some(name)=id.strip_prefix('#'){
            let key=self.key_class(name,TAG)?;
            self.put(key,"registryKey",registry)?;
            return self.registry_tag_set(key);
        }
        let ids=match tag{
            Tag::String(id)=>vec![id.to_string()],
            Tag::List(ids)=>ids.iter().filter_map(|id|match id{Tag::String(id)=>Some(id.to_string()),_=>None}).collect(),
            _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid holder set")),
        };
        let keys=self.typed_keys(registry,&ids)?;
        self.key_set_of(registry,keys)
    }

    pub(in crate::api) fn key_set_tag(&self,set:Value)->Result<Tag>{
        if self.vm.heap.class(set)?==SET{return Ok(Tag::String(format!("#{}",self.text(set)?).into()));}
        let (_,entries)=self.set_entries(set)?;
        Ok(Tag::List(entries.into_iter().map(|id|Tag::String(id.into())).collect()))
    }

    pub(in crate::api) fn tag_set_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==REGISTRY_SET{
            let registry=arg(args,0)?;
            if self.vm.heap.class(registry)?!=KEY||!m.name.starts_with("keySet"){return Ok(None);}
            let mut keys=Vec::new();
            for value in args[1..].iter().copied(){
                let items=if self.vm.heap.class(value)?.starts_with('['){self.vm.heap.values(value)?.into_owned()}else{self.iterable_items(value)?};
                for item in items{
                    let key=if m.name=="keySetFromValues"{self.virtual_call(item,"getKey","()Lorg/bukkit/NamespacedKey;",&[])?}else{item};
                    keys.push(self.text(key)?.to_owned());
                }
            }
            let keys=self.typed_keys(registry,&keys)?;
            return self.key_set_of(registry,keys).map(Some);
        }
        let (registry,entries)=self.set_entries(this)?;
        Ok(Some(match m.name{
            "tagKey"|"registryKey"=>self.field(this,m.name),
            "size"=>Value::Int(entries.len() as i32),
            "isEmpty"=>entries.is_empty().into(),
            "contains"=>{
                let id=self.text(arg(args,0)?)?;
                entries.iter().any(|entry|entry==id).into()
            }
            "values"|"iterator"=>{
                let keys=self.typed_keys(self.field(this,"registryKey"),&entries)?;
                let list=self.list(keys)?;
                if m.name=="iterator"{self.virtual_call(list,"iterator","()Ljava/util/Iterator;",&[])?}else{list}
            }
            "resolve"=>{
                let Some(&(_,_,class))=TYPES.iter().find(|t|t.1==registry)else{return Ok(None)};
                let values=entries.iter().map(|entry|self.registry_entry(class,entry)).collect::<Result<Vec<_>>>()?;
                self.list(values)?
            }
            _=>return Ok(None),
        }))
    }
}
