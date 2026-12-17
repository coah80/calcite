use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const POINTER:&str="net/kyori/adventure/pointer/Pointer";
const POINTERS:&str="net/kyori/adventure/pointer/Pointers";
const BUILDER:&str="net/kyori/adventure/pointer/Pointers$Builder";

pub(in crate::api) fn native(class:&str)->bool{
    matches!(class,POINTER|POINTERS|BUILDER)
}

impl Execution<'_>{
    pub(in crate::api) fn empty_pointers(&mut self)->Result<Value>{
        self.named(POINTERS,"empty")
    }

    pub(super) fn pointer_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (POINTER,"pointer")=>{
                let ty=first()?;
                let key=arg(args,1)?;
                let value=self.allocate(POINTER,Data::Text(format!("{}|{}",self.text(ty)?,self.text(key)?)))?;
                self.put(value,"type",ty)?;
                self.put(value,"key",key)?;
                value
            }
            (POINTER,"type"|"key")=>self.field(this,m.name),
            (POINTERS,"empty")=>self.empty_pointers()?,
            (POINTERS,"builder")=>self.allocate(BUILDER,Data::Map(Vec::new()))?,
            (POINTERS,"toBuilder")=>{
                if self.field(this,"entries")==Null{self.allocate(BUILDER,Data::Map(Vec::new()))?}
                else{self.copy_object(self.field(this,"entries"),BUILDER)?}
            }
            (BUILDER,"withStatic"|"withDynamic")=>{
                let key=first()?;
                let value=arg(args,1)?;
                if key==Null||m.name=="withDynamic"&&value==Null{return Err(Fault::null());}
                let entry=self.new_object("java/lang/Object")?;
                self.put(entry,"value",value)?;
                self.put(entry,"dynamic",(m.name=="withDynamic").into())?;
                let name=self.string(self.text(key)?.to_owned())?;
                self.map_put(this,name,entry)?;
                this
            }
            (BUILDER,"build")=>{
                let entries=self.copy_object(this,BUILDER)?;
                let set=self.new_object(POINTERS)?;
                self.put(set,"entries",entries)?;
                set
            }
            (POINTERS,"get"|"supports"|"getOrDefault"|"getOrDefaultFrom")=>{
                let entries=self.field(this,"entries");
                let key=self.text(first()?)?;
                let entry=if entries==Null{Null}else{
                    self.pairs(entries)?.iter().find(|(name,_)|self.text(*name).ok()==Some(key)).map_or(Null,|v|v.1)
                };
                if m.name=="supports"{return Ok(Some((entry!=Null).into()));}
                let mut value=self.field(entry,"value");
                if self.field(entry,"dynamic").truth(){value=self.virtual_call(value,"get","()Ljava/lang/Object;",&[])?;}
                if m.name=="get"{
                    let result=self.new_object("java/util/Optional")?;
                    self.put(result,"value",value)?;
                    result
                }else if value!=Null{value}
                else if m.name=="getOrDefaultFrom"{self.virtual_call(arg(args,1)?,"get","()Ljava/lang/Object;",&[])?}
                else{arg(args,1)?}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
