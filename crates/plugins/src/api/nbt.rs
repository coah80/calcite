use std::io::{Read,Write};
use flate2::{Compression,read::GzDecoder,write::GzEncoder};
use calcite_nbt::{Accounter,Compound,Tag,read_named,write_named};

use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const ACCOUNTER:&str="net/minecraft/nbt/NbtAccounter";
const IO:&str="net/minecraft/nbt/NbtIo";
const TAG_TYPE:&str="net/minecraft/nbt/TagType";
const PARSER:&str="net/minecraft/nbt/TagParser";
const NAMES:[&str;13]=["END","BYTE","SHORT","INT","LONG","FLOAT","DOUBLE","BYTE[]","STRING","LIST","COMPOUND","INT[]","LONG[]"];
const BASE:&str="net/minecraft/nbt/Tag";
const NUMERIC:&str="net/minecraft/nbt/NumericTag";
const LIST:&str="net/minecraft/nbt/ListTag";
const COMPOUND:&str="net/minecraft/nbt/CompoundTag";
const TYPES:[&str;13]=[
    "net/minecraft/nbt/EndTag","net/minecraft/nbt/ByteTag","net/minecraft/nbt/ShortTag",
    "net/minecraft/nbt/IntTag","net/minecraft/nbt/LongTag","net/minecraft/nbt/FloatTag",
    "net/minecraft/nbt/DoubleTag","net/minecraft/nbt/ByteArrayTag","net/minecraft/nbt/StringTag",
    LIST,COMPOUND,"net/minecraft/nbt/IntArrayTag","net/minecraft/nbt/LongArrayTag",
];
const LIMIT:usize=2<<20;
const DEPTH:u32=64;

pub(crate) fn tag_class(class:&str)->bool{
    class.starts_with("net/minecraft/nbt/")&&TYPES.contains(&class)
}

pub(super) fn native(class:&str)->bool{
    class.starts_with("net/minecraft/nbt/")&&(matches!(class,TAG_TYPE|PARSER|ACCOUNTER|IO|BASE|NUMERIC)||TYPES.contains(&class))
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    match target{
        BASE=>TYPES.contains(&class)||class==NUMERIC,
        NUMERIC=>TYPES[1..=6].contains(&class),
        _=>false,
    }
}

fn invalid()->Fault{Fault::new("java/lang/IllegalArgumentException","invalid NBT value")}

fn kind_id(name:&str)->Option<u8>{
    Some(match name{
        "Byte"|"Boolean"=>1,"Short"=>2,"Int"=>3,"Long"=>4,"Float"=>5,"Double"=>6,"ByteArray"=>7,
        "String"=>8,"List"=>9,"Compound"=>10,"IntArray"=>11,"LongArray"=>12,
        _=>return None,
    })
}

