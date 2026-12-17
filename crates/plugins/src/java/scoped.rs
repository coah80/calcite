use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::arg;

pub(super) const KEY:&str="java/lang/ScopedValue";
pub(super) const CARRIER:&str="java/lang/ScopedValue$Carrier";

impl Execution<'_> {
    pub(super) fn scoped_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Null;
        let first=||arg(args,0);
        let unbound=||Fault::new("java/util/NoSuchElementException","unbound scoped value");
        let result=match (m.class,m.name) {
            (KEY,"newInstance")=>self.new_object(KEY)?,
            (_,"where")=>{
                let key=first()?;
                if key==Null{return Err(Fault::null());}
                let mut entries=if this==Null{Vec::new()}else{self.pairs(this)?.to_vec()};
                entries.push((key,arg(args,1)?));
                self.allocate(CARRIER,Data::Map(entries))?
            }
            (KEY,name)=>{
                let bound=self.bindings.iter().rev().find_map(|&(k,v)|(k==this).then_some(v));
                match name {
                    "isBound"=>bound.is_some().into(),
                    "get"=>bound.ok_or_else(unbound)?,
                    "orElse"=>bound.unwrap_or(first()?),
                    "orElseThrow"=>if let Some(value)=bound {value}else{
                        let error=self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?;
                        return Err(self.throwable(error)?);
                    },
                    _=>return Ok(None)
                }
            }
            (CARRIER,"get")=>{
                let key=first()?;
                self.pairs(this)?.iter().rev().find_map(|&(k,v)|(k==key).then_some(v)).ok_or_else(unbound)?
            }
            (CARRIER,"run"|"call"|"getAsSupplier")=>{
                let target=first()?;
                let saved=self.bindings.len();
                let values=self.pairs(this)?.to_vec();
                self.bindings.extend(values);
                let result=match m.name {
                    "run"=>self.virtual_call(target,"run","()V",&[]),
                    "getAsSupplier"=>self.virtual_call(target,"get","()Ljava/lang/Object;",&[]),
                    _=>self.virtual_call(target,"call","()Ljava/lang/Object;",&[]),
                };
                self.bindings.truncate(saved);
                result?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
