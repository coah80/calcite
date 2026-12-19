mod schema;
mod read;
mod write;
mod filter;

use std::collections::HashMap;
use std::sync::Arc;

use super::{arg, binary};
use crate::vm::{Class, Data, Execution, Fault, Member, Result, Value};

const INPUT:&str="java/io/ObjectInputStream";
const OUTPUT:&str="java/io/ObjectOutputStream";
const BUKKIT_INPUT:&str="org/bukkit/util/io/BukkitObjectInputStream";
const BUKKIT_OUTPUT:&str="org/bukkit/util/io/BukkitObjectOutputStream";
const HEADER:[u8;4]=[0xac,0xed,0,5];
const BASE:u32=0x7e0000;
const NULL:u8=0x70;
const REF:u8=0x71;
const CLASS:u8=0x72;
const OBJECT:u8=0x73;
const STRING:u8=0x74;
const ARRAY:u8=0x75;
const BLOCK:u8=0x77;
const END:u8=0x78;
const RESET:u8=0x79;
const LONG_BLOCK:u8=0x7a;
const LONG_STRING:u8=0x7c;
const ENUM:u8=0x7e;
const MAX_BYTES:usize=16<<20;
const MAX_HANDLES:usize=1<<17;
const SERIALIZABLE:&str="java/io/Serializable";
const WRITE_METHOD:&str="(Ljava/io/ObjectOutputStream;)V";
const READ_METHOD:&str="(Ljava/io/ObjectInputStream;)V";

pub(super) fn native(name:&str)->bool{
    matches!(name,INPUT|OUTPUT|BUKKIT_INPUT|BUKKIT_OUTPUT|filter::CONFIG)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target {
        INPUT=>name==BUKKIT_INPUT,
        OUTPUT=>name==BUKKIT_OUTPUT,
        "java/io/ObjectInput"|"java/io/DataInput"=>matches!(name,INPUT|BUKKIT_INPUT),
        "java/io/ObjectOutput"|"java/io/DataOutput"=>matches!(name,OUTPUT|BUKKIT_OUTPUT),
        "java/io/ObjectInputFilter"=>name==filter::GLOBAL,
        _=>false
    }
}

fn invalid(reason:&str)->Fault{
    Fault::new("java/io/StreamCorruptedException",reason)
}

fn eof()->Fault{
    Fault::new("java/io/EOFException","unexpected end of object stream")
}

fn serial_uid_declared(class:&Class)->bool{
    class.file.fields.iter().any(|field|field.access_flags.contains(ristretto_classfile::FieldAccessFlags::STATIC)
        &&class.utf8(field.name_index).ok()==Some("serialVersionUID")&&class.utf8(field.descriptor_index).ok()==Some("J"))
}

fn serial_hierarchy(exec:&mut Execution<'_>,owner:usize,name:&str)->Result<Vec<Arc<Class>>>{
    let mut result=Vec::new();
    let mut next=exec.vm.classes.find(owner,name)?;
    while let Some(class)=next{
        if result.len()>=32{return Err(invalid("serializable hierarchy too deep"));}
        let enumeration=class.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM);
        if !enumeration&&!exec.vm.classes.is_a(class.owner,&class.name,SERIALIZABLE)?{break;}
        if class.method("writeObject",WRITE_METHOD).is_some()||class.method("readObject",READ_METHOD).is_some(){
            return Ok(Vec::new());
        }
        if !enumeration&&!serial_uid_declared(&class){
            return Ok(Vec::new());
        }
        next=match class.parent.as_deref(){
            Some(parent) if !enumeration&&parent!="java/lang/Object"=>exec.vm.classes.find(class.owner,parent)?,
            _=>None
        };
        result.push(class);
    }
    Ok(result)
}

