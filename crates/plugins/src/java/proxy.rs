use super::{arg,members::METHOD};
use crate::vm::{Execution,Data,Member,Value,Fault,Result};

pub(crate) const PROXY:&str="java/lang/reflect/Proxy";
const HANDLER:&str="java/lang/reflect/InvocationHandler";

impl Execution<'_>{
    pub(crate) fn proxy_instance(&mut self,this:Value,target:&str)->Result<bool>{
        let interfaces=self.field(this,"interfaces");
        if interfaces==Value::Null{return Ok(false);}
        for ty in self.vm.heap.values(interfaces)?.to_vec(){
            let owner=self.object(ty)?.owner;
            let name=self.text(ty)?.to_owned();
            if self.vm.classes.is_a(owner,&name,target)?{return Ok(true);}
        }
        Ok(false)
    }

    pub(super) fn proxy_api(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match m.name{
            "newProxyInstance"=>{
                let types=arg(args,1)?;
                let handler=arg(args,2)?;
                self.object(handler)?;
                let interfaces=self.vm.heap.values(types)?.to_vec();
                for &ty in &interfaces{self.text(ty)?;}
                let proxy=self.new_object(PROXY)?;
                let interfaces=self.allocate("[Ljava/lang/Class;",Data::Values(interfaces))?;
                self.put(proxy,"interfaces",interfaces)?;
                self.put(proxy,"handler",handler)?;
                proxy
            }
            "getInvocationHandler"=>{
                let handler=self.field(first()?,"handler");
                if handler==Value::Null{return Err(Fault::new("java/lang/IllegalArgumentException","not a proxy"));}
                handler
            }
            "isProxyClass"=>(self.text(first()?)?==PROXY).into(),
            "invokeDefault"=>{
                let method=arg(args,1)?;
                let name=self.text(self.field(method,"name"))?.to_owned();
                let ty=self.text(self.field(method,"class"))?.to_owned();
                let desc=self.text(method)?.to_owned();
                let target=Member::new(&ty,&name,&desc);
                let params=self.reflect_arguments(target,arg(args,2)?)?;
                let value=self.invoke(target,Some(first()?),&params,true)?;
                self.adapt_result(value,target.result(),m.result())?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    pub(crate) fn invoke_proxy(&mut self,this:Value,m:Member<'_>,args:&[Value])->Result<Value>{
        let handler=self.field(this,"handler");
        if handler==Value::Null{return Err(Fault::missing(&m));}
        let owner=self.object(this)?.owner;
        let ty=if matches!(m.name,"toString"|"hashCode"|"equals"){"java/lang/Object"}else{m.class};
        let class=self.vm.heap.class_object(owner,ty)?;
        let key=format!("method.{}{}",m.name,m.descriptor);
        let mut method=self.field(this,&key);
        if method==Value::Null{
            if ty!="java/lang/Object"{
                let interfaces=self.field(this,"interfaces");
                for interface in self.vm.heap.values(interfaces)?.to_vec(){
                    if let Some(entry)=self.find_members(interface,METHOD,true,Some((m.name,m.descriptor)))?.pop(){
                        method=entry;
                        break;
                    }
                }
            }
            if method==Value::Null{
                method=self.reflected(class,METHOD,m.name,m.descriptor,if ty=="java/lang/Object"{1}else{1025})?;
            }
            self.put(this,&key,method)?;
        }
        let params=if args.is_empty(){Value::Null}else{
            let values=m.arguments().zip(args).map(|(decl,&v)|{
                if let Some((_,_,wrapper))=super::members::PRIMITIVES.iter().find(|(_,code,_)|*code==decl){
                    self.boxed(wrapper,v)
                }else{Ok(v)}
            }).collect::<Result<_>>()?;
            self.allocate("[Ljava/lang/Object;",Data::Values(values))?
        };
        let invoke=Member::new(HANDLER,"invoke","(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;");
        let result=self.invoke(invoke,Some(handler),&[this,method,params],false)?;
        self.adapt(result,m.result())
    }
}
