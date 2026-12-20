use std::sync::Arc;
use ristretto_classfile::attributes::{Annotation,Attribute};
use crate::vm::{Class,Data,Execution,Fault,Member,Result,Value,reference_type};
use super::{V_SERVER,V_MANAGER,V_PLUGIN,V_INFO,EVENTS,CHANNELS,commands,scheduler};

pub(super) const INITIALIZE:&str="com/velocitypowered/api/event/proxy/ProxyInitializeEvent";
pub(super) const SHUTDOWN:&str="com/velocitypowered/api/event/proxy/ProxyShutdownEvent";

const COMPONENT_LOGGER:&str="net/kyori/adventure/text/logger/slf4j/ComponentLogger";
const INJECTOR:&str="com/google/inject/Injector";
const MODULE:&str="com/google/inject/Module";
const ABSTRACT_MODULE:&str="com/google/inject/AbstractModule";
const BINDER:&str="com/google/inject/Binder";
const CONFIGURE:&str="(Lcom/google/inject/Binder;)V";
const LITERAL:&str="com/google/inject/TypeLiteral";
const BINDING:&str="com/google/inject/binder/AnnotatedBindingBuilder";

pub(super) fn native(class:&str)->bool{
    matches!(class,INJECTOR|MODULE|ABSTRACT_MODULE|BINDER|LITERAL|BINDING|"com/google/inject/Inject")
}

fn annotated(class:&Class,attributes:&[Attribute],kind:&str)->bool{
    class.annotations(attributes).iter().any(|a|class.utf8(a.type_index).ok()==Some(kind))
}

fn injected(class:&Class,attributes:&[Attribute])->bool{
    ["Lcom/google/inject/Inject;","Ljakarta/inject/Inject;","Ljavax/inject/Inject;"].iter().any(|a|annotated(class,attributes,a))
}

