use calcite_nbt::{Accounter,Compound,Tag,read_named,write_named};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::{set_tag,CRAFT_PDC};
use crate::DataHolder;

pub(in crate::api) const DATA_TYPE:&str="org/bukkit/persistence/PersistentDataType";
const CONTAINER:&str="org/bukkit/persistence/PersistentDataContainer";
const VIEW:&str="io/papermc/paper/persistence/PersistentDataContainerView";
const CONTEXT:&str="org/bukkit/persistence/PersistentDataAdapterContext";
const LISTS:&str="org/bukkit/persistence/ListPersistentDataTypeProvider";
const LIST:&str="org/bukkit/persistence/ListPersistentDataType";
const CUSTOM_DATA:&str="minecraft:custom_data";
const VALUES:&str="PublicBukkitValues";
const MAX_DEPTH:u32=32;
const LIMIT:u64=2<<20;

pub(super) fn native(name:&str)->bool{matches!(name,CRAFT_PDC|CONTAINER|VIEW|CONTEXT|LISTS|LIST|DATA_TYPE|"org/bukkit/persistence/PersistentDataHolder"|"io/papermc/paper/persistence/PersistentDataViewHolder")}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!(name,CONTAINER|CRAFT_PDC)&&matches!(target,CONTAINER|CRAFT_PDC|VIEW)||name==LIST&&target==DATA_TYPE
}

fn primitive(name:&str)->Option<(&'static str,u8)>{
    Some(match name{
        "BYTE"|"BOOLEAN"=>("java/lang/Byte",1),
        "SHORT"=>("java/lang/Short",2),
        "INTEGER"=>("java/lang/Integer",3),
        "LONG"=>("java/lang/Long",4),
        "FLOAT"=>("java/lang/Float",5),
        "DOUBLE"=>("java/lang/Double",6),
        "BYTE_ARRAY"=>("[B",7),
        "STRING"=>("java/lang/String",8),
        "TAG_CONTAINER_ARRAY"=>("[Lorg/bukkit/persistence/PersistentDataContainer;",9),
        "LIST"=>("java/util/List",9),
        "TAG_CONTAINER"=>(CONTAINER,10),
        "INTEGER_ARRAY"=>("[I",11),
        "LONG_ARRAY"=>("[J",12),
        _=>return None,
    })
}

fn invalid()->Fault{Fault::new("java/lang/IllegalArgumentException","incompatible persistent data type")}

fn encoded(data:&Compound)->Result<Vec<u8>>{
    let mut bytes=Vec::new();
    if !write_named(data,&mut bytes).is_empty()||bytes.len()>LIMIT as usize{return Err(invalid());}
    Ok(bytes)
}

fn decoded(bytes:&[u8])->Result<Compound>{
    Ok(read_named(bytes,&mut Accounter::with_max_depth(LIMIT,64))?)
}

