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

const IMMUTABLE:&str="org/spongepowered/api/command/parameter/ArgumentReader$Immutable";
const COMPLETION:&str="org/spongepowered/api/command/CommandCompletion";

fn source(exec:&mut Execution<'_>,from:Sender,ty:&str)->Result<Value>{
    let object=exec.new_object(ty)?;
    let sender=exec.sender(from)?;
    exec.put(object,"sender",sender)?;
    Ok(object)
}

fn reader(exec:&mut Execution<'_>,rest:&str)->Result<Value>{
    let reader=exec.new_object(READER)?;
    let arguments=exec.string(rest)?;
    exec.put(reader,"input",arguments)?;
    Ok(reader)
}

fn legacy(exec:&Execution<'_>)->bool{
    exec.vm.plugins[exec.owner].info.metadata["sponge-legacy"]==true
}

pub(crate) fn allowed(exec:&mut Execution<'_>,command:Value,from:Sender)->Result<bool>{
    if exec.vm.heap.class(command)?==PARAMETERIZED{return Ok(true);}
    let (ty,name,desc)=if legacy(exec){(SOURCE,"testPermission","(Lorg/spongepowered/api/command/CommandSource;)Z")}
        else{(CAUSE,"canExecute","(Lorg/spongepowered/api/command/CommandCause;)Z")};
    let source=source(exec,from,ty)?;
    Ok(exec.override_call(command,name,desc,&[source])?.is_none_or(Value::truth))
}

pub(crate) fn suggest(exec:&mut Execution<'_>,command:Value,from:Sender,rest:&str)->Result<Value>{
    if exec.vm.heap.class(command)?==PARAMETERIZED{return exec.list(Vec::new());}
    let values=if legacy(exec){
        let source=source(exec,from,SOURCE)?;
        let input=exec.string(rest)?;
        exec.override_call(command,"getSuggestions","(Lorg/spongepowered/api/command/CommandSource;Ljava/lang/String;Lorg/spongepowered/api/world/Location;)Ljava/util/List;",&[source,input,Value::Null])?
    }else{
        let cause=source(exec,from,CAUSE)?;
        let reader=reader(exec,rest)?;
        exec.override_call(command,"complete","(Lorg/spongepowered/api/command/CommandCause;Lorg/spongepowered/api/command/parameter/ArgumentReader$Mutable;)Ljava/util/List;",&[cause,reader])?
    };
    let Some(values)=values else{return exec.list(Vec::new())};
    let items=exec.iterable_items(values)?.into_iter().map(|v|{
        if exec.vm.heap.class(v)?==COMPLETION{Ok(exec.field(v,"completion"))}else{Ok(v)}
    }).collect::<Result<_>>()?;
    exec.list(items)
}

fn parameters(exec:&mut Execution<'_>,context:Value,command:Value,rest:&str)->Result<()>{
    let params=exec.field(command,"parameters");
    let mut reader=calcite_brigadier::StringReader::new(rest);
    let error=|_:calcite_brigadier::SyntaxError<calcite_brigadier::BuiltIn>|Fault::new("org/spongepowered/api/command/exception/CommandException","invalid argument");
    if params!=Value::Null{
        for parameter in exec.iterable_items(params)?{
            reader.skip_whitespace();
            let key=exec.text(exec.field(parameter,"key"))?.to_owned();
            if !reader.can_read(){
                if exec.field(parameter,"optional").truth(){continue;}
                return Err(Fault::invalid(format!("missing command argument {key}")));
            }
            let value=match exec.text(exec.field(parameter,"kind"))?{
                "integerNumber"=>exec.boxed("java/lang/Integer",Value::Int(reader.read_int().map_err(error)?))?,
                "longNumber"=>exec.boxed("java/lang/Long",Value::Long(reader.read_long().map_err(error)?))?,
                "doubleNumber"=>exec.boxed("java/lang/Double",Value::Double(reader.read_double().map_err(error)?))?,
                "bool"=>exec.boxed("java/lang/Boolean",reader.read_boolean().map_err(error)?.into())?,
                "remainingJoinedStrings"=>{
                    let remaining=exec.string(reader.remaining())?;
                    reader.set_cursor(rest.len());
                    remaining
                }
                _=>exec.string(reader.read_string().map_err(error)?)?
            };
            if reader.can_read()&&!reader.remaining().starts_with(char::is_whitespace){return Err(Fault::invalid("invalid argument separator"));}
            exec.put(context,&format!("parameter.{key}"),value)?;
        }
    }
    reader.skip_whitespace();
    if reader.can_read(){return Err(Fault::invalid("unexpected command argument"));}
    Ok(())
}

