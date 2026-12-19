use std::sync::Arc;

use ristretto_classfile::ReferenceKind;

use super::arg;
use super::members::{descriptor, FIELD, CONSTRUCTOR, METHOD};
use crate::vm::{Data, Execution, Fault, Handle, Member, Result, Value};

const HANDLES: &str = "java/lang/invoke/MethodHandles";
pub(super) const LOOKUP: &str = "java/lang/invoke/MethodHandles$Lookup";
pub(super) const TYPE: &str = "java/lang/invoke/MethodType";
pub(super) const HANDLE: &str = "java/lang/invoke/MethodHandle";
pub(super) const SITE:&str="java/lang/invoke/CallSite";
pub(super) const MUTABLE:&str="java/lang/invoke/MutableCallSite";
pub(super) const VOLATILE:&str="java/lang/invoke/VolatileCallSite";
pub(super) const CONSTANT:&str="java/lang/invoke/ConstantCallSite";
const WALKER: &str = "java/lang/StackWalker";
const FRAME: &str = "java/lang/StackWalker$StackFrame";
pub(super) const ELEMENT: &str = "java/lang/StackTraceElement";

fn wrong_type()->Fault{
    Fault::new("java/lang/invoke/WrongMethodTypeException","incompatible method types")
}

fn signature(desc:&str)->Member<'_>{
    Member::new(HANDLE,"invoke",desc)
}