impl Execution<'_>{
    pub(in crate::api) fn data_type(&mut self,name:&str)->Result<Value>{
        if name=="LIST"{return self.named(LISTS,name);}
        primitive(name).ok_or_else(||Fault::new("java/lang/NoSuchFieldError",name))?;
        self.named(DATA_TYPE,name)
    }

    pub(super) fn data_view(&mut self,item:Value,write:bool)->Result<Value>{
        let view=self.new_object(if write{CONTAINER}else{VIEW})?;
        self.put(view,"item",item)?;
        Ok(view)
    }

    pub(in crate::api) fn holder_data_view(&mut self,holder:Value)->Result<Value>{
        let cached=self.field(holder,"persistentValues");
        if cached!=Value::Null {return Ok(cached);}
        let view=self.new_object(CONTAINER)?;
        self.put(view,"holder",holder)?;
        self.put(holder,"persistentValues",view)?;
        Ok(view)
    }

    fn data_holder(&self,container:Value)->Result<Option<DataHolder>>{
        let holder=self.field(container,"holder");
        if holder==Value::Null{return Ok(None);}
        Ok(Some(match self.vm.heap.class(holder)?{
            crate::api::location::CHUNK=>DataHolder::Chunk(self.level_index(self.field(holder,"world"))?,
                self.field(holder,"x").int()?,self.field(holder,"z").int()?),
            crate::api::worlds::WORLD=>DataHolder::World(self.level_index(holder)?),
            _=>DataHolder::Entity(self.id(holder)?)
        }))
    }

    pub(in crate::api) fn capture_tile_values(&mut self,state:Value,level:usize,pos:[i32;3])->Result<()>{
        let values=self.server()?.persistent_values(DataHolder::Tile(level,pos)).unwrap_or_default();
        let data=self.standalone_data(&values)?;
        self.put(state,"persistentValues",data)
    }

    pub(in crate::api) fn apply_tile_values(&mut self,state:Value,level:usize,pos:[i32;3])->Result<bool>{
        let view=self.field(state,"persistentValues");
        if view==Value::Null{return Ok(true);}
        let values=self.persistent_values(view)?;
        self.charge(self.bytes(view)?.len()/16+1)?;
        Ok(self.server_mut()?.set_persistent_values(DataHolder::Tile(level,pos),values))
    }

    pub(super) fn standalone_data(&mut self,values:&Compound)->Result<Value>{
        self.allocate(CONTAINER,Data::Bytes(encoded(values)?))
    }

    pub(super) fn persistent_values(&self,container:Value)->Result<Compound>{
        if self.field(container,"expired").truth(){return Err(Fault::new("java/lang/IllegalStateException","item edit has ended"));}
        if let Some(holder)=self.data_holder(container)?{
            return self.server()?.persistent_values(holder).ok_or_else(||Fault::invalid("persistent data holder unavailable"));
        }
        let item=self.field(container,"item");
        if item==Value::Null{return decoded(self.bytes(container)?);}
        let data=self.item_data(item)?.components()?;
        Ok(data.compound(CUSTOM_DATA).and_then(|data|data.compound(VALUES)).cloned().unwrap_or_default())
    }

    fn update_persistent(&mut self,container:Value,values:Compound)->Result<()>{
        if self.vm.heap.class(container)?!=CONTAINER||self.field(container,"expired").truth(){
            return Err(Fault::new("java/lang/UnsupportedOperationException","read-only persistent data"));
        }
        let item=self.field(container,"item");
        if item==Value::Null{
            let bytes=encoded(&values)?;
            decoded(&bytes)?;
            if let Some(holder)=self.data_holder(container)?{
                self.charge(bytes.len()/16+1)?;
                if !self.server_mut()?.set_persistent_values(holder,values) {
                    return Err(Fault::invalid("persistent data holder unavailable"));
                }
                return Ok(());
            }
            self.vm.heap.reserve(bytes.len())?;
            self.object_mut(container)?.data=Data::Bytes(bytes);
        }else{
            let mut components=self.item_data(item)?.components()?;
            let mut custom=components.compound(CUSTOM_DATA).cloned().unwrap_or_default();
            set_tag(&mut custom,VALUES,(!values.is_empty()).then_some(Tag::Compound(values)));
            set_tag(&mut components,CUSTOM_DATA,(!custom.is_empty()).then_some(Tag::Compound(custom)));
            self.set_item_data(item,&components)?;
        }
        Ok(())
    }

    fn adapter_type(&mut self,ty:Value)->Result<(Value,bool)>{
        if matches!(self.vm.heap.class(ty)?,DATA_TYPE|LIST){return Ok((ty,false));}
        let class=self.virtual_call(ty,"getPrimitiveType","()Ljava/lang/Class;",&[])?;
        let name=self.text(class)?;
        let primitive_name=["BYTE","SHORT","INTEGER","LONG","FLOAT","DOUBLE","STRING","BYTE_ARRAY","INTEGER_ARRAY","LONG_ARRAY","TAG_CONTAINER","TAG_CONTAINER_ARRAY"]
            .into_iter().find(|n|primitive(n).is_some_and(|(class,_)|class==name)).ok_or_else(invalid)?;
        Ok((self.data_type(primitive_name)?,true))
    }

    fn adapter_call(&mut self,ty:Value,method:&str,value:Value)->Result<Value>{
        let context=self.named(CONTEXT,"data")?;
        self.virtual_call(ty,method,"(Ljava/lang/Object;Lorg/bukkit/persistence/PersistentDataAdapterContext;)Ljava/lang/Object;",&[value,context])
    }

    fn data_element(&mut self,ty:Value)->Result<Value>{
        if self.vm.heap.class(ty)?==LIST{Ok(self.field(ty,"element"))}else{self.data_type("TAG_CONTAINER")}
    }

    fn to_tag(&mut self,ty:Value,value:Value,depth:u32)->Result<Tag>{
        if depth>MAX_DEPTH||value==Value::Null{return Err(invalid());}
        self.charge(4)?;
        let (primitive,custom)=self.adapter_type(ty)?;
        let value=if custom{self.adapter_call(ty,"toPrimitive",value)?}else{value};
        Ok(match self.text(primitive)?{
            "BOOLEAN"=>Tag::Byte(self.adapt(value,"Z")?.truth() as i8),
            "TAG_CONTAINER"=>Tag::Compound(self.persistent_values(value)?),
            "LIST"|"TAG_CONTAINER_ARRAY"=>{
                let element=self.data_element(primitive)?;
                let values=self.iterable_items(value)?;
                let mut remaining=LIMIT as usize;
                let mut entries=Vec::new();
                for entry in values{
                    let tag=self.to_tag(element,entry,depth+1)?;
                    let mut buffer=Vec::new();
                    calcite_nbt::write_any(Some(&tag),&mut buffer);
                    remaining=remaining.checked_sub(buffer.len()+size_of::<Tag>()).ok_or_else(invalid)?;
                    entries.push(tag);
                }
                Tag::List(entries)
            }
            name=>self.primitive_tag(self::primitive(name).ok_or_else(invalid)?.1,value)?,
        })
    }

    fn persistent_tag_matches(&mut self,ty:Value,tag:&Tag,depth:u32)->Result<bool>{
        if depth>MAX_DEPTH{return Err(invalid());}
        let (native,_)=self.adapter_type(ty)?;
        let (_,kind)=primitive(self.text(native)?).ok_or_else(invalid)?;
        if tag.type_id()!=kind{return Ok(false);}
        if let Tag::List(items)=tag && let Some(first)=items.first(){
            let element=self.data_element(native)?;
            return self.persistent_tag_matches(element,first,depth+1);
        }
        Ok(true)
    }

    fn persistent_value(&mut self,ty:Value,tag:&Tag,depth:u32)->Result<Value>{
        if depth>MAX_DEPTH{return Err(invalid());}
        self.charge(4)?;
        let (native,custom)=self.adapter_type(ty)?;
        let (class,kind)=primitive(self.text(native)?).ok_or_else(invalid)?;
        if tag.type_id()!=kind{return Err(invalid());}
        let value=match tag{
            Tag::Byte(b) if self.text(native)?=="BOOLEAN"=>self.boxed("java/lang/Boolean",(*b!=0).into())?,
            Tag::Compound(c)=>self.standalone_data(c)?,
            Tag::Byte(_)|Tag::Short(_)|Tag::Int(_)|Tag::Long(_)|Tag::Float(_)|Tag::Double(_)=>{
                let raw=self.tag_primitive(tag)?;
                self.boxed(class,raw)?
            }
            Tag::String(_)|Tag::ByteArray(_)|Tag::IntArray(_)|Tag::LongArray(_)=>self.tag_primitive(tag)?,
            Tag::List(items)=>{
                let element=self.data_element(native)?;
                let entries=items.iter().map(|tag|self.persistent_value(element,tag,depth+1)).collect::<Result<Vec<_>>>()?;
                if class.starts_with('['){self.allocate(class,Data::Values(entries))?}else{self.list(entries)?}
            }
        };
        if custom{self.adapter_call(ty,"fromPrimitive",value)}else{Ok(value)}
    }

    pub(crate) fn sync_persistent_map(&mut self,map:Value,source:Value,write:bool)->Result<()>{
        let tag=self.copy_object(map,"net/minecraft/nbt/CompoundTag")?;
        let current=self.native_compound(tag)?;
        if write{
            return self.update_persistent(source,current);
        }
        let data=self.persistent_values(source)?;
        if data!=current{
            let tag=self.native_tag(&Tag::Compound(data))?;
            let entries=self.pairs(tag)?.to_vec();
            self.vm.heap.reserve(size_of_val(entries.as_slice()))?;
            *self.pairs_mut(map)?=entries;
        }
        Ok(())
    }

    pub(super) fn persistent_data(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        match self.vm.heap.class(this).unwrap_or(m.class){
            LISTS=>{
                let ty=match m.name{
                    "listTypeFrom"=>first()?,
                    "dataContainers"=>self.data_type("TAG_CONTAINER")?,
                    "bytes"|"shorts"|"integers"|"longs"|"floats"|"doubles"|"booleans"|"strings"=>self.data_type(&m.name.trim_end_matches('s').to_ascii_uppercase())?,
                    "byteArrays"=>self.data_type("BYTE_ARRAY")?,
                    "integerArrays"=>self.data_type("INTEGER_ARRAY")?,
                    "longArrays"=>self.data_type("LONG_ARRAY")?,
                    _=>return Ok(None),
                };
                let list=self.allocate(LIST,Data::Text("LIST".into()))?;
                self.put(list,"element",ty)?;
                return Ok(Some(list));
            }
            LIST|DATA_TYPE=>{
                let name=self.text(this)?;
                let (class,_)=primitive(name).ok_or_else(invalid)?;
                let value=match m.name{
                    "getPrimitiveType"=>self.vm.heap.class_object(0,class)?,
                    "getComplexType"=>self.vm.heap.class_object(0,if name=="BOOLEAN"{"java/lang/Boolean"}else{class})?,
                    "elementType"=>self.field(this,"element"),
                    "toPrimitive"|"fromPrimitive" if name=="BOOLEAN"=>{
                        let b=self.adapt(first()?,"I")?.truth();
                        self.boxed(if m.name=="toPrimitive"{class}else{"java/lang/Boolean"},b.into())?
                    }
                    "toPrimitive"|"fromPrimitive"=>first()?,
                    _=>return Ok(None),
                };
                return Ok(Some(value));
            }
            CONTEXT if m.name=="newPersistentDataContainer"=>return self.standalone_data(&Compound::new()).map(Some),
            CRAFT_PDC|CONTAINER|VIEW=>(),
            _=>return Ok(None),
        }
        let mut data=self.persistent_values(this)?;
        let result=match m.name{
            "isEmpty"=>data.is_empty().into(),
            "getAdapterContext"=>self.named(CONTEXT,"data")?,
            "getKeys"=>{
                let keys=data.keys().map(|key|self.key(key)).collect::<Result<Vec<_>>>()?;
                self.set(keys)?
            }
            "toTagCompound"=>self.native_tag(&Tag::Compound(data))?,
            "getRaw"=>{
                let tag=self.native_tag(&Tag::Compound(data))?;
                let map=self.copy_object(tag,"java/util/LinkedHashMap")?;
                self.put(map,"persistentSource",this)?;
                map
            }
            "putAll"=>{
                let additions=self.native_compound(first()?)?;
                for (key,tag) in additions.iter(){data.insert(key.into(),tag.clone());}
                self.update_persistent(this,data)?;
                Null
            }
            "serializeToBytes"=>self.allocate("[B",Data::Bytes(encoded(&data)?))?,
            "copyTo"|"readFromBytes"=>{
                let (source,target)=if m.name=="copyTo"{(data,first()?)}else{(decoded(self.bytes(first()?)?)?,this)};
                let replace=args.get(1).is_none_or(|value|value.truth());
                let mut dest=if replace&&m.name=="readFromBytes"{Compound::new()}else{self.persistent_values(target)?};
                for (key,tag) in source.iter(){
                    if replace||m.name=="readFromBytes"||!dest.contains_key(key){dest.insert(key.into(),tag.clone());}
                }
                self.update_persistent(target,dest)?;
                Null
            }
            "remove"|"set"=>{
                let key=self.text(first()?)?.to_owned();
                if m.name=="remove"{data.remove(&key);}else{
                    let tag=self.to_tag(arg(args,1)?,arg(args,2)?,0)?;
                    data.insert(key,tag);
                }
                self.update_persistent(this,data)?;
                Null
            }
            "get"|"getOrDefault"|"has"=>{
                if let Some(tag)=data.get(self.text(first()?)?){
                    if m.name=="has"{(args.len()==1||self.persistent_tag_matches(arg(args,1)?,tag,0)?).into()}
                    else{self.persistent_value(arg(args,1)?,tag,0)?}
                }else if m.name=="has"{false.into()}
                else if m.name=="getOrDefault"{arg(args,2)?}
                else{Null}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
