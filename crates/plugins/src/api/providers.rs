use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};

const PROVIDER:&str="net/minecraft/util/valueproviders/IntProvider";
pub(super) const UNIFORM:&str="net/minecraft/util/valueproviders/UniformInt";
pub(super) const CONSTANT:&str="net/minecraft/util/valueproviders/ConstantInt";

pub(super) fn native(class:&str)->bool{
    matches!(class,PROVIDER|UNIFORM|CONSTANT)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    target==PROVIDER&&matches!(name,UNIFORM|CONSTANT)
}

impl Execution<'_>{
    pub(super) fn uniform_int(&mut self,min:i32,max:i32)->Result<Value>{
        let value=self.new_object(UNIFORM)?;
        self.put(value,"minInclusive",Value::Int(min))?;
        self.put(value,"maxInclusive",Value::Int(max))?;
        Ok(value)
    }

    pub(super) fn constant_int(&mut self,value:i32)->Result<Value>{
        let constant=self.named(CONSTANT,&value.to_string())?;
        self.put(constant,"value",Value::Int(value))?;
        Ok(constant)
    }

    pub(super) fn int_provider_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let int=|i|arg(args,i).and_then(Value::int);
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        Ok(Some(match (class,m.name){
            (UNIFORM,"of")=>self.uniform_int(int(0)?,int(1)?)?,
            (CONSTANT,"of")=>self.constant_int(int(0)?)?,
            (UNIFORM,"<init>")=>{
                self.put(this,"minInclusive",arg(args,0)?)?;
                self.put(this,"maxInclusive",arg(args,1)?)?;
                Value::Null
            }
            (CONSTANT,"<init>")=>{self.put(this,"value",arg(args,0)?)?;Value::Null}
            (UNIFORM,"minInclusive"|"maxInclusive")=>self.field(this,m.name),
            (CONSTANT,"value"|"minInclusive"|"maxInclusive"|"sample")=>self.field(this,"value"),
            (UNIFORM,"sample")=>{
                let (min,max)=(self.field(this,"minInclusive").int()?,self.field(this,"maxInclusive").int()?);
                let offset=self.virtual_call(arg(args,0)?,"nextInt","(I)I",&[Value::Int(max-min+1)])?.int()?;
                Value::Int(offset+min)
            }
            (UNIFORM,"toString")=>{
                let (min,max)=(self.field(this,"minInclusive").int()?,self.field(this,"maxInclusive").int()?);
                self.string(format!("[{min}-{max}]"))?
            }
            (CONSTANT,"toString")=>{
                let value=self.field(this,"value").int()?;
                self.string(value.to_string())?
            }
            _=>return Ok(None),
        }))
    }
}