impl Execution<'_> {
    fn typed_handle(&mut self,kind:&str,ty:Value,target:Value)->Result<Value>{
        let handle=self.new_object(HANDLE)?;
        let kind=self.string(kind)?;
        self.put(handle,"adapterKind",kind)?;
        self.put(handle,"type",ty)?;
        self.put(handle,"target",target)?;
        Ok(handle)
    }

    fn collector_handle(&mut self,target:Value,args:&[Value])->Result<Value>{
        let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid array collector");
        let (position,array,count)=match args{
            [array,count]=>(None,*array,count.int()?),
            [pos,array,count]=>(Some(pos.int()? as usize),*array,count.int()?),
            _=>return Err(invalid()),
        };
        let sig=self.handle_signature(target)?;
        let mut params=signature(&sig).arguments().collect::<Vec<_>>();
        let index=position.unwrap_or(params.len().saturating_sub(1));
        let param=params.get(index).ok_or_else(invalid)?;
        let class=self.text(array)?.to_owned();
        let element=class.strip_prefix('[').ok_or_else(invalid)?;
        if !(0..=255).contains(&count)||!self.vm.classes.is_a(self.owner,&class,crate::vm::reference_type(param).unwrap_or(param))?{
            return Err(invalid());
        }
        params.splice(index..=index,std::iter::repeat_n(element,count as usize));
        if params.iter().map(|p|if matches!(*p,"J"|"D"){2}else{1}).sum::<usize>()>255{return Err(invalid());}
        let ty=self.allocate(TYPE,Data::Text(format!("({}){}",params.concat(),signature(&sig).result())))?;
        let handle=self.typed_handle("collect",ty,target)?;
        self.put(handle,"array",array)?;
        self.put(handle,"index",Value::Int(index as i32))?;
        self.put(handle,"count",Value::Int(count))?;
        Ok(handle)
    }

    fn cast_handle_value(&mut self,value:Value,source:&str,dest:&str)->Result<Value>{
        use Value::*;
        if dest=="V"||source=="V"||value==Null{return Ok(Value::zero(dest));}
        if dest.len()>1{
            let value=self.adapt_result(value,source,dest)?;
            let ty=crate::vm::reference_type(dest).unwrap_or(dest);
            if !self.is_instance(value,ty)?{return Err(Fault::new("java/lang/ClassCastException",ty));}
            return Ok(value);
        }
        let value=self.adapt(value,dest)?;
        Ok(match (dest,value){
            ("J",Float(n))=>Long(n as i64),
            ("J",Double(n))=>Long(n as i64),
            ("F",Double(n))=>Float(n as f32),
            ("Z"|"B"|"C"|"S"|"I",v)=>{
                let n=match v{Int(n)=>n,Long(n)=>n as i32,Float(n)=>n as i32,Double(n)=>n as i32,_=>return Err(wrong_type())};
                Int(match dest{"Z"=>n&1,"B"=>n as i8 as i32,"C"=>n as u16 as i32,"S"=>n as i16 as i32,_=>n})
            }
            _=>value,
        })
    }

    fn run_typed_handle(&mut self,handle:Value,ty:Member<'_>,mut args:Vec<Value>)->Result<Value>{
        let mut target=self.field(handle,"target");
        match self.text(self.field(handle,"adapterKind"))?{
            "constant"=>return Ok(target),
            "uninitialized"=>return Err(Fault::new("java/lang/IllegalStateException","uninitialized call site")),
            "dynamic"=>target=self.field(target,"target"),
            "collect"=>{
                let index=self.field(handle,"index").int()? as usize;
                let count=self.field(handle,"count");
                let class=self.text(self.field(handle,"array"))?.to_owned();
                let array=self.array(&class,&[count])?;
                for (i,value) in args.drain(index..index+count.int()? as usize).enumerate(){
                    let value=self.adapt(value,&class[1..])?;
                    self.object_mut(array)?.data.array_set(i,value)?;
                }
                args.insert(index,array);
            }
            "cast"=>{
                let sig=self.handle_signature(target)?;
                for ((v,src),dst) in args.iter_mut().zip(ty.arguments()).zip(signature(&sig).arguments()){
                    *v=self.cast_handle_value(*v,src,dst)?;
                }
                let value=self.virtual_call(target,"invoke",&sig,&args)?;
                return self.cast_handle_value(value,signature(&sig).result(),ty.result());
            }
            _=>return Err(wrong_type()),
        }
        let sig=self.handle_signature(target)?;
        self.virtual_call(target,"invoke",&sig,&args)
    }

    fn reflected_handle(&mut self, reflected: Value, op: &str) -> Result<Value> {
        let class = self.text(self.field(reflected, "class"))?.to_owned();
        let name = self.text(self.field(reflected, "name"))?.to_owned();
        let descriptor = self.text(reflected)?.to_owned();
        let is_static = self.field(reflected, "modifiers").int()? & 8 != 0;
        let kind = match op {
            "findConstructor" | "unreflectConstructor" => ReferenceKind::NewInvokeSpecial,
            "findGetter" | "findStaticGetter" | "unreflectGetter" =>
                if is_static { ReferenceKind::GetStatic } else { ReferenceKind::GetField },
            "findSetter" | "findStaticSetter" | "unreflectSetter" =>
                if is_static { ReferenceKind::PutStatic } else { ReferenceKind::PutField },
            "findSpecial" | "unreflectSpecial" => ReferenceKind::InvokeSpecial,
            _ if is_static => ReferenceKind::InvokeStatic,
            _ => ReferenceKind::InvokeVirtual,
        };
        if matches!(kind,ReferenceKind::GetField|ReferenceKind::PutField)
            &&super::members::catalog::fields(&class).iter().any(|entry|entry.0==name){
            let getter=kind==ReferenceKind::GetField;
            let (method,desc)=if getter{("get","(Ljava/lang/Object;)Ljava/lang/Object;")}else{("set","(Ljava/lang/Object;Ljava/lang/Object;)V")};
            let target=Handle{method:None,class:FIELD.into(),name:method.into(),descriptor:desc.into(),kind:ReferenceKind::InvokeVirtual};
            let handle=self.allocate(HANDLE,Data::Lambda(Arc::new(target),vec![reflected]))?;
            let signature=if getter{format!("(L{class};){descriptor}")}else{format!("(L{class};{descriptor})V")};
            let ty=self.allocate(TYPE,Data::Text(signature))?;
            self.put(handle,"type",ty)?;
            return Ok(handle);
        }
        let handle = Arc::new(Handle { method: None, class, name, descriptor, kind });
        self.allocate(HANDLE, Data::Lambda(handle, Vec::new()))
    }

    fn caller_class(&mut self, skip: usize) -> Result<Value> {
        let (class, _) = self.frames.iter().rev().nth(skip).ok_or_else(|| Fault::new("java/lang/IllegalCallerException", "no caller"))?;
        self.vm.heap.class_object(class.owner, &class.name)
    }

    pub(super) fn trace_element(&mut self,frame:bool,owner:usize,class:&str,name:&str,descriptor:&str)->Result<Value>{
        let v = self.new_object(if frame{FRAME}else{ELEMENT})?;
        let ty=self.vm.heap.class_object(owner,class)?;
        let method=self.string(name)?;
        let desc=self.string(descriptor)?;
        self.put(v,"declaring",ty)?;
        self.put(v,"method",method)?;
        self.put(v,"desc",desc)?;
        Ok(v)
    }

    pub(super) fn exception_frames(&mut self,exception:Value)->Result<Vec<Value>>{
        let Ok(stack)=self.text(self.field(exception,"stack")).map(str::to_owned) else{return self.stack_trace(false);};
        let mut items=Vec::new();
        for frame in stack.lines().skip(1).take(32){
            let Some(frame)=frame.trim().strip_prefix("at ") else{continue};
            let Some(pos)=frame.find('(') else{continue};
            let Some((class,name))=frame[..pos].rsplit_once('.') else{continue};
            let descriptor=frame[pos..].split(' ').next().unwrap_or_default();
            items.push(self.trace_element(false,self.owner,class,name,descriptor)?);
        }
        if items.is_empty(){return self.stack_trace(false);}
        Ok(items)
    }

    pub(super) fn stack_trace(&mut self, frames: bool) -> Result<Vec<Value>> {
        let mut items = Vec::with_capacity(self.frames.len());
        for (class, idx) in self.frames.clone().into_iter().rev() {
            let sig = class.signature(&class.file.methods[idx])?;
            items.push(self.trace_element(frames,class.owner,&class.name,sig.name,sig.descriptor)?);
        }
        Ok(items)
    }

    pub(super) fn handles(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            ("java/lang/invoke/LambdaMetafactory","metafactory")=>{
                let site=self.new_object(CONSTANT)?;
                let target=self.new_object(HANDLE)?;
                self.put(target,"factory",arg(args,4)?)?;
                self.put(target,"type",arg(args,2)?)?;
                self.put(target,"method",arg(args,1)?)?;
                self.put(target,"descriptor",arg(args,3)?)?;
                self.put(site,"target",target)?;
                site
            }
            (MUTABLE|VOLATILE|CONSTANT,"<init>")=>{
                let initial=first()?;
                let target=if self.vm.heap.class(initial)?==TYPE{
                    if m.class==CONSTANT{
                        let hook=arg(args,1)?;
                        let sig=self.handle_signature(hook)?;
                        self.virtual_call(hook,"invoke",&sig,&[this])?
                    }else{
                        self.typed_handle("uninitialized",initial,Null)?
                    }
                }else{initial};
                let actual=self.handle_signature(target)?;
                if self.vm.heap.class(initial)?==TYPE && self.text(initial)?!=actual{return Err(wrong_type());}
                self.put(this,"target",target)?;
                Null
            }
            (SITE|MUTABLE|VOLATILE|CONSTANT,"getTarget")=>self.field(this,"target"),
            (SITE|MUTABLE|VOLATILE|CONSTANT,"type"|"dynamicInvoker")=>{
                let target=self.field(this,"target");
                if m.name=="dynamicInvoker"&&self.vm.heap.class(this)?==CONSTANT{return Ok(Some(target));}
                let ty=self.allocate(TYPE,Data::Text(self.handle_signature(target)?))?;
                if m.name=="type"{ty}else{self.typed_handle("dynamic",ty,this)?}
            }
            (SITE|MUTABLE|VOLATILE|CONSTANT,"setTarget")=>{
                if self.vm.heap.class(this)?==CONSTANT{
                    return Err(Fault::new("java/lang/UnsupportedOperationException","constant call site"));
                }
                let target=first()?;
                if self.handle_signature(target)?!=self.handle_signature(self.field(this,"target"))?{return Err(wrong_type());}
                self.put(this,"target",target)?;
                Null
            }
            (MUTABLE,"syncAll")=>{
                if self.vm.heap.values(first()?)?.contains(&Null){return Err(Fault::null());}
                Null
            }
            (HANDLES,"constant")=>{
                let result=descriptor(self.text(first()?)?);
                if result=="V"{return Err(Fault::new("java/lang/IllegalArgumentException","void constant"));}
                let value=arg(args,1)?;
                if value==Null&&result.len()==1{return Err(Fault::null());}
                let value=self.cast_handle_value(value,"Ljava/lang/Object;",&result)?;
                let ty=self.allocate(TYPE,Data::Text(format!("(){result}")))?;
                self.typed_handle("constant",ty,value)?
            }
            (HANDLES,"explicitCastArguments")=>{
                let ty=arg(args,1)?;
                let sig=self.handle_signature(first()?)?;
                if signature(&sig).arguments().count()!=signature(self.text(ty)?).arguments().count(){return Err(wrong_type());}
                self.typed_handle("cast",ty,first()?)?
            }
            (HANDLE,"asCollector")=>self.collector_handle(this,args)?,
            (HANDLE,"invoke"|"invokeExact"|"invokeWithArguments") if self.field(this,"adapterKind")!=Null=>{
                let values=if m.name=="invokeWithArguments"{self.vm.heap.values(first()?)?.to_vec()}else{args.to_vec()};
                let sig=self.handle_signature(this)?;
                if signature(&sig).arguments().count()!=values.len(){return Err(wrong_type());}
                let result=self.run_typed_handle(this,signature(&sig),values)?;
                self.adapt_result(result,signature(&sig).result(),m.result())?
            }
            (HANDLE,"invoke"|"invokeExact"|"invokeWithArguments") if self.field(this,"factory")!=Null=>{
                let factory=self.field(this,"factory");
                let Data::Lambda(handle,mut captured)=self.object(factory)?.data.clone() else{return Err(Fault::invalid("expected method handle"))};
                let mut target=(*handle).clone();
                target.method=Some((self.text(self.field(this,"method"))?.into(),self.text(self.field(this,"descriptor"))?.into()));
                if m.name=="invokeWithArguments"{captured.extend_from_slice(&self.vm.heap.values(first()?)?);}
                else{captured.extend_from_slice(args);}
                let ty=self.text(self.field(this,"type"))?;
                let interface=ty.split_once(')').and_then(|(_,ret)|crate::vm::reference_type(ret))
                    .ok_or_else(||Fault::invalid("invalid lambda factory type"))?.to_owned();
                self.allocate(&interface,Data::Lambda(Arc::new(target),captured))?
            }
            (HANDLES,"byteBufferViewVarHandle"|"byteArrayViewVarHandle")=>return self.buffer_view_handle(m,this,args),
            ("java/lang/invoke/ConstantBootstraps","fieldVarHandle"|"staticFieldVarHandle")=>{
                let op=if m.name=="staticFieldVarHandle"{"findStaticVarHandle"}else{"findVarHandle"};
                self.variable_handle(op,&[arg(args,3)?,arg(args,1)?,arg(args,4)?])?
            }
            ("java/lang/invoke/ConstantBootstraps","arrayVarHandle")=>self.variable_handle("arrayElementVarHandle",&[arg(args,3)?])?,
            (HANDLES,"arrayElementVarHandle")|(LOOKUP,"findVarHandle"|"findStaticVarHandle"|"unreflectVarHandle")=>self.variable_handle(m.name,args)?,
            (super::variables::VARIABLE,_)=>return self.variable_access(m,this,args),
            (HANDLES,"invoker"|"exactInvoker")=>{
                let target=Arc::new(Handle{
                    method:None,class:HANDLE.into(),
                    name:if m.name=="invoker"{"invoke"}else{"invokeExact"}.into(),
                    descriptor:self.text(first()?)?.into(),kind:ReferenceKind::InvokeVirtual,
                });
                self.allocate(HANDLE,Data::Lambda(target,Vec::new()))?
            }
            (HANDLES, "lookup" | "publicLookup" | "privateLookupIn")|(LOOKUP,"in") => {
                let class = match m.name {
                    "publicLookup" => self.vm.heap.class_object(0, "java/lang/Object")?,
                    "privateLookupIn"|"in" => first()?,
                    _ => self.caller_class(0)?,
                };
                let lookup = self.new_object(LOOKUP)?;
                self.put(lookup, "class", class)?;
                lookup
            }
            (LOOKUP,"findClass")=>{
                let owner=self.object(self.field(this,"class"))?.owner;
                let name=self.text(first()?)?.replace('.',"/");
                self.resolve_class(owner,&name,false,true)?
            }
            (LOOKUP,"ensureInitialized")=>{
                let class=first()?;
                let owner=self.object(class)?.owner;
                let name=self.text(class)?.to_owned();
                self.resolve_class(owner,&name,true,true)?
            }
            (LOOKUP,"defineClass"|"defineHiddenClass")=>{
                let lookup=self.field(this,"class");
                let host=self.text(lookup)?.to_owned();
                let hidden=m.name=="defineHiddenClass";
                let owner=if hidden&&crate::vm::Classes::platform(&host){self.owner}else{self.object(lookup)?.owner};
                if self.owner!=owner{return Err(Fault::new("java/lang/IllegalAccessException","class loader mismatch"));}
                let bytes=self.bytes(first()?)?.to_vec();
                self.charge(bytes.len()/8+1)?;
                let class=self.vm.classes.define_in(owner,"",&bytes,hidden.then_some(host.as_str()))?;
                let mirror=self.vm.heap.class_object(owner,&class.name)?;
                if !hidden{mirror}else{
                    let options=self.vm.heap.values(arg(args,2)?)?;
                    let nestmate=options.iter().any(|&option|self.text(option).ok()==Some("NESTMATE"));
                    let hidden=self.new_object(LOOKUP)?;
                    self.put(hidden,"class",mirror)?;
                    if nestmate{self.put(mirror,"nestHost",lookup)?;}
                    if arg(args,1)?.int()?!=0{self.initialize(&class)?;}
                    hidden
                }
            }
            (LOOKUP, "lookupClass") => self.field(this, "class"),
            (LOOKUP, "unreflect" | "unreflectGetter" | "unreflectSetter" | "unreflectConstructor" | "unreflectSpecial") =>
                self.reflected_handle(first()?, m.name)?,
            (LOOKUP, "findVirtual" | "findStatic" | "findSpecial" | "findConstructor") => {
                let ctor = m.name == "findConstructor";
                let name = if ctor { "<init>" } else { self.text(arg(args, 1)?)? }.to_owned();
                let desc = self.text(arg(args, if ctor { 1 } else { 2 })?)?.to_owned();
                let reflected = self.lookup_member(first()?, if ctor { CONSTRUCTOR } else { METHOD }, &name, &desc, true)?;
                self.reflected_handle(reflected, m.name)?
            }
            (LOOKUP, "findGetter" | "findSetter" | "findStaticGetter" | "findStaticSetter") => {
                let name = self.text(arg(args, 1)?)?.to_owned();
                let field = self.lookup_member(first()?, FIELD, &name, "", true)?;
                self.reflected_handle(field, m.name)?
            }
            (HANDLE,"type")=>{
                let desc=self.handle_signature(this)?;
                self.allocate(TYPE,Data::Text(desc))?
            }
            (HANDLES,"filterReturnValue"|"dropArguments"|"insertArguments"|"catchException"|"filterArguments")=>
                self.combine_handles(m.name,first()?,&args[1..])?,
            (HANDLE,"asFixedArity")=>this,
            (HANDLE,"isVarargsCollector")=>false.into(),
            (HANDLE,"bindTo"|"asType"|"asSpreader")=>self.combine_handles(m.name,this,args)?,
            (HANDLE,"invoke"|"invokeExact"|"invokeWithArguments") if self.field(this,"operation")!=Null=>{
                let values=if m.name=="invokeWithArguments"{self.vm.heap.values(first()?)?.to_vec()}else{args.to_vec()};
                let result=self.invoke_adapter(this,&values)?;
                self.adapt(result,m.result())?
            }
            (TYPE,"genericMethodType")=>{
                let count=first()?.int()?;
                let array=args.get(1).is_some_and(|v|v.truth());
                if !(0..=255-i32::from(array)).contains(&count){return Err(Fault::new("java/lang/IllegalArgumentException","bad parameter count"));}
                let params="Ljava/lang/Object;".repeat(count as usize);
                let tail=if array{"[Ljava/lang/Object;"}else{""};
                self.allocate(TYPE,Data::Text(format!("({params}{tail})Ljava/lang/Object;")))?
            }
            (TYPE, "methodType") => {
                let mut types = Vec::new();
                for &ty in args.iter().skip(1) {
                    match &self.object(ty)?.data {
                        Data::Values(items) => types.extend_from_slice(items),
                        _ => types.push(ty),
                    }
                }
                let mut desc = self.method_params(&types)?;
                desc.push_str(&descriptor(self.text(first()?)?));
                self.allocate(TYPE, Data::Text(desc))?
            }
            (TYPE, "toMethodDescriptorString") => self.string(self.text(this)?.to_owned())?,
            (TYPE, "fromMethodDescriptorString") => self.allocate(TYPE, Data::Text(self.text(first()?)?.into()))?,
            (TYPE,_)=>return self.method_type(m,this,args),
            (HANDLE, "invokeWithArguments") => {
                let Data::Lambda(target, mut captured) = self.object(this)?.data.clone() else { return Err(Fault::missing(&m)) };
                captured.extend_from_slice(&self.vm.heap.values(first()?)?);
                self.call_handle(&target, &captured, m.result())?
            }
            (WALKER, "getInstance") => self.new_object(WALKER)?,
            (WALKER, "getCallerClass") => self.caller_class(1)?,
            (WALKER, "walk" | "forEach") => {
                let frames = self.stack_trace(true)?;
                if m.name == "walk" {
                    let stream = self.value_stream(super::streams::STREAM, frames)?;
                    self.apply_fn(first()?, stream)?
                } else {
                    for frame in frames { self.virtual_call(first()?, "accept", "(Ljava/lang/Object;)V", &[frame])?; }
                    Null
                }
            }
            (ELEMENT,"<init>") if args.len()==4=>{
                if args[..2].contains(&Null){return Err(Fault::null());}
                for (key,&value) in ["declaring","method","file","line"].into_iter().zip(args){self.put(this,key,value)?;}
                Null
            }
            (FRAME | ELEMENT,"toString")=>{
                let class=self.text(self.field(this,"declaring"))?.replace('/',".");
                let method=self.text(self.field(this,"method"))?;
                let line=self.field(this,"line").int().unwrap_or(-1);
                let source=match self.text(self.field(this,"file")){
                    _ if line == -2=>"Native Method".into(),
                    Ok(file) if line>=0=>format!("{file}:{line}"),
                    Ok(file)=>file.to_owned(),
                    Err(_)=>"Unknown Source".into()
                };
                self.string(format!("{class}.{method}({source})"))?
            }
            (FRAME | ELEMENT, "getClassName") => self.string(self.text(self.field(this, "declaring"))?.replace('/', "."))?,
            (FRAME, "getDeclaringClass") => self.field(this, "declaring"),
            (FRAME | ELEMENT, "getMethodName") => self.field(this, "method"),
            (FRAME, "getDescriptor") => self.field(this, "desc"),
            (FRAME | ELEMENT, "getLineNumber") => Value::Int(self.field(this,"line").int().unwrap_or(-1)),
            (FRAME | ELEMENT, "getFileName") => self.field(this,"file"),
            (FRAME | ELEMENT, "isNativeMethod") => (self.field(this,"line")==Value::Int(-2)).into(),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