pub(crate) fn run(exec:&mut Execution<'_>,command:Value,from:Sender,rest:&str)->Result<()>{
    if legacy(exec){
        let source=source(exec,from,SOURCE)?;
        let arguments=exec.string(rest)?;
        exec.virtual_call(command,"process","(Lorg/spongepowered/api/command/CommandSource;Ljava/lang/String;)Lorg/spongepowered/api/command/CommandResult;",&[source,arguments])?;
    }else if exec.vm.heap.class(command)?==PARAMETERIZED{
        let context=source(exec,from,CONTEXT)?;
        parameters(exec,context,command,rest)?;
        exec.virtual_call(exec.field(command,"executor"),"execute","(Lorg/spongepowered/api/command/parameter/CommandContext;)Lorg/spongepowered/api/command/CommandResult;",&[context])?;
    }else{
        let cause=source(exec,from,CAUSE)?;
        let reader=reader(exec,rest)?;
        exec.virtual_call(command,"process","(Lorg/spongepowered/api/command/CommandCause;Lorg/spongepowered/api/command/parameter/ArgumentReader$Mutable;)Lorg/spongepowered/api/command/CommandResult;",&[cause,reader])?;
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
        (PARAMETER,"string"|"integerNumber"|"longNumber"|"doubleNumber"|"bool"|"remainingJoinedStrings")=>{
            let builder=exec.new_object(PARAM_BUILDER)?;
            let kind=exec.string(m.name)?;
            exec.put(builder,"kind",kind)?;
            builder
        }
        (PARAM_BUILDER,"optional")=>{exec.put(this,"optional",true.into())?;this}
        (COMPLETION,"of")=>{
            let completion=exec.new_object(COMPLETION)?;
            exec.put(completion,"completion",first()?)?;
            if let Some(&tooltip)=args.get(1){exec.put(completion,"tooltip",tooltip)?;}
            completion
        }
        (COMPLETION,"completion")=>exec.field(this,"completion"),
        (COMPLETION,"tooltip")=>exec.boxed("java/util/Optional",exec.field(this,"tooltip"))?,
        (MANAGER,"process")=>{
            let sender=exec.as_sender(exec.field(first()?,"sender")).ok_or_else(||Fault::invalid("invalid Sponge source"))?;
            let line=exec.text(arg(args,1)?)?.to_owned();
            let success=exec.sponge_command(sender,&line)?;
            let result=exec.new_object(RESULT)?;
            exec.put(result,"result",success.into())?;
            result
        }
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
        (READER,"immutable")=>exec.copy_object(this,IMMUTABLE)?,
        (READER|IMMUTABLE|"org/spongepowered/api/command/parameter/ArgumentReader","remaining"|"input"|"totalLength")=>{
            let input=exec.field(this,"input");
            if m.name=="totalLength"{Value::Int(exec.text(input)?.encode_utf16().count() as i32)}else{input}
        }
        (CONTEXT,"requireOne"|"one"|"all")=>{
            let value=exec.field(this,&format!("parameter.{}",exec.text(exec.field(first()?,"key"))?));
            match m.name{
                "one"=>exec.boxed("java/util/Optional",value)?,
                "all"=>exec.list(if value==Value::Null{vec![]}else{vec![value]})?,
                _ if value==Value::Null=>return Err(Fault::new("java/util/NoSuchElementException","missing command parameter")),
                _=>value
            }
        }
        (CAUSE|CONTEXT,"root"|"subject"|"first")=>{
            let sender=exec.field(this,"sender");
            let root=match exec.as_sender(sender).ok_or_else(Fault::null)?{
                Sender::Player(id)=>super::player(exec,id,false)?,
                source=>super::players::console(exec,source,false)?
            };
            if m.name=="first"{
                let class=exec.text(first()?)?.to_owned();
                let value=if exec.is_instance(root,&class)?{root}else{Value::Null};
                exec.boxed("java/util/Optional",value)?
            }else{root}
        }
        (SOURCE|CAUSE|CONTEXT,"hasPermission"|"sendMessage"|"getName"|"audience")=>{
            let sender=exec.field(this,"sender");
            if m.name=="audience"{sender}else{exec.virtual_call(sender,m.name,m.descriptor,args)?}
        }
        _=>return Ok(None)
    };
    Ok(Some(value))
}
