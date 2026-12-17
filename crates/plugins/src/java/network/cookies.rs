use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::java) const MANAGER:&str="java/net/CookieManager";
pub(in crate::java) const POLICY:&str="java/net/CookiePolicy";
pub(in crate::java) const STORE:&str="java/net/CookieStore";

impl Execution<'_>{
    pub(in crate::java) fn cookies(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match (m.class,m.name){
            (MANAGER,"<init>")=>{
                let store=match args.first().copied().unwrap_or(Null){
                    Null=>self.allocate(STORE,Data::Map(Vec::new()))?,
                    custom=>custom
                };
                let policy=match args.get(1).copied().unwrap_or(Null){
                    Null=>self.named(POLICY,"ACCEPT_ORIGINAL_SERVER")?,
                    custom=>custom
                };
                self.put(this,"store",store)?;
                self.put(this,"policy",policy)?;
                Null
            }
            (MANAGER,"getCookieStore")=>self.field(this,"store"),
            (MANAGER,"setCookiePolicy")=>{
                let policy=arg(args,0)?;
                if policy!=Null{self.put(this,"policy",policy)?;}
                Null
            }
            (STORE,"getCookies"|"getURIs"|"get")=>{
                let mut values=Vec::new();
                for &(uri,cookie) in self.pairs(this)?{
                    if m.name=="get"&&!self.equal(uri,arg(args,0)?){continue;}
                    if m.name=="getURIs"{
                        if uri!=Null&&!values.iter().any(|&key|self.equal(key,uri)){values.push(uri);}
                    }else{values.push(cookie);}
                }
                let result=self.list(values)?;
                if m.name!="getURIs"{self.put(result,"immutable",true.into())?;}
                result
            }
            (STORE,"add"|"remove")=>{
                let uri=arg(args,0)?;
                let cookie=arg(args,1)?;
                if cookie==Null{return Err(Fault::null());}
                let old=self.pairs(this)?.iter().position(|&(_,v)|self.equal(v,cookie));
                if let Some(i)=old{self.pairs_mut(this)?.remove(i);}
                if m.name=="remove"{old.is_some().into()}else{
                    self.vm.heap.reserve(size_of::<(Value,Value)>())?;
                    self.pairs_mut(this)?.push((uri,cookie));
                    Null
                }
            }
            (STORE,"removeAll")=>{
                let entries=self.pairs_mut(this)?;
                let changed=!entries.is_empty();
                entries.clear();
                changed.into()
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
