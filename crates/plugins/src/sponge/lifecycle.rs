use super::{CONTAINER,LEGACY_CONTAINER,GAME,SERVER};
use crate::vm::{Class,Data,Execution,Fault,Result,Value,reference_type};
use ristretto_classfile::attributes::{Annotation,AnnotationElement,Attribute,Instruction};

const CONSTRUCT:&str="org/spongepowered/api/event/lifecycle/ConstructPluginEvent";
const STARTING:&str="org/spongepowered/api/event/lifecycle/StartingEngineEvent";
pub(super) const PROVIDE:&str="org/spongepowered/api/event/lifecycle/ProvideServiceEvent$EngineScoped";
const STARTED:&str="org/spongepowered/api/event/lifecycle/StartedEngineEvent";
const STOPPING:&str="org/spongepowered/api/event/lifecycle/StoppingEngineEvent";
pub(super) const REGISTER:&str="org/spongepowered/api/event/lifecycle/RegisterCommandEvent";
const LEGACY_START:&str="org/spongepowered/api/event/game/state/GameStartingServerEvent";
const LEGACY_STOP:&str="org/spongepowered/api/event/game/state/GameStoppingServerEvent";

pub(crate) fn service(exec:&mut Execution<'_>,class:&Class,annotations:&[Annotation],ty:&str)->Result<Option<Value>>{
    let plugin=&exec.vm.plugins[exec.owner];
    let value=match ty{
        CONTAINER|LEGACY_CONTAINER if exec.vm.heap.class(plugin.context)?==ty=>plugin.context,
        GAME|SERVER|super::EVENTS|super::PLUGINS|super::PLATFORM|super::METRICS|"org/spongepowered/api/command/CommandManager"|"org/spongepowered/api/scheduler/Scheduler"|"org/spongepowered/api/network/channel/ChannelManager"=>exec.named(ty,"Calcite")?,
        name if name.ends_with("/logging/log4j/Logger")&&exec.vm.classes.find(exec.owner,name)?.is_none()=>exec.named("org/apache/logging/log4j/Logger",&plugin.info.name.clone())?,
        "org/apache/logging/log4j/Logger"|"org/slf4j/Logger"=>exec.named(ty,&plugin.info.name.clone())?,
        "java/nio/file/Path"|"java/io/File"=>{
            let mut path=plugin.data_dir.clone();
            for annotation in annotations{
                let kind=class.utf8(annotation.type_index)?;
                if !matches!(kind,"Lorg/spongepowered/api/config/ConfigDir;"|"Lorg/spongepowered/api/config/DefaultConfig;"){continue;}
                let mut shared=true;
                for pair in &annotation.elements{
                    if class.utf8(pair.name_index)?=="sharedRoot"&&let AnnotationElement::Boolean{const_value_index}=pair.value{
                        shared=*class.file.constant_pool.try_get_integer(const_value_index)?!=0;
                    }
                }
                if shared{path.pop();}
                if kind.ends_with("/DefaultConfig;"){
                    path.push(if shared{format!("{}.conf",plugin.info.name)}else{"config.conf".to_owned()});
                }
            }
            exec.allocate(ty,Data::Text(path.to_string_lossy().into_owned()))?
        }
        _=>return Ok(None)
    };
    Ok(Some(value))
}

