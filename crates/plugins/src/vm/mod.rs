mod arrays;
mod class;
mod dynamic;
mod bootstrap;
mod frame;
mod heap;
mod hierarchy;
mod links;

use links::{ResolvedLink, Site};
mod value;

use std::sync::Arc;

use ristretto_classfile::attributes::Attribute;
use ristretto_classfile::{Constant, MethodAccessFlags};

use crate::{Log, Plugins, Server};
use class::State;
pub(crate) use dynamic::{lambda_interface, reference_type};
pub(crate) use frame::{array_type,Continuation};
pub(crate) use class::{Class, Classes, Loader};
pub(crate) use heap::{EXACT_UNITS, Heap};
pub(crate) use value::{Data, Fault, Handle, Member, Object, Result, Value, type_sequence};

const MAX_DEPTH: u16 = 768;
const MAX_STACK:usize=10<<20;
const MAX_INSTRUCTIONS: usize = 4_000_000;
const COMPLETION_INSTRUCTIONS: usize = MAX_INSTRUCTIONS * 3;
const LIFECYCLE_INSTRUCTIONS: usize = 6_144_000_000;
const MAX_WRITTEN: usize = crate::java::io::MAX_TRANSFER;
const LIBBY: &str = "com/alessiodp/libby/maven/";

pub(crate) struct Execution<'a> {
    pub vm: &'a mut Plugins,
    pub server: Option<&'a mut dyn Server>,
    pub owner: usize,
    pub principal:usize,
    pub bindings:Vec<(Value,Value)>,
    pub event_failures:usize,
    pub background:bool,
    pub channel_loop:Value,
    pub suspended:Option<Continuation>,
    pub chunk_slice:Option<std::time::Instant>,
    pub resuming:Continuation,
    blocked:Option<(Site,std::time::Instant)>,
    depth: u16,
    stack_start:usize,
    pub frames: Vec<(Arc<Class>, usize)>,
    free_frames: Vec<frame::Frame>,
    remaining: usize,
    write_allowance: usize,
}

impl<'a> Execution<'a> {
    pub fn new(vm: &'a mut Plugins, server: Option<&'a mut dyn Server>, owner: usize) -> Self {
        Self { vm, server, owner, principal:owner,bindings:Vec::new(),event_failures:0,background:false,channel_loop:Value::Null,suspended:None,chunk_slice:None,resuming:Continuation::default(), blocked:None, depth: 0, stack_start:0, frames: Vec::new(), free_frames: Vec::new(), remaining: MAX_INSTRUCTIONS, write_allowance: MAX_WRITTEN }
    }

    pub(crate) fn as_plugin<T>(&mut self,plugin:usize,run:impl FnOnce(&mut Self)->T)->T{
        let caller=std::mem::replace(&mut self.principal,plugin);
        let result=self.in_loader(plugin,run);
        self.principal=caller;
        result
    }

    pub(crate) fn in_loader<T>(&mut self,plugin:usize,run:impl FnOnce(&mut Self)->T)->T{
        let loader=std::mem::replace(&mut self.owner,plugin);
        let result=run(self);
        self.owner=loader;
        result
    }

    pub fn server(&self) -> Result<&dyn Server> {
        self.server.as_deref().ok_or_else(|| Fault::invalid("server not available during bootstrap"))
    }

    pub fn server_mut(&mut self) -> Result<&mut (dyn Server + 'a)> {
        self.server.as_deref_mut().ok_or_else(|| Fault::invalid("server not available during bootstrap"))
    }

