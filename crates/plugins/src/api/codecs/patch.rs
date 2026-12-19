use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

const PATCH:&str="net/minecraft/core/component/DataComponentPatch";
const BUILDER:&str="net/minecraft/core/component/DataComponentPatch$Builder";

pub(super) fn native(class:&str)->bool{
    matches!(class,PATCH|BUILDER)
}

impl Execution<'_>{
    fn patch_object(&mut self,class:&str,entries:Vec<(Value,Value)>)->Result<Value>{
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(entries))?;
        let patch=self.new_object(class)?;
        self.put(patch,"map",map)?;
        Ok(patch)
    }

    pub(super) fn patch_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        if (m.class,m.name)!=(PATCH,"EMPTY"){return Ok(None);}
        self.patch_object(PATCH,Vec::new()).map(Some)
    }

    pub(super) fn patch_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match (m.class,m.name){
            (PATCH,"builder")=>self.patch_object(BUILDER,Vec::new())?,
            (BUILDER,"set"|"remove")=>{
                let ty=arg(args,0)?;
                let value=if m.name=="set"{arg(args,1)?}else{Value::Null};
                let map=self.field(this,"map");
                let index=self.pairs(map)?.iter().position(|&(key,_)|self.equal(key,ty));
                let pairs=self.pairs_mut(map)?;
                match index{
                    Some(index)=>pairs[index].1=value,
                    None=>pairs.push((ty,value)),
                }
                this
            }
            (BUILDER,"build")=>{
                let entries=self.pairs(self.field(this,"map"))?.to_vec();
                self.patch_object(PATCH,entries)?
            }
            (PATCH,"isEmpty")=>self.pairs(self.field(this,"map"))?.is_empty().into(),
            (PATCH,"size")=>Value::Int(self.pairs(self.field(this,"map"))?.len() as i32),
            (PATCH,"get")=>{
                let ty=arg(args,0)?;
                let found=self.pairs(self.field(this,"map"))?.iter().find(|&&(key,_)|self.equal(key,ty)).map(|&(_,value)|value);
                match found{
                    None=>Value::Null,
                    Some(value)=>self.boxed("java/util/Optional",value)?,
                }
            }
            (super::NMS_STACK,"applyComponents") if m.descriptor.starts_with(&format!("(L{PATCH};"))=>{
                let entries=self.pairs(self.field(arg(args,0)?,"map"))?.to_vec();
                for (ty,value) in entries{
                    if value==Value::Null{self.custom_item_data(this,"remove",&[ty])?;}
                    else{self.custom_item_data(this,"set",&[ty,value])?;}
                }
                Value::Null
            }
            _=>return Ok(None),
        }))
    }
}