fn serial_fields(class:&Class)->Result<Vec<(&str,&str)>>{
    use ristretto_classfile::FieldAccessFlags;
    let mut fields=Vec::new();
    if !class.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM){
        for field in &class.file.fields{
            if field.access_flags.intersects(FieldAccessFlags::STATIC|FieldAccessFlags::TRANSIENT){continue;}
            fields.push((class.utf8(field.name_index)?,class.utf8(field.descriptor_index)?));
        }
        fields.sort_by_key(|&(key,ty)|(schema::scalar(ty).is_none(),key));
    }
    Ok(fields)
}

fn custom_class(exec:&mut Execution<'_>,owner:usize,name:&str,method:&str,desc:&str)->Result<Option<Arc<Class>>>{
    let Some(class)=exec.vm.classes.find(owner,name)? else{return Ok(None)};
    if class.method(method,desc).is_none()||!exec.vm.classes.is_a(class.owner,name,SERIALIZABLE)?{return Ok(None);}
    if let Some(parent)=&class.parent&&exec.vm.classes.is_a(class.owner,parent,SERIALIZABLE)?{return Ok(None);}
    Ok(Some(class))
}

#[derive(Debug,Clone,Default)]
pub(crate) struct State{
    data:Vec<u8>,
    pos:usize,
    refs:Vec<Value>,
    objects:HashMap<usize,u32>,
    descriptors:HashMap<u32,String>,
    bukkit:bool,
    input:bool,
    stream:Value,
    filter:Option<String>,
}

impl State{
    pub(crate) fn references(&self,target:&mut Vec<Value>){target.extend_from_slice(&self.refs);}

    pub(crate) fn size(&self)->usize{
        size_of::<Self>()+self.data.capacity()+self.refs.capacity()*size_of::<Value>()+
            self.objects.capacity()*size_of::<(usize,u32)>()+self.descriptors.capacity()*size_of::<(u32,String)>()
            +self.descriptors.values().map(String::capacity).sum::<usize>()+self.filter.as_ref().map_or(0,String::capacity)
    }

    fn handle(&mut self,value:Value)->Result<u32>{
        if self.refs.len()>=MAX_HANDLES{return Err(invalid("object stream reference limit"));}
        let id=BASE+self.refs.len() as u32;
        self.refs.push(value);
        if !self.input&&let Value::Ref(index)=value{self.objects.insert(index,id);}
        Ok(id)
    }

    fn call_custom(&mut self,exec:&mut Execution<'_>,class:&str,value:Value)->Result<()>{
        let stream=self.stream;
        let (method,desc)=if self.input{("readObject",READ_METHOD)}else{("writeObject",WRITE_METHOD)};
        exec.object_mut(stream)?.data=Data::ObjectStream(Box::new(std::mem::take(self)));
        let result=exec.invoke(Member::new(class,method,desc),Some(value),&[stream],true);
        let Data::ObjectStream(state)=std::mem::take(&mut exec.object_mut(stream)?.data) else{return Err(invalid("uninitialized object stream"));};
        *self=*state;
        result.map(|_|())
    }

    fn reset(&mut self){
        self.refs.clear();
        self.descriptors.clear();
        self.objects.clear();
    }

