use std::sync::Arc;

use ristretto_classfile::ReferenceKind;

use super::arg;
use super::members::{descriptor, FIELD, CONSTRUCTOR, METHOD};
use crate::vm::{Data, Execution, Fault, Handle, Member, Result, Value};

const HANDLES: &str = "java/lang/invoke/MethodHandles";
pub(super) const LOOKUP: &str = "java/lang/invoke/MethodHandles$Lookup";
pub(super) const TYPE: &str = "java/lang/invoke/MethodType";
pub(super) const HANDLE: &str = "java/lang/invoke/MethodHandle";
const WALKER: &str = "java/lang/StackWalker";
const FRAME: &str = "java/lang/StackWalker$StackFrame";
pub(super) const ELEMENT: &str = "java/lang/StackTraceElement";

impl Execution<'_> {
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

    fn trace_element(&mut self,frame:bool,owner:usize,class:&str,name:&str,descriptor:&str)->Result<Value>{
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
                let site=self.new_object("java/lang/invoke/ConstantCallSite")?;
                let target=self.new_object(HANDLE)?;
                self.put(target,"factory",arg(args,4)?)?;
                self.put(target,"type",arg(args,2)?)?;
                self.put(target,"method",arg(args,1)?)?;
                self.put(target,"descriptor",arg(args,3)?)?;
                self.put(site,"target",target)?;
                site
            }
            ("java/lang/invoke/CallSite"|"java/lang/invoke/ConstantCallSite","dynamicInvoker"|"getTarget")=>self.field(this,"target"),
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
            (FRAME | ELEMENT,"toString")=>{
                let class=self.text(self.field(this,"declaring"))?.replace('/',".");
                let method=self.text(self.field(this,"method"))?;
                self.string(format!("{class}.{method}(Unknown Source)"))?
            }
            (FRAME | ELEMENT, "getClassName") => self.string(self.text(self.field(this, "declaring"))?.replace('/', "."))?,
            (FRAME, "getDeclaringClass") => self.field(this, "declaring"),
            (FRAME | ELEMENT, "getMethodName") => self.field(this, "method"),
            (FRAME, "getDescriptor") => self.field(this, "desc"),
            (FRAME | ELEMENT, "getLineNumber") => Value::Int(-1),
            (FRAME | ELEMENT, "getFileName") => Null,
            (FRAME | ELEMENT, "isNativeMethod") => false.into(),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
