use calcite_nbt::{Accounter,Tag};
use crate::vm::{Data,Execution,Member,Result,Value};
use super::arg;

const MAP:&str="org/cloudburstmc/nbt/NbtMap";
const BACKING:&str="org/cloudburstmc/nbt/NbtMap.map";
const HASH:&str="org/cloudburstmc/nbt/NbtMap.hashCode";
const HASHED:&str="org/cloudburstmc/nbt/NbtMap.hashCodeGenerated";

impl Execution<'_>{
    fn compound_backing(&self,compound:Value)->Option<Value>{
        if self.vm.heap.class(compound).ok()!=Some(MAP){return None;}
        let map=self.field(compound,BACKING);
        if !matches!(self.vm.heap.class(map).ok()?, "java/util/LinkedHashMap"|"java/util/HashMap"){return None;}
        self.pairs(map).ok()?;
        Some(map)
    }

    fn compound_hash(&mut self,compound:Value,map:Value)->Result<Value>{
        if self.field(compound,HASHED).truth(){return Ok(self.field(compound,HASH));}
        let mut hash=0i32;
        let pairs=self.pairs(map)?.to_vec();
        self.charge(pairs.len())?;
        for (key,value) in pairs{
            let key=calcite_java_core::string_hash(self.text(key)?);
            let value=match self.vm.heap.class(value)?{
                "[B"|"[I"|"[J"=>self.array_hash(value,false,0)?,
                _=>self.component_hash(value,"Ljava/lang/Object;")?
            };
            hash=hash.wrapping_add(key^value);
        }
        self.put(compound,HASH,Value::Int(hash))?;
        self.put(compound,HASHED,true.into())?;
        Ok(Value::Int(hash))
    }

    fn compound_equals(&mut self,left:Value,map:Value,right:Value,other:Value)->Result<bool>{
        if left==right{return Ok(true);}
        if self.pairs(map)?.len()!=self.pairs(other)?.len(){return Ok(false);}
        if self.field(left,HASHED).truth()&&self.field(right,HASHED).truth()&&self.field(left,HASH)!=self.field(right,HASH){
            return Ok(false);
        }
        for (key,value) in self.pairs(map)?.to_vec(){
            let Some(index)=self.collection_index(other,key)?else{return Ok(false)};
            if !self.arrays_equal(value,self.pairs(other)?[index].1,true,0)?{return Ok(false);}
        }
        Ok(true)
    }

    pub(crate) fn cloudburst_nbt(&mut self,class:&str,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.name=="intern"{
            let (kind,ty,bits)=match (class,m.descriptor,args){
                ("org/cloudburstmc/nbt/IntegerInternPool","(I)Ljava/lang/Integer;",[Value::Int(n)])=>{
                    if i8::try_from(*n).is_ok(){return self.boxed("java/lang/Integer",args[0]).map(Some);}
                    (b'I',"java/lang/Integer",*n as u32)
                }
                ("org/cloudburstmc/nbt/FloatInternPool","(F)Ljava/lang/Float;",[Value::Float(n)])=>
                    (b'F',"java/lang/Float",if n.is_nan(){f32::NAN.to_bits()}else{n.to_bits()}),
                _=>return Ok(None)
            };
            let key=(self.owner,kind,bits);
            if let Some(&value)=self.vm.heap.weak_numbers.get(&key){return Ok(Some(value));}
            let value=self.boxed(ty,args[0])?;
            self.vm.heap.weak_numbers.insert(key,value);
            return Ok(Some(value));
        }
        if class==INPUT&&m.name=="readTag"&&m.descriptor=="()Ljava/lang/Object;"{
            return self.cloudburst_input(this);
        }
        if class!=MAP||!matches!(m.name,"getString"|"hashCode"|"equals"|"toBuilder"){return Ok(None);}
        let Some(map)=self.compound_backing(this)else{return Ok(None)};
        let value=match (m.name,m.descriptor){
            ("getString","(Ljava/lang/String;)Ljava/lang/String;"|"(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;")=>{
                if let Some(index)=self.collection_index(map,arg(args,0)?)?
                    &&let value=self.pairs(map)?[index].1&&self.vm.heap.class(value).ok()==Some("java/lang/String"){value}
                else if let Some(&fallback)=args.get(1){fallback}else{self.vm.heap.intern("")?}
            }
            ("hashCode","()I")=>self.compound_hash(this,map)?,
            ("equals","(Ljava/lang/Object;)Z")=>{
                let right=arg(args,0)?;
                let Some(other)=self.compound_backing(right)else{return Ok(None)};
                self.compound_equals(this,map,right,other)?.into()
            }
            ("toBuilder","()Lorg/cloudburstmc/nbt/NbtMapBuilder;")=>{
                let mut entries=self.pairs(map)?.to_vec();
                self.charge(entries.len())?;
                for (_,value) in &mut entries{
                    if let class @ ("[B"|"[I"|"[J")=self.vm.heap.class(*value)?{
                        *value=self.copy_object(*value,&class.to_owned())?;
                    }
                }
                let builder=self.new_object("org/cloudburstmc/nbt/NbtMapBuilder")?;
                self.vm.heap.reserve(entries.capacity()*size_of::<(Value,Value)>())?;
                self.object_mut(builder)?.data=Data::Map(entries);
                builder
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}

const INPUT:&str="org/cloudburstmc/nbt/NBTInputStream";
const TYPE:&str="org/cloudburstmc/nbt/NbtType";
const LIST:&str="org/cloudburstmc/nbt/NbtList";
const LIMITED:&str="org/cloudburstmc/nbt/util/stream/LimitedDataInput";

fn supported(tag:&Tag,depth:usize)->bool{
    if depth==0{return false;}
    match tag{
        Tag::List(items)=>!items.is_empty()&&items.iter().all(|item|supported(item,depth-1)),
        Tag::Compound(map)=>map.values().all(|item|supported(item,depth-1)),
        Tag::ByteArray(_)|Tag::IntArray(_)|Tag::LongArray(_)=>false,
        _=>true
    }
}

struct Intern{
    keys:bool,
    values:bool,
}

impl Execution<'_>{
    fn nbt_string(&mut self,text:String,intern:bool)->Result<Value>{
        if intern||text.is_empty(){self.vm.heap.intern(&text)}else{self.string(text)}
    }

    fn cloudburst_value(&mut self,tag:Tag,intern:&Intern)->Result<Value>{
        self.charge(1)?;
        match tag{
            Tag::Byte(n)=>self.boxed("java/lang/Byte",Value::Int(n.into())),
            Tag::Short(n)=>self.boxed("java/lang/Short",Value::Int(n.into())),
            Tag::Int(n) if intern.values=>self.invoke(Member::new("org/cloudburstmc/nbt/IntegerInternPool","intern","(I)Ljava/lang/Integer;"),None,&[Value::Int(n)],true),
            Tag::Int(n)=>self.boxed("java/lang/Integer",Value::Int(n)),
            Tag::Long(n)=>self.boxed("java/lang/Long",Value::Long(n)),
            Tag::Float(n) if intern.values=>self.invoke(Member::new("org/cloudburstmc/nbt/FloatInternPool","intern","(F)Ljava/lang/Float;"),None,&[Value::Float(n)],true),
            Tag::Float(n)=>self.boxed("java/lang/Float",Value::Float(n)),
            Tag::Double(n)=>self.boxed("java/lang/Double",Value::Double(n)),
            Tag::String(text)=>self.nbt_string(text,intern.values),
            Tag::Compound(map) if map.is_empty()=>self.static_field(Member::new(MAP,"EMPTY","Lorg/cloudburstmc/nbt/NbtMap;"),None),
            Tag::Compound(map)=>{
                let mut entries=Vec::with_capacity(map.len());
                for (key,tag) in map{
                    entries.push((self.nbt_string(key,intern.keys)?,self.cloudburst_value(tag,intern)?));
                }
                let backing=self.allocate("java/util/LinkedHashMap",Data::Map(entries))?;
                let value=self.new_object(MAP)?;
                self.invoke(Member::new(MAP,"<init>","(Ljava/util/Map;)V"),Some(value),&[backing],true)?;
                Ok(value)
            }
            Tag::List(items)=>{
                let id=Value::Int(items[0].type_id().into());
                let ty=self.invoke(Member::new(TYPE,"byId","(I)Lorg/cloudburstmc/nbt/NbtType;"),None,&[id],true)?;
                let mut values=Vec::with_capacity(items.len());
                for item in items{values.push(self.cloudburst_value(item,intern)?);}
                let array=self.allocate("[Ljava/lang/Object;",Data::Values(values))?;
                let value=self.new_object(LIST)?;
                self.invoke(Member::new(LIST,"<init>","(Lorg/cloudburstmc/nbt/NbtType;[Ljava/lang/Object;)V"),Some(value),&[ty,array],true)?;
                Ok(value)
            }
            _=>Err(crate::vm::Fault::invalid("unsupported NBT array"))
        }
    }

    fn cloudburst_input(&mut self,this:Value)->Result<Option<Value>>{
        if self.vm.heap.class(this)?!=INPUT||self.field(this,"org/cloudburstmc/nbt/NBTInputStream.closed").truth(){return Ok(None);}
        let input=self.field(this,"org/cloudburstmc/nbt/NBTInputStream.input");
        if self.vm.heap.class(input).ok()!=Some(LIMITED){return Ok(None);}
        let source=self.field(input,"org/cloudburstmc/nbt/util/stream/LimitedDataInput.delegate");
        if self.vm.heap.class(source).ok()!=Some("java/io/DataInputStream")||!matches!(self.object(source)?.data,Data::Bytes(_)){
            return Ok(None);
        }
        let cursor=self.field(source,"cursor").int().unwrap_or_default() as usize;
        let data=self.unread_slice(source,cursor)?;
        if !data.starts_with(&[10,0,0]){return Ok(None);}
        let Ok(root)=calcite_nbt::read_named(data,&mut Accounter::new(64<<20))else{return Ok(None)};
        let mut encoded=Vec::new();
        if !calcite_nbt::write_named(&root,&mut encoded).is_empty()||encoded!=data{return Ok(None);}
        let root=Tag::Compound(root);
        if !supported(&root,16){return Ok(None);}
        let read=Value::Long(data.len() as i64);
        self.invoke(Member::new(LIMITED,"tryRead","(J)V"),Some(input),&[read],true)?;
        self.advance_stream(source,cursor,encoded.len())?;
        self.charge(encoded.len()/8)?;
        let intern=Intern{
            keys:self.field(this,"org/cloudburstmc/nbt/NBTInputStream.internKeys").truth(),
            values:self.field(this,"org/cloudburstmc/nbt/NBTInputStream.internValues").truth()
        };
        self.cloudburst_value(root,&intern).map(Some)
    }
}
