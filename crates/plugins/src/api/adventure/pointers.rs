use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::api) const POINTER:&str="net/kyori/adventure/pointer/Pointer";
pub(in crate::api) const POINTERED:&str="net/kyori/adventure/pointer/Pointered";
pub(in crate::api) const IDENTITY:&str="net/kyori/adventure/identity/Identity";
const POINTERS:&str="net/kyori/adventure/pointer/Pointers";
const BUILDER:&str="net/kyori/adventure/pointer/Pointers$Builder";

pub(in crate::api) fn native(class:&str)->bool{
    matches!(class,POINTER|POINTERS|BUILDER)
}

impl Execution<'_>{
    pub(in crate::api) fn empty_pointers(&mut self)->Result<Value>{
        self.named(POINTERS,"empty")
    }

    fn pointer(&mut self,ty:Value,key:Value)->Result<Value>{
        let value=self.allocate(POINTER,Data::Text(format!("{}|{}",self.text(ty)?,self.text(key)?)))?;
        self.put(value,"type",ty)?;
        self.put(value,"key",key)?;
        Ok(value)
    }

    pub(in crate::api) fn identity_pointer(&mut self,name:&str)->Result<Value>{
        let (ty,key)=match name{
            "UUID"=>("java/util/UUID","adventure:uuid"),
            "NAME"=>("java/lang/String","adventure:name"),
            "DISPLAY_NAME"=>(crate::api::COMPONENT,"adventure:display_name"),
            "LOCALE"=>("java/util/Locale","adventure:locale"),
            _=>return Err(Fault::new("java/lang/NoSuchFieldError",name)),
        };
        let constant=(IDENTITY.to_owned(),name.to_owned());
        if let Some(&value)=self.vm.heap.constants.get(&constant){return Ok(value);}
        let ty=self.vm.heap.class_object(self.owner,ty)?;
        let key=self.key_class(key,crate::api::keys::ADVENTURE_KEY)?;
        let value=self.pointer(ty,key)?;
        self.vm.heap.constants.insert(constant,value);
        Ok(value)
    }

    pub(in crate::api) fn pointer_result(&mut self,name:&str,value:Value,args:&[Value])->Result<Value>{
        Ok(match name{
            "get"=>{
                let result=self.new_object("java/util/Optional")?;
                self.put(result,"value",value)?;
                result
            }
            _ if value!=Value::Null=>value,
            "getOrDefaultFrom"=>self.virtual_call(arg(args,1)?,"get","()Ljava/lang/Object;",&[])?,
            _=>arg(args,1)?,
        })
    }

    pub(super) fn pointer_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (POINTER,"pointer")=>self.pointer(first()?,arg(args,1)?)?,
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
                self.pointer_result(m.name,value,args)?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
