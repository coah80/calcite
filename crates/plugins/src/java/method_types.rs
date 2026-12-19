use ristretto_classfile::ReferenceKind;

use super::{arg,handles::{HANDLE,TYPE},members::descriptor};
use crate::vm::{Execution,Data,Fault,Member,Result,Value};

fn invalid()->Fault{
    Fault::new("java/lang/invoke/WrongMethodTypeException","incompatible method types")
}

fn split(desc:&str)->(Vec<String>,String){
    let m=Member::new("","",desc);
    (m.arguments().map(str::to_owned).collect(),m.result().into())
}

fn join(args:&[String],ret:&str)->Result<String>{
    if args.len()>255 || args.iter().any(|p|p=="V"){return Err(invalid());}
    Ok(format!("({}){ret}",args.concat()))
}

impl Execution<'_>{
    pub(super) fn handle_signature(&self,handle:Value)->Result<String>{
        use ReferenceKind::*;
        if let Some(ty)=self.object(handle)?.get("type"){return Ok(self.text(ty)?.to_owned());}
        let Data::Lambda(method,captures)=&self.object(handle)?.data else{return Err(invalid())};
        let (mut args,mut ret)=split(&method.descriptor);
        let receiver=descriptor(&method.class);
        match method.kind{
            InvokeInterface|InvokeSpecial|InvokeVirtual|GetField=>args.insert(0,receiver),
            NewInvokeSpecial=>ret=receiver,
            PutStatic|PutField=>{
                if method.kind==PutField{args.push(receiver);}
                args.push(ret);
                ret="V".into();
            }
            GetStatic|InvokeStatic=>{}
        }
        join(args.get(captures.len()..).ok_or_else(invalid)?,&ret)
    }

    pub(super) fn method_type(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let (mut params,mut result)=split(self.text(this)?);
        let index=||arg(args,0)?.int().map(|i|i as usize);
        let value=match m.name{
            "parameterCount"=>Value::Int(params.len() as i32),
            "returnType"=>self.class_for_descriptor(self.owner,&result)?,
            "parameterType"|"lastParameterType"=>{
                let ty=if m.name=="parameterType"{params.get(index()?).ok_or_else(invalid)?.as_str()}
                    else{params.last().map_or("V",String::as_str)};
                self.class_for_descriptor(self.owner,ty)?
            }
            "parameterArray"|"parameterList"=>{
                let values=params.iter().map(|ty|self.class_for_descriptor(self.owner,ty)).collect::<Result<_>>()?;
                if m.name=="parameterList"{self.list(values)?}else{self.allocate("[Ljava/lang/Class;",Data::Values(values))?}
            }
            "changeReturnType"|"changeParameterType"|"dropParameterTypes"|"appendParameterTypes"|"insertParameterTypes"=>{
                match m.name{
                    "changeReturnType"=>result=descriptor(self.text(arg(args,0)?)?),
                    "changeParameterType"=>*params.get_mut(index()?).ok_or_else(invalid)?=descriptor(self.text(arg(args,1)?)?),
                    "dropParameterTypes"=>{
                        let (from,to)=(index()?,arg(args,1)?.int()? as usize);
                        if to>params.len()||from>to{return Err(invalid());}
                        params.drain(from..to);
                    }
                    _=>{
                        let i=if m.name=="appendParameterTypes"{params.len()}else{index()?};
                        if i>params.len(){return Err(invalid());}
                        let types=self.vm.heap.values(*args.last().ok_or_else(invalid)?)?;
                        let inserted=types.iter().map(|&v|Ok(descriptor(self.text(v)?))).collect::<Result<Vec<_>>>()?;
                        params.splice(i..i,inserted);
                    }
                }
                self.allocate(TYPE,Data::Text(join(&params,&result)?))?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn combine_handles(&mut self,op:&str,target:Value,args:&[Value])->Result<Value>{
        let mut signature=self.handle_signature(target)?;
        let (mut params,mut result)=split(&signature);
        let adapter=self.new_object(HANDLE)?;
        let operation=self.string(op)?;
        self.put(adapter,"operation",operation)?;
        self.put(adapter,"target",target)?;
        let first=arg(args,0)?;
        match op{
            "asSpreader"=>{
                if !matches!(args.len(),2|3){return Err(invalid());}
                let count=args.last().ok_or_else(invalid)?.int()? as usize;
                let last=params.len().checked_sub(count).ok_or_else(invalid)?;
                let index=if args.len()==3{first.int()? as usize}else{last};
                let array=descriptor(self.text(arg(args,args.len()-2)?)?);
                if index>last||!array.starts_with('['){return Err(invalid());}
                params.splice(index..index+count,[array]);
                self.put(adapter,"index",Value::Int(index as i32))?;
                self.put(adapter,"count",Value::Int(count as i32))?;
            }
            "asType"=>{
                signature=self.text(first)?.to_owned();
                if split(&signature).0.len()!=params.len(){return Err(invalid());}
            }
            "filterReturnValue"=>{
                let (filter,ret)=split(&self.handle_signature(first)?);
                if filter.len()!=usize::from(result!="V"){return Err(invalid());}
                self.put(adapter,"filter",first)?;
                result=ret;
            }
            "catchException"=>{
                self.put(adapter,"exception",first)?;
                self.put(adapter,"handler",arg(args,1)?)?;
            }
            "bindTo"=>{
                if params.is_empty(){return Err(invalid());}
                params.remove(0);
                self.put(adapter,"receiver",first)?;
            }
            _=>{
                let i=first.int()? as usize;
                if i>params.len(){return Err(invalid());}
                let parts=self.vm.heap.values(arg(args,1)?)?.to_vec();
                if parts.len()>255{return Err(invalid());}
                match op{
                    "dropArguments"=>{
                        let insert=parts.iter().map(|&v|Ok(descriptor(self.text(v)?))).collect::<Result<Vec<_>>>()?;
                        params.splice(i..i,insert);
                    }
                    "insertArguments"=>{
                        if i+parts.len()>params.len(){return Err(invalid());}
                        params.drain(i..i+parts.len());
                    }
                    "filterArguments"=>{
                        for (index,&filter) in parts.iter().enumerate(){
                            if filter!=Value::Null{
                                let (types,_)=split(&self.handle_signature(filter)?);
                                if types.len()!=1{return Err(invalid());}
                                *params.get_mut(i+index).ok_or_else(invalid)?=types[0].clone();
                            }
                        }
                    }
                    _=>return Err(invalid()),
                }
                self.put(adapter,"index",first)?;
                let values=self.allocate("[Ljava/lang/Object;",Data::Values(parts))?;
                self.put(adapter,"parts",values)?;
            }
        }
        if op!="asType"{signature=join(&params,&result)?;}
        let ty=self.allocate(TYPE,Data::Text(signature))?;
        self.put(adapter,"type",ty)?;
        Ok(adapter)
    }

    fn invoke_handle(&mut self,handle:Value,args:&[Value])->Result<Value>{
        let descriptor=self.handle_signature(handle)?;
        if Member::new(HANDLE,"invoke",&descriptor).arguments().count()!=args.len(){return Err(invalid());}
        self.virtual_call(handle,"invoke",&descriptor,args)
    }

    pub(super) fn invoke_adapter(&mut self,this:Value,args:&[Value])->Result<Value>{
        use Value::Null;
        let target=self.field(this,"target");
        let op=self.text(self.field(this,"operation"))?.to_owned();
        let mut values=args.to_vec();
        match op.as_str(){
            "asSpreader"=>{
                let index=self.field(this,"index").int()? as usize;
                let count=self.field(this,"count").int()? as usize;
                let array=arg(args,index)?;
                let items=if count==0&&array==Null{Vec::new()}else{
                    let data=&self.object(array)?.data;
                    if data.array_len()?!=count{return Err(Fault::new("java/lang/IllegalArgumentException","wrong array length for spreader"));}
                    (0..count).map(|i|data.array_get(i)).collect::<Result<Vec<_>>>()?
                };
                values.splice(index..=index,items);
            }
            "asType"=>{}
            "bindTo"=>values.insert(0,self.field(this,"receiver")),
            "filterReturnValue"=>{
                let value=self.invoke_handle(target,args)?;
                let input=if self.handle_signature(target)?.ends_with(")V"){&[][..]}else{std::slice::from_ref(&value)};
                return self.invoke_handle(self.field(this,"filter"),input)
            }
            "catchException"=>{
                return match self.invoke_handle(target,args){
                    Err(e) if e.class.ends_with("Exception")=>{
                        let ty=self.text(self.field(this,"exception"))?.to_owned();
                        let error=if e.object==Null{self.allocate(&e.class,Data::Text(e.message.clone()))?}else{e.object};
                        if !self.is_instance(error,&ty)?{return Err(e);}
                        let handler=self.field(this,"handler");
                        let size=split(&self.handle_signature(handler)?).0.len();
                        values.insert(0,error);
                        self.invoke_handle(handler,values.get(..size).ok_or_else(invalid)?)
                    }
                    result=>result
                };
            }
            _=>{
                let i=self.field(this,"index").int()? as usize;
                let parts=self.vm.heap.values(self.field(this,"parts"))?.to_vec();
                if i>values.len()||i+parts.len()>values.len()&&op!="insertArguments"{return Err(invalid());}
                match op.as_str(){
                    "dropArguments"=>{values.drain(i..i+parts.len());}
                    "insertArguments"=>{values.splice(i..i,parts);}
                    "filterArguments"=>{
                        for (offset,handler) in parts.into_iter().enumerate(){
                            if handler!=Null{values[i+offset]=self.invoke_handle(handler,&[values[i+offset]])?;}
                        }
                    }
                    _=>return Err(invalid()),
                }
            }
        }
        self.invoke_handle(target,&values)
    }
}