    fn process(&mut self,exec:&mut Execution<'_>,m:Member<'_>,stream:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let target=exec.field(stream,"objectTarget");
        match m.name{
            "close"|"flush"=>{
                if m.name=="close"{
                    exec.put(stream,"closed",true.into())?;
                    self.reset();
                    self.data=Vec::new();
                    exec.virtual_call(target,"close","()V",&[])?;
                }else if !self.input{exec.stream_flush(target)?;}
                Ok(Some(Null))
            }
            "setObjectInputFilter" if self.input=>{
                self.set_filter(exec,stream,arg(args,0)?)?;
                Ok(Some(Null))
            }
            "getObjectInputFilter" if self.input=>Ok(Some(exec.field(stream,"serialFilter"))),
            "reset" if !self.input=>{
                self.reset();
                exec.stream_write(target,&[RESET])?;
                Ok(Some(Null))
            }
            "readObject" if self.input=>{
                let block=exec.field(stream,"objectBlock");
                if block!=Null&&!exec.unread_slice(block,exec.field(block,"cursor").int().unwrap_or_default() as usize)?.is_empty(){
                    return Err(Fault::new("java/io/OptionalDataException","unread primitive values"));
                }
                self.read_object(exec,0).map(Some)
            }
            "writeObject" if !self.input=>{
                self.data.clear();
                self.write_object(exec,arg(args,0)?,0)?;
                exec.stream_write(target,&self.data)?;
                self.data.clear();
                Ok(Some(Null))
            }
            _ if self.input=>{
                let mut block=exec.field(stream,"objectBlock");
                if block==Null||exec.unread_slice(block,exec.field(block,"cursor").int().unwrap_or_default() as usize)?.is_empty(){
                    let mut bytes=Vec::new();
                    while matches!(self.data.get(self.pos),Some(&BLOCK)|Some(&LONG_BLOCK)){
                        bytes.extend_from_slice(self.block()?);
                    }
                    block=exec.stream("java/io/DataInputStream",bytes)?;
                    exec.put(stream,"objectBlock",block)?;
                }
                if matches!(m.name,"read"|"available"|"skip"|"skipBytes"){
                    exec.read_stream(m,block,args).map(Some)
                }else{exec.data_stream(m,block,args)}
            }
            _=>{
                let tmp=exec.stream("java/io/DataOutputStream",Vec::new())?;
                if m.name=="write"{
                    let start=args.get(1).copied().unwrap_or_default().int().unwrap_or(0) as usize;
                    let bytes=match arg(args,0)?{
                        Value::Int(n)=>vec![n as u8],
                        array=>{
                            let all=exec.bytes(array)?;
                            let len=args.get(2).copied().unwrap_or_default().int().unwrap_or(all.len() as i32) as usize;
                            all.get(start..start.saturating_add(len)).ok_or_else(binary::bounds)?.to_vec()
                        }
                    };
                    exec.stream_write(tmp,&bytes)?;
                }else if exec.data_stream(m,tmp,args)?.is_none(){return Ok(None);}
                self.data.clear();
                for bytes in exec.bytes(tmp)?.chunks(1024){self.write_block(bytes);}
                exec.stream_write(target,&self.data)?;
                self.data.clear();
                Ok(Some(Null))
            }
        }
    }
}

impl Execution<'_>{
    pub(super) fn object_stream(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==filter::CONFIG{return self.input_filter(m,args);}
        if m.name=="<init>"{
            let target=arg(args,0)?;
            let class=self.vm.heap.class(this)?;
            let mut state=State{bukkit:matches!(class,BUKKIT_INPUT|BUKKIT_OUTPUT),input:matches!(m.class,INPUT|BUKKIT_INPUT),stream:this,..State::default()};
            if state.input{
                state.data=self.remaining_bytes(target)?;
                if state.data.len()<HEADER.len(){return Err(eof());}
                if !state.data.starts_with(&HEADER){return Err(invalid("invalid serialization stream header"));}
                state.pos=HEADER.len();
            }else{self.stream_write(target,&HEADER)?;}
            self.put(this,"objectTarget",target)?;
            self.vm.heap.reserve(state.size())?;
            self.object_mut(this)?.data=Data::ObjectStream(Box::new(state));
            return Ok(Some(Value::Null));
        }
        if self.field(this,"closed").truth(){
            return if m.name=="close"{Ok(Some(Value::Null))}else{Err(Fault::new("java/io/IOException","stream closed"))};
        }
        let Data::ObjectStream(mut state)=std::mem::take(&mut self.object_mut(this)?.data) else{return Err(invalid("uninitialized object stream"));};
        let size=state.size();
        self.vm.heap.retain(&state.refs);
        let result=state.process(self,m,this,args);
        self.vm.heap.reserve(state.size().saturating_sub(size))?;
        self.object_mut(this)?.data=Data::ObjectStream(state);
        result
    }
}
