use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::Sender;

const MANAGER:&str="org/spongepowered/api/command/CommandManager";
const MAPPING:&str="org/spongepowered/api/command/CommandMapping";
const COMMAND:&str="org/spongepowered/api/command/Command";
const BUILDER:&str="org/spongepowered/api/command/Command$Builder";
const PARAMETERIZED:&str="org/spongepowered/api/command/Command$Parameterized";
const PARAMETER:&str="org/spongepowered/api/command/parameter/Parameter";
const PARAM_BUILDER:&str="org/spongepowered/api/command/parameter/Parameter$Value$Builder";
const PARAM:&str="org/spongepowered/api/command/parameter/Parameter$Value";
const CONTEXT:&str="org/spongepowered/api/command/parameter/CommandContext";
const CAUSE:&str="org/spongepowered/api/command/CommandCause";
const READER:&str="org/spongepowered/api/command/parameter/ArgumentReader$Mutable";
const SOURCE:&str="org/spongepowered/api/command/CommandSource";
const RESULT:&str="org/spongepowered/api/command/CommandResult";
const RESULT_BUILDER:&str="org/spongepowered/api/command/CommandResult$Builder";

pub(crate) fn run(exec:&mut Execution<'_>,command:Value,from:Sender,rest:&str)->Result<()>{
    let sender=exec.sender(from)?;
    if exec.vm.plugins[exec.owner].info.metadata["sponge-legacy"]==true{
        let source=exec.new_object(SOURCE)?;
        exec.put(source,"sender",sender)?;
        let arguments=exec.string(rest)?;
        exec.virtual_call(command,"process","(Lorg/spongepowered/api/command/CommandSource;Ljava/lang/String;)Lorg/spongepowered/api/command/CommandResult;",&[source,arguments])?;
    }else if exec.vm.heap.class(command)?==PARAMETERIZED{
        let context=exec.new_object(CONTEXT)?;
        exec.put(context,"sender",sender)?;
        let params=exec.field(command,"parameters");
        if params!=Value::Null{
            let mut words=rest.split_whitespace();
            for parameter in exec.iterable_items(params)?{
                let word=words.next().ok_or_else(||Fault::invalid("missing command argument"))?;
                let value=exec.string(word)?;
                let key=exec.text(exec.field(parameter,"key"))?.to_owned();
                exec.put(context,&format!("parameter.{key}"),value)?;
            }
        }
        exec.virtual_call(exec.field(command,"executor"),"execute","(Lorg/spongepowered/api/command/parameter/CommandContext;)Lorg/spongepowered/api/command/CommandResult;",&[context])?;
    }else{
        let cause=exec.new_object(CAUSE)?;
        exec.put(cause,"sender",sender)?;
        let reader=exec.new_object(READER)?;
        let arguments=exec.string(rest)?;
        exec.put(reader,"remaining",arguments)?;
        if exec.override_call(command,"canExecute","(Lorg/spongepowered/api/command/CommandCause;)Z",&[cause])?.is_none_or(Value::truth){
            exec.virtual_call(command,"process","(Lorg/spongepowered/api/command/CommandCause;Lorg/spongepowered/api/command/parameter/ArgumentReader$Mutable;)Lorg/spongepowered/api/command/CommandResult;",&[cause,reader])?;
        }
    }
    Ok(())
}

pub(super) fn dispatch(exec:&mut Execution<'_>,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
    let first=||arg(args,0);
    let value=match (m.class,m.name){
        (super::lifecycle::REGISTER|MANAGER,"register")=>{
            let legacy=m.class==MANAGER;
            let owner=&exec.vm.plugins[exec.owner];
            if first()?!=if legacy{owner.instance}else{owner.context}{return Err(Fault::invalid("foreign Sponge command"));}
            let command=arg(args,1)?;
            let mut names=if legacy{Vec::new()}else{vec![arg(args,2)?]};
            names.extend(exec.iterable_items(arg(args,if legacy{2}else{3})?)?);
            let mapping=exec.bind_sponge(command,&names)?;
            if legacy{exec.boxed("java/util/Optional",mapping)?}else{
                let result=exec.new_object("org/spongepowered/api/event/lifecycle/RegisterCommandEvent$Result")?;
                exec.put(result,"mapping",mapping)?;
                result
            }
        }
        ("org/spongepowered/api/event/lifecycle/RegisterCommandEvent$Result","mapping")=>exec.field(this,"mapping"),
        (MAPPING,"getPrimaryAlias")=>exec.field(this,"commandName"),
        (COMMAND,"builder")=>exec.new_object(BUILDER)?,
        (PARAMETER,"string")=>exec.new_object(PARAM_BUILDER)?,
        (RESULT,"builder")=>exec.new_object(RESULT_BUILDER)?,
        (BUILDER,"permission"|"executor")|(PARAM_BUILDER,"key")|(RESULT_BUILDER,"result")=>{
            exec.put(this,m.name,first()?)?;
            this
        }
        (BUILDER,"addParameter")=>{
            let mut params=exec.field(this,"parameters");
            if params==Value::Null{params=exec.list(Vec::new())?;exec.put(this,"parameters",params)?;}
            exec.virtual_call(params,"add","(Ljava/lang/Object;)Z",&[first()?])?;
            this
        }
        (BUILDER,"build")=>exec.copy_object(this,PARAMETERIZED)?,
        (PARAM_BUILDER,"build")=>exec.copy_object(this,PARAM)?,
        (RESULT_BUILDER,"build")=>exec.copy_object(this,RESULT)?,
        (RESULT,"success"|"empty")=>{
            let result=exec.new_object(RESULT)?;
            exec.put(result,"result",(m.name=="success").into())?;
            result
        }
        (RESULT,"result")=>exec.field(this,"result"),
        (READER,"remaining")=>exec.field(this,"remaining"),
        (CONTEXT,"requireOne")=>exec.field(this,&format!("parameter.{}",exec.text(exec.field(first()?,"key"))?)),
        (SOURCE|CAUSE|CONTEXT,"hasPermission"|"sendMessage"|"getName"|"audience")=>{
            let sender=exec.field(this,"sender");
            if m.name=="audience"{sender}else{exec.virtual_call(sender,m.name,m.descriptor,args)?}
        }
        _=>return Ok(None)
    };
    Ok(Some(value))
}