pub(crate) fn bind_container(exec:&mut Execution<'_>,class:&Class,ctor:usize,instance:Value,args:&[Value])->Result<()>{
    let container=exec.vm.plugins[exec.owner].context;
    let Some(parameter)=args.iter().position(|&value|value==container)else{return Ok(())};
    let method=&class.file.methods[ctor];
    let slot=1+class.signature(method)?.arguments().take(parameter).map(|ty|if matches!(ty,"J"|"D"){2}else{1}).sum::<usize>();
    let Some(code)=method.attributes.iter().find_map(|attr|match attr{
        Attribute::Code{code,..}=>Some(code),
        _=>None
    })else{return Ok(())};
    for ops in code.windows(3){
        let [Instruction::Aload_0,load,Instruction::Putfield(index)]=ops else{continue};
        let local=match load{
            Instruction::Aload_1=>1,Instruction::Aload_2=>2,Instruction::Aload_3=>3,
            Instruction::Aload(i)=>usize::from(*i),Instruction::Aload_w(i)=>usize::from(*i),
            _=>continue
        };
        if local!=slot{continue;}
        let field=class.member(*index)?;
        if field.class==class.name&&reference_type(field.descriptor)==Some(exec.vm.heap.class(container)?){
            exec.instance_field(field,instance,Some(container))?;
        }
    }
    Ok(())
}

pub(crate) fn construct(exec:&mut Execution<'_>,main:&str)->Result<Value>{
    let legacy=exec.vm.plugins[exec.owner].info.metadata["sponge-legacy"]==true;
    let container=exec.new_object(if legacy{LEGACY_CONTAINER}else{CONTAINER})?;
    exec.vm.plugins[exec.owner].context=container;
    let result=exec.inject_sponge(main,container).and_then(|instance|{
        register(exec,instance)?;
        Ok(instance)
    });
    if result.is_err(){
        let plugin=&mut exec.vm.plugins[exec.owner];
        plugin.instance=Value::Null;
        plugin.context=Value::Null;
    }
    result
}

pub(super) fn register(exec:&mut Execution<'_>,listener:Value)->Result<()>{
    let container=exec.vm.plugins[exec.owner].context;
    let mut source=exec.vm.classes.find(exec.module(listener),exec.vm.heap.class(listener)?)?;
    let mut seen=std::collections::HashSet::new();
    let mut methods=std::collections::HashSet::new();
    while let Some(class)=source{
        if !seen.insert(class.slot){return Err(Fault::invalid("cyclic listener hierarchy"));}
        for method in &class.file.methods{
            let signature=class.signature(method)?;
            if !methods.insert((signature.name.to_owned(),signature.descriptor.to_owned())){continue;}
            let Some(annotation)=class.annotations(&method.attributes).iter().find(|a|
                class.utf8(a.type_index).ok()==Some("Lorg/spongepowered/api/event/Listener;"))else{continue};
            let mut args=signature.arguments();
            let Some(event)=args.next().and_then(reference_type)else{continue};
            if args.next().is_some(){continue;}
            let mut order=3;
            for pair in &annotation.elements{
                if class.utf8(pair.name_index)?=="order"&&let AnnotationElement::Enum{const_name_index,..}=pair.value{
                    order=match class.utf8(const_name_index)?{"PRE"=>0,"FIRST"=>1,"EARLY"=>2,"LATE"=>4,"LAST"=>5,"POST"=>6,_=>3};
                }
            }
            let mut handlers=exec.field(container,event);
            if handlers==Value::Null{
                handlers=exec.list(Vec::new())?;
                exec.put(container,event,handlers)?;
            }
            let handler=exec.new_object("org/spongepowered/api/event/Listener")?;
            let name=exec.string(signature.name)?;
            let desc=exec.string(signature.descriptor)?;
            exec.put(handler,"name",name)?;
            exec.put(handler,"descriptor",desc)?;
            exec.put(handler,"target",listener)?;
            exec.put(handler,"order",Value::Int(order))?;
            if event==PROVIDE&&let Some(service)=class.generic_signature(&method.attributes)
                .and_then(|s|s.split_once("<L")).and_then(|(_,s)|s.split_once(';')).map(|(s,_)|s){
                let ty=exec.vm.heap.class_object(exec.owner,service)?;
                exec.put(handler,"service",ty)?;
            }
            exec.virtual_call(handlers,"add","(Ljava/lang/Object;)Z",&[handler])?;
        }
        source=match &class.parent{
            Some(parent)=>exec.vm.classes.find(class.owner,parent)?,
            None=>None
        };
    }
    Ok(())
}