impl Execution<'_>{
    pub(super) fn compress_nbt(&mut self,data:&Compound)->Result<Vec<u8>>{
        let mut bytes=Vec::new();
        if !write_named(data,&mut bytes).is_empty(){return Err(invalid());}
        self.charge(bytes.len())?;
        let mut writer=GzEncoder::new(Vec::new(),Compression::default());
        writer.write_all(&bytes)?;
        Ok(writer.finish()?)
    }

    pub(super) fn decompress_nbt(&mut self,input:&[u8],quota:usize)->Result<(Compound,u64)>{
        let mut bytes=Vec::new();
        let budget=quota.min(16<<20);
        GzDecoder::new(input).take(budget as u64+1).read_to_end(&mut bytes)?;
        if bytes.len()>budget{return Err(Fault::new("java/io/IOException","uncompressed NBT exceeds quota"));}
        self.charge(bytes.len())?;
        let mut accounter=Accounter::with_max_depth(budget as u64,DEPTH);
        let data=read_named(&bytes,&mut accounter)?;
        Ok((data,accounter.usage()))
    }

    pub(in crate::api) fn tag_primitive(&mut self,tag:&Tag)->Result<Value>{
        Ok(match tag{
            Tag::Byte(n)=>Value::Int(i32::from(*n)),
            Tag::Short(n)=>Value::Int(i32::from(*n)),
            Tag::Int(n)=>Value::Int(*n),
            Tag::Long(n)=>Value::Long(*n),
            Tag::Float(n)=>Value::Float(*n),
            Tag::Double(n)=>Value::Double(*n),
            Tag::String(s)=>self.string(s)?,
            Tag::ByteArray(bytes)=>self.allocate("[B",Data::Bytes(bytes.iter().map(|b|*b as u8).collect()))?,
            Tag::IntArray(ints)=>self.allocate("[I",Data::Values(ints.iter().copied().map(Value::Int).collect()))?,
            Tag::LongArray(longs)=>self.allocate("[J",Data::Values(longs.iter().copied().map(Value::Long).collect()))?,
            _=>return Err(invalid()),
        })
    }

    pub(in crate::api) fn primitive_tag(&mut self,id:u8,value:Value)->Result<Tag>{
        Ok(match id{
            1=>Tag::Byte(self.adapt(value,"B")?.int()? as i8),
            2=>Tag::Short(self.adapt(value,"S")?.int()? as i16),
            3=>Tag::Int(self.adapt(value,"I")?.int()?),
            4=>Tag::Long(self.adapt(value,"J")?.long()?),
            5=>Tag::Float(self.adapt(value,"F")?.float()?),
            6=>Tag::Double(self.adapt(value,"D")?.double()?),
            7=>Tag::ByteArray(self.bytes(value)?.iter().map(|&b|b as i8).collect()),
            8=>Tag::String(self.text(value)?.to_owned()),
            11=>Tag::IntArray(self.vm.heap.values(value)?.iter().copied().map(Value::int).collect::<Result<_>>()?),
            12=>Tag::LongArray(self.vm.heap.values(value)?.iter().copied().map(Value::long).collect::<Result<_>>()?),
            _=>return Err(invalid()),
        })
    }

    pub(in crate::api) fn native_tag(&mut self,tag:&Tag)->Result<Value>{
        self.tag_object(tag,false)
    }

    pub(in crate::api) fn tag_object(&mut self,tag:&Tag,java:bool)->Result<Value>{
        self.charge(3)?;
        let class=TYPES[tag.type_id() as usize];
        match tag{
            Tag::Compound(data)=>{
                let mut fields=Vec::with_capacity(data.len());
                for (key,value) in data.iter(){fields.push((self.string(key)?,self.tag_object(value,java)?));}
                self.allocate(if java{"java/util/LinkedHashMap"}else{COMPOUND},Data::Map(fields))
            }
            Tag::List(list)=>{
                let entries=list.iter().map(|entry|self.tag_object(entry,java)).collect::<Result<Vec<_>>>()?;
                self.allocate(if java{"java/util/ArrayList"}else{LIST},Data::Values(entries))
            }
            _=>{
                let value=self.tag_primitive(tag)?;
                if !java {return self.boxed(class,value);}
                let kind=match tag{
                    Tag::Byte(_)=>"java/lang/Byte", Tag::Short(_)=>"java/lang/Short", Tag::Int(_)=>"java/lang/Integer",
                    Tag::Long(_)=>"java/lang/Long",Tag::Float(_)=>"java/lang/Float",Tag::Double(_)=>"java/lang/Double",
                    _=>return Ok(value)
                };
                self.boxed(kind,value)
            }
        }
    }

    pub(in crate::api) fn native_compound(&mut self,value:Value)->Result<Compound>{
        let Tag::Compound(data)=self.stored_tag(value,0,&mut (16<<20))?else{return Err(invalid())};
        Ok(data)
    }

    pub(in crate::api) fn stored_tag(&mut self,value:Value,depth:u32,budget:&mut usize)->Result<Tag>{
        if depth>DEPTH{return Err(invalid());}
        self.charge(3)?;
        *budget=budget.checked_sub(size_of::<Tag>()).ok_or_else(invalid)?;
        let class=self.vm.heap.class(value)?;
        match class{
            COMPOUND=>{
                let mut data=Compound::new();
                for (name,entry) in self.pairs(value)?.to_vec(){
                    *budget=budget.checked_sub(self.text(name)?.len()).ok_or_else(invalid)?;
                    data.insert(self.text(name)?.to_owned(),self.stored_tag(entry,depth+1,budget)?);
                }
                Ok(Tag::Compound(data))
            }
            LIST=>{
                let items=self.vm.heap.values(value)?.to_vec().into_iter()
                    .map(|item|self.stored_tag(item,depth+1,budget)).collect::<Result<Vec<_>>>()?;
                Ok(Tag::List(items))
            }
            _=>{
                let id=TYPES.iter().position(|&s|s==class).ok_or_else(invalid)?;
                let raw=self.field(value,"value");
                let bytes=match id{
                    7=>self.bytes(raw)?.len(),
                    8=>self.text(raw)?.len(),
                    11|12=>self.vm.heap.values(raw)?.len()*8,
                    _=>0,
                };
                *budget=budget.checked_sub(bytes).ok_or_else(invalid)?;
                self.primitive_tag(id as u8,raw)
            }
        }
    }

    fn read_native_tag(&mut self,path:Value,counter:Value,stream:bool)->Result<Value>{
        let player=if stream{None}else{self.player_record(path)};
        let bytes=if stream{self.remaining_bytes(path)?}else{
            let source=if let Some((_,file))=&player{file.clone()}else{self.file_path(path)?};
            self.read_file(&source)?
        };
        let quota=self.field(counter,"quota").long().unwrap_or(LIMIT as i64);
        let spent=self.field(counter,"usage").long().unwrap_or_default();
        let (mut data,usage)=self.decompress_nbt(&bytes,quota.saturating_sub(spent).max(0) as usize)?;
        if counter!=Value::Null{self.put(counter,"usage",Value::Long(spent.saturating_add(usage as i64)))?;}
        if let Some((id,_))=player && let Some(name)=self.server_mut()?.profile_name(id){
            let mut meta=data.compound("bukkit").cloned().unwrap_or_default();
            meta.insert("lastKnownName".to_owned(),Tag::String(name));
            data.insert("bukkit".to_owned(),Tag::Compound(meta));
        }
        self.native_tag(&Tag::Compound(data))
    }

    fn native_field(&mut self,value:Value,kind:&str,m:Member<'_>,default:Value)->Result<Option<Value>>{
        let kind=kind.strip_suffix("OrEmpty").or_else(||kind.strip_suffix("Or")).unwrap_or(kind);
        let Some(id)=kind_id(kind) else{return Ok(None)};
        let class=self.vm.heap.class(value).ok();
        let optional=m.result()=="Ljava/util/Optional;";
        let matches=class==Some(TYPES[id as usize]);
        let mut result=if matches {
            if matches!(id,9|10){value}else{self.field(value,"value")}
        }else if id<=6&&class.is_some_and(|s|TYPES[1..=6].contains(&s)){
            let number=self.field(value,"value").number()?;
            match id{
                1=>Value::Int(number as i8 as i32),2=>Value::Int(number as i16 as i32),
                3=>Value::Int(number as i32),4=>Value::Long(number as i64),
                5=>Value::Float(number as f32),_=>Value::Double(number),
            }
        }else{Value::Null};
        if kind=="Boolean"&&result!=Value::Null{result=result.truth().into();}
        if optional{
            if result!=Value::Null&&id<=6{
                let boxed=if kind=="Boolean"{"java/lang/Boolean"}else{["","java/lang/Byte","java/lang/Short","java/lang/Integer","java/lang/Long","java/lang/Float","java/lang/Double"][id as usize]};
                result=self.boxed(boxed,result)?;
            }
            result=self.boxed("java/util/Optional",result)?;
        }else if result==Value::Null{
            result=if default!=Value::Null{default}else{match id{
                1..=3=>Value::Int(0),4=>Value::Long(0),5=>Value::Float(0.),6=>Value::Double(0.),
                7=>self.allocate("[B",Data::Bytes(Vec::new()))?,8=>self.string("")?,
                9=>self.allocate(LIST,Data::Values(Vec::new()))?,10=>self.allocate(COMPOUND,Data::Map(Vec::new()))?,
                11|12=>self.allocate(if id==11{"[I"}else{"[J"},Data::Values(Vec::new()))?,
                _=>Value::Null,
            }};
        }
        Ok(Some(result))
    }

    fn merge_tags(&mut self,into:Value,from:&Compound)->Result<()>{
        for (key,tag) in from.iter_java_order(){
            self.charge(1)?;
            let name=self.string(key)?;
            if let Tag::Compound(data)=tag
                &&let Some((_,old))=self.pairs(into)?.iter().find(|(name,_)|self.text(*name).ok()==Some(key))
                &&self.vm.heap.class(*old)?==COMPOUND{
                self.merge_tags(*old,data)?;
            }else{
                let value=self.native_tag(tag)?;
                self.map_put(into,name,value)?;
            }
        }
        Ok(())
    }

    pub(crate) fn tag_text(&mut self,value:Value)->Result<String>{
        Ok(self.stored_tag(value,0,&mut (16<<20))?.to_string())
    }

    pub(crate) fn nbt_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Null,Int,Long};
        let first=||arg(args,0);
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        let mutates=class==COMPOUND&&(m.name.starts_with("put")||matches!(m.name,"remove"|"clear"|"merge"));
        let result=match (class,m.name){
            (TAG_TYPE,"getName")=>self.string(self.text(this)?.to_owned())?,
            (TAG_TYPE,"getPrettyName")=>self.string(format!("TAG_{}",self.text(this)?.replace("[]","_ARRAY")))?,
            (PARSER,"parseCompoundFully"|"parseTag"|"parseFully")=>{
                let tag=calcite_snbt::parse_snbt(self.text(first()?)?).map_err(|err|Fault::new("com/mojang/brigadier/exceptions/CommandSyntaxException",err))?;
                if m.result()=="Lnet/minecraft/nbt/CompoundTag;"&&!matches!(tag,Tag::Compound(_)){
                    return Err(Fault::new("com/mojang/brigadier/exceptions/CommandSyntaxException","expected compound"));
                }
                self.native_tag(&tag)?
            }
            (ACCOUNTER,"create"|"unlimitedHeap")=>{
                let quota=if m.name=="create"{first()?.long()?}else{i64::MAX};
                let object=self.new_object(ACCOUNTER)?;
                self.put(object,"quota",Long(quota))?;
                self.put(object,"usage",Long(0))?;
                object
            }
            (ACCOUNTER,"getUsage")=>self.field(this,"usage"),
            (ACCOUNTER,"getDepth")=>Int(0),
            (IO,"readCompressed")=>self.read_native_tag(first()?,args.get(1).copied().unwrap_or_default(),m.descriptor.starts_with("(Ljava/io/InputStream;"))?,
            (IO,"writeCompressed")=>{
                let target=arg(args,1)?;
                let data=self.native_compound(first()?)?;
                let bytes=self.compress_nbt(&data)?;
                if m.descriptor.contains("Ljava/io/OutputStream;"){
                    self.stream_write(target,&bytes)?;
                    self.virtual_call(target,"close","()V",&[])?;
                }
                else{let path=self.file_path(target)?;self.write_file(&path,&bytes)?;}
                Null
            }
            (COMPOUND,"<init>")=>{
                let entries=if args.is_empty(){Vec::new()}else{self.pairs(first()?)?.to_vec()};
                self.object_mut(this)?.data=Data::Map(entries);
                Null
            }
            (LIST,"<init>")=>{
                let entries=if args.is_empty(){Vec::new()}else{self.vm.heap.values(first()?)?.to_vec()};
                self.object_mut(this)?.data=Data::Values(entries);
                Null
            }
            (_,"<init>") if TYPES.contains(&class)=>{
                if class!=TYPES[0]{
                    let id=TYPES.iter().position(|&s|s==class).ok_or_else(invalid)? as u8;
                    let value=first()?;
                    self.primitive_tag(id,value)?;
                    self.put(this,"value",value)?;
                }
                Null
            }
            (COMPOUND,"merge")=>{
                let data=self.native_compound(first()?)?;
                self.merge_tags(this,&data)?;
                this
            }
            (COMPOUND,"clear")=>{self.pairs_mut(this)?.clear();Null}
            (COMPOUND,"size")=>Int(self.pairs(this)?.len() as i32),
            (COMPOUND,"isEmpty")=>self.pairs(this)?.is_empty().into(),
            (COMPOUND,"keySet"|"getAllKeys"|"values")=>{
                let entries=self.pairs(this)?.iter().map(|&(name,value)|if m.name=="values"{value}else{name}).collect();
                if m.name=="values"{self.list(entries)?}else{self.set(entries)?}
            }
            (COMPOUND,"get"|"contains"|"remove")=>{
                let key=first()?;
                let index=self.pairs(this)?.iter().position(|&(k,_)|self.equal(k,key));
                if m.name=="contains"{index.is_some().into()}
                else if let Some(index)=index{
                    if m.name=="remove"{self.pairs_mut(this)?.remove(index).1}else{self.pairs(this)?[index].1}
                }else{Null}
            }
            (COMPOUND,name) if name.starts_with("put")=>{
                let value=arg(args,1)?;
                let tag=if name=="put"{value}
                    else if let Some(id)=kind_id(&name[3..]){
                        let raw=self.primitive_tag(id,value)?;
                        self.native_tag(&raw)?
                    }else{return Ok(None);};
                self.map_put(this,first()?,tag)?
            }
            (COMPOUND,name) if name.starts_with("get")&&!args.is_empty()=>{
                let key=first()?;
                let value=self.pairs(this)?.iter().find(|(k,_)|self.equal(*k,key)).map(|(_,v)|*v).unwrap_or_default();
                return self.native_field(value,&name[3..],m,args.get(1).copied().unwrap_or_default());
            }
            (LIST,"size")=>Int(self.vm.heap.values(this)?.len() as i32),
            (LIST,"isEmpty")=>self.vm.heap.values(this)?.is_empty().into(),
            (LIST,"add") if args.len()==1=>{self.vm.heap.append_element(this,first()?)?;true.into()}
            (LIST,"get")=>*self.vm.heap.values(this)?.get(first()?.int()? as usize).ok_or_else(invalid)?,
            (LIST,"set"|"remove"|"add"|"addTag"|"setTag")=>{
                let index=first()?.int()? as usize;
                let Data::Values(entries)=&mut self.object_mut(this)?.data else{return Err(invalid())};
                if index>entries.len()||index==entries.len()&&!matches!(m.name,"add"|"addTag"){return Err(Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()));}
                match m.name{
                    "remove"=>entries.remove(index),
                    "add"|"addTag"=>{entries.insert(index,arg(args,1)?);if m.name=="addTag"{true.into()}else{Null}}
                    "setTag"=>{entries[index]=arg(args,1)?;true.into()}
                    _=>std::mem::replace(&mut entries[index],arg(args,1)?)
                }
            }
            (LIST,"clear")=>{self.object_mut(this)?.data=Data::Values(Vec::new());Null}
            (LIST,name) if name.starts_with("get")&&!args.is_empty()=>{
                let value=self.vm.heap.values(this)?.get(first()?.int()? as usize).copied().unwrap_or_default();
                return self.native_field(value,&name[3..],m,args.get(1).copied().unwrap_or_default());
            }
            (LIST,"iterator")=>self.iterator_of(self.vm.heap.values(this)?.to_vec())?,
            (_,"getType"|"getId")=>{
                let index=TYPES.iter().position(|&s|s==class).ok_or_else(invalid)?;
                if m.name=="getType"{self.named(TAG_TYPE,NAMES[index])?}else{Int(index as i32)}
            }
            (_,"hashCode")=>Int(calcite_java_core::string_hash(&self.tag_text(this)?)),
            (_,"equals")=>{
                let other=first()?;
                if self.vm.heap.class(other).ok()!=Some(class){false.into()}
                else{(self.stored_tag(this,0,&mut (16<<20))?==self.stored_tag(other,0,&mut (16<<20))?).into()}
            }
            (_,"copy"|"toString")=>{
                let tag=self.stored_tag(this,0,&mut (16<<20))?;
                if m.name=="copy"{self.native_tag(&tag)?}else{self.string(tag.to_string())?}
            }
            (_,"valueOf"|"value")=>{
                if this!=Null{self.field(this,"value")}else{
                    let id=TYPES.iter().position(|&s|s==class).ok_or_else(invalid)?;
                    let value=self.primitive_tag(id as u8,first()?)?;
                    self.native_tag(&value)?
                }
            }
            (_,name) if name.starts_with("as")=>return self.native_field(this,&name[2..],m,args.first().copied().unwrap_or_default()),
            _=>return Ok(None),
        };
        if mutates{self.update_custom_tag(this)?;}
        Ok(Some(result))
    }
}
