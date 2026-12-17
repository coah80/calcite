use crate::java::{arg,types};
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const MATCHER:&str="io/netty/util/internal/TypeParameterMatcher";

impl Execution<'_>{
    pub(crate) fn netty_parameter(&mut self,object:Value,base:&str,parameter:&str)->Result<Value>{
        let owner=self.object(object)?.owner;
        let name=self.vm.heap.class(object)?.to_owned();
        let mut class=self.vm.heap.class_object(owner,&name)?;
        let mut actual=Vec::new();
        while class!=Value::Null{
            let parent=self.superclass(class,true)?;
            if parent==Value::Null{break;}
            let raw=self.raw_type(parent)?;
            let mut arguments=if parent==raw{Vec::new()}else{self.generic_arguments(parent)?};
            for argument in &mut arguments{
                if self.vm.heap.class(*argument)?==types::VARIABLE{
                    let variables=self.type_variables(class,class,None)?;
                    let index=self.vm.heap.values(variables)?.iter().position(|&v|self.text(v).ok()==self.text(*argument).ok());
                    if let Some(&resolved)=index.and_then(|i|actual.get(i)){*argument=resolved;}
                }
            }
            if self.text(raw)?==base{
                let parameters=self.type_variables(raw,raw,None)?;
                let variables=self.vm.heap.values(parameters)?;
                let index=if variables.is_empty(){usize::from(parameter=="OUTBOUND_IN"&&arguments.len()>1)}else{
                    variables.iter().position(|&v|self.text(v).ok()==Some(parameter))
                        .ok_or_else(||Fault::new("java/lang/IllegalStateException","unknown type parameter"))?
                };
                if let Some(&arg)=arguments.get(index)&&self.vm.heap.class(arg)?!=types::VARIABLE{
                    return self.raw_type(arg);
                }
                break;
            }
            actual=arguments;
            class=raw;
        }
        self.vm.heap.class_object(owner,"java/lang/Object")
    }

    pub(in crate::java) fn type_matcher(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let class=match m.name{
            "get"=>arg(args,0)?,
            "find"=>{
                let base=self.text(arg(args,1)?)?.to_owned();
                let variable=self.text(arg(args,2)?)?.to_owned();
                self.netty_parameter(arg(args,0)?,&base,&variable)?
            }
            "match"=>{
                let class=self.text(self.field(this,"type"))?.to_owned();
                return self.is_instance(arg(args,0)?,&class).map(|ok|Some(ok.into()));
            }
            _=>return Ok(None)
        };
        let matcher=self.new_object(MATCHER)?;
        self.put(matcher,"type",class)?;
        Ok(Some(matcher))
    }
}