impl Execution<'_>{
    pub(super) fn injector_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use crate::java::arg;
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (MODULE,"configure")=>{
                let binder=first()?;
                let plugin=self.field(this,"plugin");
                for ty in [V_SERVER,V_MANAGER,EVENTS,CHANNELS,V_PLUGIN,commands::MANAGER,scheduler::V_SCHEDULER,"org/slf4j/Logger",COMPONENT_LOGGER]{
                    let object=self.velocity_service(&format!("L{ty};"),Value::Null,&mut Vec::new())?;
                    self.bind_velocity_service(binder,ty,object)?;
                }
                let main=self.vm.plugins[self.owner].info.main.clone();
                self.bind_velocity_service(binder,&main,plugin)?;
                Null
            }
            (ABSTRACT_MODULE,"<init>")=>Null,
            (LITERAL,"<init>")=>{
                let ty=self.captured_type(this)?;
                self.put(this,"type",ty)?;
                Null
            }
            (LITERAL,"getType")=>self.field(this,"type"),
            (LITERAL,"getRawType")=>self.raw_type(self.field(this,"type"))?,
            (ABSTRACT_MODULE|BINDER,"bind")=>{
                let key=first()?;
                let raw=if self.vm.heap.class(key)?=="java/lang/Class"{key}else{self.raw_type(self.field(key,"type"))?};
                let builder=self.new_object(BINDING)?;
                self.put(builder,"class",raw)?;
                self.put(builder,"injector",self.field(this,"injector"))?;
                builder
            }
            (BINDING|"com/google/inject/binder/LinkedBindingBuilder","toInstance")=>{
                let class=self.text(self.field(this,"class"))?.to_owned();
                self.put(self.field(this,"injector"),&class,first()?)?;
                Null
            }
            (INJECTOR,"getInstance")=>{
                let desc=format!("L{};",self.text(first()?)?);
                self.velocity_service(&desc,this,&mut Vec::new())?
            }
            (INJECTOR,"createChildInjector") if self.vm.classes.find(self.owner,"com/google/inject/Guice")?.is_some()=>{
                let module=self.new_object(MODULE)?;
                self.put(module,"plugin",self.field(this,"plugin"))?;
                let mut modules=vec![module];
                modules.extend(self.iterable_items(first()?)?);
                let list=self.list(modules)?;
                self.invoke(Member::new("com/google/inject/Guice","createInjector","(Ljava/lang/Iterable;)Lcom/google/inject/Injector;"),None,&[list],true)?
            }
            (INJECTOR,"createChildInjector")=>{
                let child=self.copy_object(this,INJECTOR)?;
                let binder=self.new_object(BINDER)?;
                self.put(binder,"injector",child)?;
                for module in self.iterable_items(first()?)?{
                    if self.override_call(module,"configure",CONFIGURE,&[binder])?.is_none(){
                        self.put(module,"injector",child)?;
                        let result=self.override_call(module,"configure","()V",&[]);
                        self.put(module,"injector",Null)?;
                        result?;
                    }
                    if matches!(self.object(module)?.data,Data::Lambda(..)){continue;}
                    let class=self.vm.classes.required(self.module(module),self.vm.heap.class(module)?)?;
                    for (index,method) in class.file.methods.iter().enumerate(){
                        if !annotated(&class,&method.attributes,"Lcom/google/inject/Provides;"){continue;}
                        let signature=class.generic_signature(&method.attributes).unwrap_or(class.signature(method)?.descriptor);
                        let (_,result)=signature.split_once(')').ok_or_else(||Fault::invalid("invalid provider signature"))?;
                        let key=format!("provider.{result}");
                        if self.field(child,&key)!=Null{return Err(Fault::new("com/google/inject/CreationException",format!("duplicate provider for {result}")));}
                        let binding=self.new_object(BINDING)?;
                        self.put(binding,"module",module)?;
                        self.put(binding,"method",Value::Int(index as i32))?;
                        self.put(child,&key,binding)?;
                    }
                }
                child
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    fn bind_velocity_service(&mut self,binder:Value,ty:&str,value:Value)->Result<()>{
        let class=self.vm.heap.class_object(self.owner,ty)?;
        let binding=self.virtual_call(binder,"bind","(Ljava/lang/Class;)Lcom/google/inject/binder/AnnotatedBindingBuilder;",&[class])?;
        self.virtual_call(binding,"toInstance","(Ljava/lang/Object;)V",&[value])?;
        Ok(())
    }

    fn velocity_service(&mut self,desc:&str,injector:Value,chain:&mut Vec<String>)->Result<Value>{
        let binding=self.field(injector,&format!("provider.{desc}"));
        if binding!=Value::Null{
            let cached=self.field(binding,"value");
            if cached!=Value::Null{return Ok(cached);}
            if chain.len()>=32||chain.iter().any(|name|name==desc){
                return Err(Fault::new("com/google/inject/ProvisionException",format!("recursive provider for {desc}")));
            }
            let module=self.field(binding,"module");
            let class=self.vm.classes.required(self.module(module),self.vm.heap.class(module)?)?;
            let index=self.field(binding,"method").int()? as usize;
            chain.push(desc.to_owned());
            let args=self.inject_args(&class,index,injector,chain)?;
            let value=self.execute(&class,index,module,&args)?;
            chain.pop();
            let attributes=&class.file.methods[index].attributes;
            if ["Lcom/google/inject/Singleton;","Ljavax/inject/Singleton;","Ljakarta/inject/Singleton;"].iter().any(|a|annotated(&class,attributes,a)){
                self.put(binding,"value",value)?;
            }
            return Ok(value);
        }
        let ty=reference_type(desc).ok_or_else(||Fault::invalid("unsupported injected value"))?;
        let ty=ty.split('<').next().unwrap_or(ty);
        let bound=self.field(injector,ty);
        if bound!=Value::Null{return Ok(bound);}
        match ty{
            INJECTOR=>Ok(injector),
            COMPONENT_LOGGER|"org/slf4j/Logger"|"org/apache/logging/log4j/Logger"|"java/util/logging/Logger"=>{
                self.named(ty,&self.vm.plugins[self.owner].info.name.clone())
            }
            "java/nio/file/Path"|"java/io/File"=>{
                let path=self.vm.plugins[self.owner].data_dir.to_string_lossy().into_owned();
                self.allocate(ty,Data::Text(path))
            }
            super::protocol::SERVER|V_SERVER=>{
                let server=self.named(V_SERVER,"Calcite")?;
                let manager=self.velocity_connections()?;
                self.put(server,"cm",manager)?;
                Ok(server)
            }
            V_PLUGIN|V_INFO=>self.proxy_metadata(self.owner,ty),
            EVENTS|super::VELOCITY_EVENTS=>self.named(super::VELOCITY_EVENTS,"Calcite"),
            V_MANAGER|CHANNELS|commands::MANAGER|scheduler::V_SCHEDULER=>self.named(ty,"Calcite"),
            _=>{
                for plugin in &self.vm.plugins{
                    if plugin.instance!=Value::Null&&plugin.info.platform==crate::Platform::Velocity
                        &&self.vm.classes.is_a(self.module(plugin.instance),&plugin.info.main,ty)?{
                        return Ok(plugin.instance);
                    }
                }
                if let Some(class)=self.vm.classes.find(self.owner,ty)?{
                    return self.inject_class(class,injector,chain);
                }
                if ty.ends_with("/bstats/velocity/Metrics$Factory")&&let Some(class)=self.velocity_metrics_factory(ty)?{
                    return self.inject_class(class,injector,chain);
                }
                Err(Fault::new("com/google/inject/ConfigurationException",format!("no binding for {}",ty.replace('/',"."))))
            }
        }
    }

    fn velocity_metrics_factory(&mut self,name:&str)->Result<Option<Arc<Class>>>{
        let mut pending=self.vm.classes.loaders[self.owner].imports.clone();
        let mut seen=std::collections::HashSet::from([self.owner]);
        while let Some(id)=pending.pop(){
            if !seen.insert(id)||!self.vm.plugins[id].loaded{continue;}
            if let Some(class)=self.vm.classes.find(id,name)?{
                if self.vm.plugins[class.owner].loaded&&class.file.methods.iter().any(|method|{
                    class.utf8(method.name_index).ok()==Some("<init>")&&injected(&class,&method.attributes)
                }){return Ok(Some(class));}
            }
            pending.extend_from_slice(&self.vm.classes.loaders[id].imports);
        }
        Ok(None)
    }

    fn injected_value(&mut self,ty:&Class,annotations:&[Annotation],desc:&str,injector:Value,chain:&mut Vec<String>)->Result<Value>{
        if self.field(injector,"sponge")!=Value::Null{
            let name=reference_type(desc).ok_or_else(||Fault::invalid("unsupported injected type"))?;
            let name=name.split('<').next().unwrap_or(name);
            if let Some(value)=crate::sponge::service(self,ty,annotations,name)?{return Ok(value);}
            if name==INJECTOR{return Ok(injector);}
            if self.vm.classes.find(self.owner,name)?.is_some(){return self.inject_instance(name,injector,chain);}
            return Err(Fault::invalid(format!("no Sponge binding for {name}")));
        }
        self.velocity_service(desc,injector,chain)
    }

    fn inject_args(&mut self,ty:&Class,index:usize,injector:Value,chain:&mut Vec<String>)->Result<Vec<Value>>{
        let method=&ty.file.methods[index];
        let params=method.attributes.iter().find_map(|a|match a{
            Attribute::RuntimeVisibleParameterAnnotations{parameter_annotations,..}=>Some(parameter_annotations),
            _=>None
        });
        let mut generic=ty.generic_signature(&method.attributes).and_then(|s|s.split_once('(')).map(|(_,s)|crate::vm::type_sequence(s));
        ty.signature(method)?.arguments().enumerate().map(|(i,desc)|{
            let desc=generic.as_mut().and_then(|args|args.next()).filter(|s|s.contains('<')).unwrap_or(desc);
            let annotations=params.and_then(|params|params.get(i)).map_or(&[][..],|p|p.annotations.as_slice());
            self.injected_value(ty,annotations,desc,injector,chain)
        }).collect()
    }

    pub(crate) fn inject_sponge(&mut self,main:&str,container:Value)->Result<Value>{
        let injector=self.new_object(INJECTOR)?;
        self.put(injector,"sponge",container)?;
        self.inject_instance(main,injector,&mut Vec::new())
    }

    pub(crate) fn velocity_plugin(&mut self,main:&str)->Result<Value>{
        let injector=self.new_object(INJECTOR)?;
        self.inject_instance(main,injector,&mut Vec::new())
    }

    fn inject_instance(&mut self,main:&str,injector:Value,chain:&mut Vec<String>)->Result<Value>{
        let class=self.vm.classes.required(self.owner,main)?;
        self.inject_class(class,injector,chain)
    }

    fn inject_class(&mut self,ty:Arc<Class>,injector:Value,chain:&mut Vec<String>)->Result<Value>{
        let main=ty.name.as_str();
        if chain.len()>=32||chain.iter().any(|name|name==main){
            return Err(Fault::new("com/google/inject/ProvisionException",format!("recursive dependency for {main}")));
        }
        chain.push(main.to_owned());
        let mut ctor=None;
        for (index,method) in ty.file.methods.iter().enumerate(){
            if ty.utf8(method.name_index)?=="<init>"&&injected(&ty,&method.attributes)&&ctor.replace(index).is_some(){
                return Err(Fault::invalid("multiple injected constructors"));
            }
        }
        let index=ctor.or_else(||ty.method("<init>","()V")).ok_or_else(||Fault::invalid("no injected or default constructor"))?;
        let args=self.inject_args(&ty,index,injector,chain)?;
        let plugin=self.in_loader(ty.owner,|exec|exec.new_object(main))?;
        let entry=chain.len()==1&&self.vm.plugins[self.owner].info.main==main;
        let sponge_entry=entry&&self.field(injector,"sponge")!=Value::Null;
        if entry{self.put(injector,"plugin",plugin)?;}
        if sponge_entry{
            self.vm.plugins[self.owner].instance=plugin;
            crate::sponge::bind_container(self,&ty,index,plugin,&args)?;
        }
        self.execute(&ty,index,plugin,&args)?;
        if entry&&!sponge_entry{self.vm.plugins[self.owner].instance=plugin;}
        let mut lineage=vec![ty];
        while let Some(class)=lineage.last()&&let Some(parent)=&class.parent{
            let Some(base)=self.vm.classes.find(class.owner,parent)?else{break;};
            if lineage.iter().any(|class|class.slot==base.slot){return Err(Fault::invalid("cyclic superclass"));}
            lineage.push(base);
        }
        for class in lineage.into_iter().rev(){
            for field in &class.file.fields{
                if !injected(&class,&field.attributes){continue;}
                let desc=class.utf8(field.descriptor_index)?;
                let signature=class.generic_signature(&field.attributes).filter(|s|s.contains('<')).unwrap_or(desc);
                let value=self.injected_value(&class,class.annotations(&field.attributes),signature,injector,chain)?;
                self.instance_field(Member::new(&class.name,class.utf8(field.name_index)?,desc),plugin,Some(value))?;
            }
            for (index,method) in class.file.methods.iter().enumerate(){
                let member=class.signature(method)?;
                if member.name!="<init>"&&injected(&class,&method.attributes){
                    let args=self.inject_args(&class,index,injector,chain)?;
                    self.execute(&class,index,plugin,&args)?;
                }
            }
        }
        chain.pop();
        Ok(plugin)
    }

    pub(crate) fn velocity_lifecycle(&mut self,enabled:bool)->Result<()>{
        if enabled{
            let instance=self.vm.plugins[self.owner].instance;
            self.register_listener(instance,self.owner)?;
        }else{
            let closed=self.new_object(super::network::CLOSED)?;
            self.fire_plugin_listeners(closed)?;
        }
        let event=self.new_object(if enabled{INITIALIZE}else{SHUTDOWN})?;
        self.fire_plugin_listeners(event)?;
        if enabled{
            let bound=self.new_object(super::network::BOUND)?;
            self.fire_plugin_listeners(bound)?;
        }
        Ok(())
    }
}
