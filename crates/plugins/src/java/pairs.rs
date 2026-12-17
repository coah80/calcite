use super::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const PAIR:&str="it/unimi/dsi/fastutil/Pair";

pub(super) fn native(class:&str)->bool{
    class.starts_with("it/unimi/dsi/fastutil/")&&class.ends_with("Pair")
}

impl Execution<'_>{
    pub(super) fn pair_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        if matches!(m.name,"<init>"|"of")&&args.len()==2{
            let pair=if this==Null{self.new_object(m.class)?}else{this};
            self.put(pair,"left",arg(args,0)?)?;
            self.put(pair,"right",arg(args,1)?)?;
            return Ok(Some(if this==Null{pair}else{Null}));
        }
        if this==Null{return Ok(None);}
        let class=self.vm.heap.class(this)?.to_owned();
        let member=|name:&str|["left","first","key","right","second","value"].into_iter().position(|prefix|name.starts_with(prefix));
        let result=match m.name{
            "equals"=>{
                let other=arg(args,0)?;
                (self.vm.heap.class(other).is_ok_and(native)
                    &&self.java_equals(self.field(this,"left"),self.field(other,"left"))?
                    &&self.java_equals(self.field(this,"right"),self.field(other,"right"))?).into()
            }
            "hashCode"=>{
                let left=self.component_hash(self.field(this,"left"),"I")?;
                let right=self.component_hash(self.field(this,"right"),"I")?;
                Value::Int(left.wrapping_mul(19).wrapping_add(right))
            }
            "toString"=>{
                let left=self.describe(self.field(this,"left"),"")?;
                let right=self.describe(self.field(this,"right"),"")?;
                self.string(format!("<{left},{right}>"))?
            }
            name if member(name).is_some()=>{
                let key=if member(name).unwrap_or_default()<3{"left"}else{"right"};
                if args.is_empty(){self.adapt(self.field(this,key),m.result())?}else{
                    if !class.ends_with("MutablePair"){return Err(Fault::new("java/lang/UnsupportedOperationException","immutable pair"));}
                    self.put(this,key,arg(args,0)?)?;
                    this
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