    pub(crate) fn completion_handler<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        let caller = std::mem::replace(&mut self.remaining, COMPLETION_INSTRUCTIONS);
        let result = run(self);
        self.remaining = caller;
        result
    }

    pub(crate) fn allow_packet_work(&mut self,length:usize){
        self.remaining=MAX_INSTRUCTIONS*12+length.saturating_mul(512).min(32_000_000);
    }

    pub(crate) fn allow_async_work(&mut self) {
        self.remaining = MAX_INSTRUCTIONS * 8;
    }

    pub(crate) fn allow_lifecycle_work(&mut self) {
        self.remaining = LIFECYCLE_INSTRUCTIONS;
        self.write_allowance = crate::java::io::MAX_DOWNLOAD;
    }

    pub(crate) fn allow_server_load_work(&mut self){
        self.allow_lifecycle_work();
        self.remaining=LIFECYCLE_INSTRUCTIONS*2;
    }

    pub(crate) fn charge_write(&mut self, size:usize) -> Result<()> {
        self.write_allowance = self.write_allowance.checked_sub(size)
            .ok_or_else(|| Fault::invalid("plugin file write budget exceeded"))?;
        self.charge(512+size/16)
    }

    pub fn charge(&mut self, amount: usize) -> Result<()> {
        self.remaining = self.remaining.checked_sub(amount)
            .ok_or_else(|| Fault::invalid("plugin instruction budget exceeded"))?;
        Ok(())
    }

    pub fn log(&mut self, level: Log, message: &str) {
        let name = &self.vm.plugins[self.owner].info.name;
        (self.vm.environment.log)(level, &format!("[{name}] {message}"));
    }

    pub fn allocate(&mut self, class: &str, data: Data) -> Result<Value> {
        self.vm.heap.allocate(self.owner, class, data)
    }

    pub fn copy_object(&mut self, source:Value, class:&str)->Result<Value> {
        let object = self.object(source)?.clone();
        let value = self.vm.heap.allocate(object.owner, class, object.data)?;
        for (name,item) in object.fields { self.put(value,&name,item)?; }
        Ok(value)
    }

    pub fn new_object(&mut self, class: &str) -> Result<Value> {
        if let Some(ty) = self.vm.classes.find(self.owner, class)? {
            self.initialize(&ty)?;
            return self.vm.heap.allocate(ty.owner, class, Data::Empty);
        }
        self.allocate(class, Data::Empty)
    }

    pub fn string(&mut self, text: impl Into<String>) -> Result<Value> {
        self.vm.heap.string(text)
    }

    pub fn text(&self, value: Value) -> Result<&str> {
        self.vm.heap.text(value)
    }

    pub fn object(&self, value: Value) -> Result<&Object> {
        self.vm.heap.object(value)
    }

    pub fn object_mut(&mut self, value: Value) -> Result<&mut Object> {
        self.vm.heap.object_mut(value)
    }

    pub fn field(&self, value: Value, name: &str) -> Value {
        self.vm.heap.field(value, name)
    }

    pub fn put(&mut self, value: Value, name: &str, item: Value) -> Result<()> {
        self.vm.heap.put(value, name, item)
    }

    pub fn is_instance(&mut self, value: Value, target: &str) -> Result<bool> {
        if value == Value::Null {
            return Ok(false);
        }
        let object = self.vm.heap.object(value)?;
        if target=="java/lang/annotation/Annotation"&&object.get("annotationType").is_some(){return Ok(true);}
        if let Some(interface)=dynamic::lambda_interface(target){return Ok(dynamic::lambda_class(object).is_some()&&&*object.class==interface);}
        if (&*object.class==crate::java::proxy::PROXY||matches!(object.data,Data::Lambda(..)))&&self.proxy_instance(value,target)?{return Ok(true);}
        let object=self.vm.heap.object(value)?;
        self.vm.classes.is_a(object.owner, &object.class, target)
    }

    fn runtime_type(&self,name:&str)->bool{
        self.native_class(name)||[
            "javax/","jdk/","sun/","com/sun/","org/w3c/","org/xml/","net/minecraft/","com/mojang/","net/kyori/",
            "net/md_5/bungee/","com/velocitypowered/api/","com/destroystokyo/paper/","org/spigotmc/",
            "io/netty/","it/unimi/dsi/fastutil/","org/apache/commons/","org/apache/logging/","org/slf4j/",
            "org/yaml/snakeyaml/","org/joml/","com/google/inject/","org/jetbrains/annotations/"
        ].iter().any(|prefix|name.starts_with(prefix))
    }

    pub fn constant(&mut self, class: &Class, index: u16) -> Result<Value> {
        let pool = &class.file.constant_pool;
        match pool.try_get(index)? {
            Constant::Integer(i) => Ok(Value::Int(*i)),
            Constant::Long(i) => Ok(Value::Long(*i)),
            Constant::Float(f) => Ok(Value::Float(*f)),
            Constant::Double(f) => Ok(Value::Double(*f)),
            Constant::String(i) => {
                let literal=pool.try_get_utf8(*i)?;
                match literal.as_str(){
                    Some(text)=>self.vm.heap.intern(text),
                    None=>self.vm.heap.intern_units(literal.to_utf16()?),
                }
            }
            Constant::Class(_) => {
                let name=class.class_name(index)?;
                let owner=if let Some(owner)=self.vm.classes.literal_owner(class.owner,name){owner}
                else if self.runtime_type(name){class.owner}
                else{return Err(Fault::new("java/lang/NoClassDefFoundError",name));};
                self.vm.heap.class_object(owner,name)
            }
            Constant::MethodType(i) => self.allocate("java/lang/invoke/MethodType", Data::Text(class.utf8(*i)?.into())),
            Constant::MethodHandle { .. } => self.allocate("java/lang/invoke/MethodHandle",
                Data::Lambda(Arc::new(class.handle(index)?), Vec::new())),
            other => Err(Fault::invalid(format!("unsupported constant {other:?}"))),
        }
    }

    fn enter_frame(&mut self)->Result<()>{
        let marker=0u8;
        let address=std::ptr::from_ref(&marker).addr();
        if self.depth==0{self.stack_start=address;}
        if self.depth>=MAX_DEPTH || address.abs_diff(self.stack_start)>=MAX_STACK{
            return Err(Fault::new("java/lang/StackOverflowError","plugin call stack limit reached"));
        }
        self.depth+=1;
        Ok(())
    }

    pub(crate) fn initialize(&mut self, class: &Arc<Class>) -> Result<()> {
        match self.vm.classes.runtime[class.slot].state {
            State::Ready | State::Initializing => return Ok(()),
            State::Failed => return Err(Fault::new("java/lang/NoClassDefFoundError", &class.name)),
            State::New => {}
        }
        self.enter_frame()?;
        self.vm.classes.runtime[class.slot].state = State::Initializing;
        let result = self.initialize_fields(class);
        self.vm.classes.runtime[class.slot].state = if result.is_ok() { State::Ready } else { State::Failed };
        self.depth -= 1;
        result
    }

    fn initialize_fields(&mut self, class: &Arc<Class>) -> Result<()> {
        if let Some(name) = &class.parent
            && let Some(parent) = self.vm.classes.find(class.owner, name)?
        {
            self.initialize(&parent)?;
        }
        for field in &class.file.fields {
            for attr in &field.attributes {
                if let Attribute::ConstantValue { constant_value_index, .. } = attr {
                    let value = self.constant(class, *constant_value_index)?;
                    self.vm.classes.runtime[class.slot].statics.insert(class.utf8(field.name_index)?.into(), value);
                }
            }
        }
        if let Some(index) = class.method("<clinit>", "()V") {
            self.execute(class, index, Value::Null, &[])?;
        }
        Ok(())
    }

    pub(crate) fn instance_field(&mut self, member: Member<'_>, this: Value, write: Option<Value>) -> Result<Value> {
        self.instance_field_at(None,member,this,write)
    }

    fn instance_field_at(&mut self,site:Option<Site>,member:Member<'_>,this:Value,write:Option<Value>)->Result<Value>{
        let source=self.vm.classes.declaring_field(self.owner,member)?;
        if source.is_none()&&let Some(value)=self.internal_field(member,this,write)?{return Ok(value);}
        if source.is_none()&&let Some(value)=self.inherited_field(member,this,write)?{return Ok(value);}
        if source.is_none()&&let Some(event)=crate::api::base_event_field(member)
            &&self.is_instance(this,event)?{
            if let Some(value)=write{self.put(this,member.name,value)?;}
            return Ok(self.field(this,member.name));
        }
        let owner=source.as_ref().map_or(member.class,|class|class.name.as_str());
        let key=format!("{}.{}",owner,member.name);
        if let Some(site)=site&&source.is_some(){
            self.vm.classes.links.remember_field(site,&key,member.descriptor,None);
        }
        if let Some(value) = write {
            self.put(this, &key, value)?;
        }
        Ok(self.object(this)?.get(&key).unwrap_or_else(|| Value::zero(member.descriptor)))
    }

    pub(crate) fn static_field(&mut self, member: Member<'_>, write: Option<Value>) -> Result<Value> {
        self.static_field_at(None,member,write)
    }

    fn static_field_at(&mut self,site:Option<Site>,member:Member<'_>,write:Option<Value>)->Result<Value>{
        if let Some(class)=self.vm.classes.declaring_field(self.owner,member)?{
            self.initialize(&class)?;
            if let Some(site)=site&&self.vm.classes.runtime[class.slot].state==State::Ready{
                self.vm.classes.links.remember_field(site,member.name,member.descriptor,Some(class.slot));
            }
            let fields=&mut self.vm.classes.runtime[class.slot].statics;
            if let Some(value)=write{fields.insert(member.name.into(),value);}
            return Ok(fields.get(member.name).copied().unwrap_or_else(|| Value::zero(member.descriptor)));
        }
        if member.descriptor=="Lnet/minecraft/world/phys/shapes/VoxelShape;"
            && let Some(shape)=self.shape_field(member,write)? {return Ok(shape);}
        if write.is_none() {
            if let Some(value) = self.library_field(member)? {
                return Ok(value);
            }
            if let Some(value) = self.api_field(member)? {
                return Ok(value);
            }
        }
        Err(self.unresolved(self.owner, member.class, Fault::new("java/lang/NoSuchFieldError", member.to_string()))?)
    }

    pub(crate) fn override_call(&mut self, receiver: Value, name: &str, desc: &str, args: &[Value]) -> Result<Option<Value>> {
        let object = self.object(receiver)?;
        let class = object.class.clone();
        let member = Member::new(&class,name,desc);
        if !matches!(&object.data,Data::Lambda(handle,_) if handle.handles(name,desc))
            && self.vm.classes.resolve(object.owner,&class,member)?.is_none() {
            return Ok(None);
        }
        self.invoke(member,Some(receiver),args,false).map(Some)
    }

    pub fn virtual_call(&mut self, receiver: Value, name: &str, desc: &str, args: &[Value]) -> Result<Value> {
        let class = Arc::clone(&self.object(receiver)?.class);
        self.invoke(Member::new(&class, name, desc), Some(receiver), args, false)
    }

    pub fn invoke(&mut self, member: Member<'_>, receiver: Option<Value>, args: &[Value], exact: bool) -> Result<Value> {
        self.invoke_at(None,member,receiver,args,exact)
    }

    fn invoke_at(&mut self,site:Option<Site>,member:Member<'_>,receiver:Option<Value>,args:&[Value],exact:bool)->Result<Value>{
        self.charge(5)?;
        self.enter_frame()?;
        let result = self.dispatch(site, member, receiver, args, exact);
        self.depth -= 1;
        result
    }

    fn dispatch(&mut self, site:Option<Site>,member: Member<'_>, receiver: Option<Value>, args: &[Value], exact: bool) -> Result<Value> {
        let (owner, ty) = if let Some(this) = receiver {
            let object = self.object(this)?;
            if member.name=="getClass"&&member.descriptor=="()Ljava/lang/Class;"{
                let owner=object.owner;
                if let Some(class)=dynamic::lambda_class(object){return self.vm.heap.class_object(owner,&class);}
                let class=Arc::clone(&object.class);
                return self.vm.heap.class_object(owner,&class);
            }
            if !exact&&&*object.class==crate::java::proxy::PROXY&&!matches!(member.name,"getClass"|"notify"|"notifyAll"|"wait"|"finalize"){
                return self.invoke_proxy(this,member,args);
            }
            if let Data::Lambda(target, captured) = &object.data
                && target.handles(member.name,member.descriptor)
            {
                let target = Arc::clone(target);
                let mut all = captured.clone();
                all.extend_from_slice(args);
                let owner = object.owner;
                return self.in_loader(owner,|exec|exec.call_handle(&target,&all,member.result()));
            }
            if exact{(self.owner,None)}else{(object.owner,Some(Arc::clone(&object.class)))}
        }else{(self.owner,None)};
        let receiver_type=ty;
        let ty=receiver_type.as_deref().unwrap_or(member.class);
        let this=receiver.unwrap_or_default();
        if matches!(member.class,crate::java::signaling::HEADERS|crate::java::signaling::DEFAULT_HEADERS)
            && let Some(value)=self.signaling_method(member,this,args)?{return Ok(value);}
        if member.class.ends_with("/jarrelocator/JarRelocator") && member.name=="run" && member.descriptor=="()V"
            && self.relocate_jar(member.class,this)? { return Ok(Value::Null); }
        if member.class.ends_with("/snakeyaml/Yaml")
            &&let Some(value)=self.yaml_document(member,this,args)?{return Ok(value);}
        if member.class.starts_with(LIBBY)&&let Some(value)=self.libby_collector(member,this,args)?{return Ok(value);}
        let cached = site.and_then(|key| self.vm.classes.links.method(key, owner, receiver_type.as_deref(), exact));
        let native_cached = matches!(cached, Some(ResolvedLink::Native));
        let target = match cached {
            Some(ResolvedLink::Bytecode(class, index)) => Some((class, index)),
            Some(ResolvedLink::Native) => None,
            None => {
                let resolved = self.vm.classes.resolve(owner, ty, member)?;
                if let (Some(key), Some((class, index))) = (site, &resolved) {
                    let plain = !matches!(
                        member.class,
                        crate::java::signaling::HEADERS | crate::java::signaling::DEFAULT_HEADERS
                    ) && !member.class.ends_with("/jarrelocator/JarRelocator")
                        && !member.class.ends_with("/snakeyaml/Yaml")
                        && !member.class.starts_with(LIBBY)
                        && !class.name.starts_with("org/cloudburstmc/netty/")
                        && !class.name.starts_with("tel/schich/libdatachannel/")
                        && !class.name.starts_with("org/cloudburstmc/nbt/");
                    self.vm.classes.links.remember_method(
                        key,
                        owner,
                        receiver_type.clone(),
                        exact,
                        class,
                        *index,
                        args.len(),
                        member.result() == "V",
                        plain,
                    );
                }
                resolved
            }
        };
        if let Some((class, index)) = target {
            if receiver.is_none() {
                self.initialize(&class)?;
            }
            if class.name.starts_with("org/cloudburstmc/netty/")
                && let Some(value)=self.in_loader(class.owner,|exec|exec.signaling_method(member,this,args))?{return Ok(value);}
            if class.name.starts_with("tel/schich/libdatachannel/")
                && let Some(value)=self.in_loader(class.owner,|exec|exec.rtc_method(member,this,args))?{return Ok(value);}
            if class.name.starts_with("org/cloudburstmc/nbt/")&&let Some(value)=self.in_loader(class.owner,|exec|{
                exec.cloudburst_nbt(&class.name,member,this,args)
            })?{return Ok(value);}
            return self.execute(&class, index, this, args);
        }
        if !native_cached && member.arguments().count() != args.len() {
            return Err(Fault::invalid(format!("argument count mismatch for {member}")));
        }
        if let Some(key) = site && !native_cached {
            self.vm.classes.links.remember_native(key, owner, receiver_type.clone(), exact, args.len());
        }
        if !exact && member.class=="java/lang/Object" && member.name=="toString" && this!=Value::Null {
            let text=self.describe(this,"")?;
            return self.string(text);
        }
        if self.server.is_none() && member.class=="org/bukkit/Bukkit" && member.name=="getServer"
            && member.descriptor=="()Lorg/bukkit/Server;" {
            return Ok(Value::Null);
        }
        let library=if member.class=="java/lang/reflect/Field" && member.descriptor.starts_with("(Ljava/lang/Object;")
            && (member.name.starts_with("get")||member.name.starts_with("set")){
            let declaring=self.field(this,"class");
            let owner=if Classes::platform(self.text(declaring)?){self.owner}else{self.object(declaring)?.owner};
            self.in_loader(owner,|exec|exec.library(member,this,args))?
        }else{self.library(member,this,args)?};
        if let Some(value) = library {
            return Ok(value);
        }
        if let Some(value) = self.api(member, this, args)? {
            return Ok(value);
        }
        if !matches!(member.name, "<init>" | "<clinit>") {
            let source = self.vm.classes.find(owner,ty)?;
            if source.is_none() && receiver.is_some() && ty != member.class {
                let concrete = Member::new(ty, member.name, member.descriptor);
                if let Some(value) = self.library(concrete, this, args)? {
                    return Ok(value);
                }
                if let Some(value) = self.api(concrete, this, args)? {
                    return Ok(value);
                }
            }
            let mut visited=std::collections::HashSet::new();
            let mut pending=Vec::new();
            if let Some(class)=source{pending.push(class);}
            while let Some(class)=pending.pop(){
                if !visited.insert(class.slot){continue;}
                for parent in class.parent.iter().chain(&class.interfaces){
                    if let Some(base)=self.vm.classes.find(class.owner,parent)?{
                        pending.push(base);
                        continue;
                    }
                    if parent==member.class{continue;}
                    let inherited = Member::new(parent, member.name, member.descriptor);
                    if let Some(value) = self.library(inherited, this, args)? {
                        return Ok(value);
                    }
                    if let Some(value) = self.api(inherited, this, args)? {
                        return Ok(value);
                    }
                }
            }
        }
        if member.name=="clone" && this!=Value::Null && args.is_empty(){
            let class=self.object(this)?.class.clone();
            return self.copy_object(this,&class);
        }
        Err(self.unresolved(owner, member.class, Fault::missing(&member))?)
    }

    fn unresolved(&mut self, owner: usize, class: &str, missing: Fault) -> Result<Fault> {
        if Classes::platform(class) || self.native_class(class) || self.vm.classes.find(owner, class)?.is_some() {
            return Ok(missing);
        }
        Ok(Fault::new("java/lang/NoClassDefFoundError", class))
    }

    pub(super) fn execute_fast(&mut self, target: &Arc<Class>, method: usize, this: Value, args: &[Value], is_static: bool) -> Result<Value> {
        self.charge(5)?;
        self.enter_frame()?;
        let result = if is_static {
            match self.initialize(target) {
                Ok(()) => self.execute(target, method, this, args),
                Err(err) => Err(err),
            }
        } else {
            self.execute(target, method, this, args)
        };
        self.depth -= 1;
        result
    }

    pub fn execute(&mut self, class: &Arc<Class>, index: usize, this: Value, args: &[Value]) -> Result<Value> {
        let method = &class.file.methods[index];
        let receiver = (!method.access_flags.contains(MethodAccessFlags::STATIC)).then_some(this);
        let caller = self.principal;
        if class.owner!=caller && (self.vm.requires_classpath(class.owner,caller)
            || receiver.is_some_and(|object|self.provides_service(class.owner,object))) {
            self.principal = class.owner;
        }
        let saved = std::mem::replace(&mut self.owner, class.owner);
        self.frames.push((class.clone(), index));
        let result = self.interpret(class, method, receiver, args);
        self.frames.pop();
        self.principal = caller;
        self.owner = saved;
        let returned=match &result {Ok(value)=>*value,Err(fault)=>fault.object};
        self.vm.heap.retain(&[returned]);
        result.map_err(|mut fault| {
            if fault.trace.len() < 12 {
                let signature=class.signature(method).unwrap_or_else(|_|Member::new(&class.name,"<invalid>",""));
                fault.trace.push(match fault.instruction.take() {
                    Some(pc) => format!("{signature} (instruction {pc})"),
                    None => signature.to_string(),
                });
            }
            fault
        })
    }
}