pub(super) fn fire(exec:&mut Execution<'_>,event:Value,local:bool)->Result<()>{
    let class=exec.vm.heap.class(event)?.to_owned();
    let mut types=vec![class.clone()];
    if !local&&let Some(source)=exec.vm.classes.find(exec.module(event),&class)?{
        types.extend(source.interfaces.iter().cloned());
    }
    let mut calls=Vec::new();
    for (owner,plugin) in exec.vm.plugins.iter().enumerate(){
        if local&&owner!=exec.owner{continue;}
        if !local&&(!plugin.enabled||plugin.info.platform!=exec.vm.plugins[exec.owner].info.platform){continue;}
        for ty in &types{
            let handlers=exec.field(plugin.context,ty);
            if handlers==Value::Null{continue;}
            for &handler in exec.vm.heap.values(handlers)?.iter(){
                let service=exec.field(handler,"service");
                if service!=Value::Null&&service!=exec.field(event,"service"){continue;}
                calls.push((exec.field(handler,"order").int()?,owner,handler));
            }
        }
    }
    calls.sort_by_key(|&(order,_,_)|order);
    for (_,owner,handler) in calls{
        let target=exec.field(handler,"target");
        let name=exec.text(exec.field(handler,"name"))?.to_owned();
        let desc=exec.text(exec.field(handler,"descriptor"))?.to_owned();
        exec.as_plugin(owner,|exec|exec.virtual_call(target,&name,&desc,&[event]))?;
    }
    Ok(())
}

pub(crate) fn lifecycle(exec:&mut Execution<'_>,enabled:bool)->Result<()>{
    let plugin=&exec.vm.plugins[exec.owner];
    let legacy=plugin.info.metadata["sponge-legacy"]==true;
    let container=plugin.context;
    let events:&[&str]=match (legacy,enabled){
        (true,true)=>&[
            "org/spongepowered/api/event/game/state/GameConstructionEvent",
            "org/spongepowered/api/event/game/state/GamePreInitializationEvent",
            "org/spongepowered/api/event/game/state/GameInitializationEvent",
            "org/spongepowered/api/event/game/state/GamePostInitializationEvent",
            "org/spongepowered/api/event/game/state/GameLoadCompleteEvent",
            "org/spongepowered/api/event/game/state/GameAboutToStartServerEvent",
            LEGACY_START,"org/spongepowered/api/event/game/state/GameStartedServerEvent"
        ],
        (true,false)=>&[LEGACY_STOP,"org/spongepowered/api/event/game/state/GameStoppedServerEvent","org/spongepowered/api/event/game/state/GameStoppedEvent"],
        (false,true)=>&[CONSTRUCT,PROVIDE,STARTING,REGISTER,STARTED],(false,false)=>&[STOPPING,"org/spongepowered/api/event/lifecycle/StoppedEngineEvent"]
    };
    for &class in events{
        if class==PROVIDE{
            let handlers=exec.field(container,PROVIDE);
            if handlers==Value::Null{continue;}
            let mut seen=Vec::new();
            for handler in exec.iterable_items(handlers)?{
                let service=exec.field(handler,"service");
                if service==Value::Null||seen.contains(&service){continue;}
                seen.push(service);
                let event=exec.new_object(PROVIDE)?;
                exec.put(event,"plugin",container)?;
                exec.put(event,"service",service)?;
                fire(exec,event,true)?;
                let supplier=exec.field(event,"supplier");
                if supplier!=Value::Null{
                    let value=exec.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?;
                    let name=exec.text(service)?.to_owned();
                    if !exec.is_instance(value,&name)?{return Err(Fault::invalid("invalid Sponge service implementation"));}
                    exec.put(container,&format!("service.{name}"),value)?;
                }
            }
            continue;
        }
        let event=exec.new_object(class)?;
        exec.put(event,"plugin",container)?;
        fire(exec,event,true)?;
    }
    Ok(())
}