#[cfg(test)]
pub(crate) fn test_plugins() -> Plugins {
    let environment = crate::Environment {
        version: calcite_data::VERSION_NAME,
        protocol: calcite_data::PROTOCOL_VERSION,
        data_version: calcite_data::WORLD_VERSION,
        dye_color: |_, _| unreachable!(),
        mix_dyes: |_, _| unreachable!(),
        entity_layout: |_| unreachable!(),
        entity_fields: |_| unreachable!(),
        entity_traits: |_| unreachable!(),
        registry: |_| unreachable!(),
        entry_id: |_, _| unreachable!(),
        log: |_, message| panic!("{message}"),
    };
    Plugins::bootstrap(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/vm"), environment).unwrap()
}

#[cfg(test)]
#[test]
fn completion_handlers_restore_the_caller_and_isolate_exhaustion() {
    let mut plugins = test_plugins();
    let mut exec = Execution::new(&mut plugins, None, 0);
    exec.charge(MAX_INSTRUCTIONS - 1).unwrap();
    for owner in [1, 0, 1] {
        exec.completion_handler(|vm| {
            vm.as_plugin(owner, |vm| vm.charge(COMPLETION_INSTRUCTIONS)).unwrap();
            let error = vm.as_plugin(2, |vm| vm.charge(1)).unwrap_err();
            assert_eq!(error.message, "plugin instruction budget exceeded");
        });
        assert_eq!(exec.remaining, 1);
        assert_eq!(exec.principal, 0);
    }
    exec.charge(1).unwrap();
    assert!(exec.charge(1).is_err());
}
