mod exceptions;
mod parser;
mod nodes;
mod dispatcher;
mod reader;
pub(super) mod registry;
mod suggestions;
pub(crate) mod selectors;
pub(crate) mod coordinates;

use super::{PLAYER, commands::PLUGIN_COMMAND};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};

pub(super) const COMMANDS: &str = "io/papermc/paper/command/brigadier/Commands";
pub(super) const PERMISSION_PREDICATE:&str="net/minecraft/server/permissions/PermissionProviderCheck";
const MESSAGE_SERIALIZER:&str="io/papermc/paper/command/brigadier/MessageComponentSerializer";
const PAPER_BRIGADIER:&str="io/papermc/paper/brigadier/PaperBrigadier";
const BASIC: &str = "io/papermc/paper/command/brigadier/BasicCommand";
pub(crate) const VANILLA_WRAPPER:&str="org/bukkit/craftbukkit/command/VanillaCommandWrapper";
pub(crate) const NATIVE_SOURCE:&str="net/minecraft/commands/CommandSourceStack";
const SOURCE: &str = "io/papermc/paper/command/brigadier/CommandSourceStack";
const LITERAL: &str = "com/mojang/brigadier/builder/LiteralArgumentBuilder";
const REQUIRED: &str = "com/mojang/brigadier/builder/RequiredArgumentBuilder";
const BUILDER: &str = "com/mojang/brigadier/builder/ArgumentBuilder";
pub(crate) const COMMAND: &str = "com/mojang/brigadier/tree/CommandNode";
pub(super) const LITERAL_NODE: &str = "com/mojang/brigadier/tree/LiteralCommandNode";
pub(super) const ARGUMENT_NODE: &str = "com/mojang/brigadier/tree/ArgumentCommandNode";
const CONTEXT: &str = "com/mojang/brigadier/context/CommandContext";
const RANGE: &str = "com/mojang/brigadier/context/StringRange";
const PARSED: &str = "com/mojang/brigadier/context/ParsedCommandNode";
pub(super) const SYNTAX: &str = "com/mojang/brigadier/exceptions/CommandSyntaxException";
pub(super) const EXCEPTIONS: &str = "com/mojang/brigadier/exceptions/BuiltInExceptionProvider";
const NAMESPACED_KEY:&str="io/calcite/brigadier/NamespacedKeyArgument";
const HEX_COLOR:&str="net/minecraft/commands/arguments/HexColorArgument";
const COLOR_ARGUMENT:&str="net/minecraft/commands/arguments/ColorArgument";
const IDENTIFIER_ARGUMENT:&str="net/minecraft/commands/arguments/IdentifierArgument";
pub(super) const BUILD_CONTEXT:&str="net/minecraft/commands/CommandBuildContext";
const RESOURCE_ARGUMENT:&str="io/calcite/brigadier/ResourceArgument";
const TIME_ARGUMENT:&str="io/calcite/brigadier/TimeArgument";
const NMS_COMMANDS:&str="net/minecraft/commands/Commands";
const PARSE_BOX:&str="net/minecraft/commands/ParseBox";
const PARSE_RESULT:&str="net/minecraft/commands/ParseBox$Result";
const PARSE_CONTEXT:&str="net/minecraft/commands/ParseContext";
const CONTEXT_CHAIN:&str="com/mojang/brigadier/context/ContextChain";
const EXECUTION:&str="net/minecraft/commands/execution/ExecutionContext";
const QUEUED:&str="net/minecraft/commands/execution/tasks/ExecuteCommand";
pub(super) const RESULT_CALLBACK:&str="net/minecraft/commands/CommandResultCallback";
const SINGLETON_ARGUMENTS:&[(&str,&str)]=&[
    ("net/minecraft/commands/arguments/ComponentArgument","textComponent"),
    ("net/minecraft/commands/arguments/item/ItemArgument","item"),
    ("net/minecraft/commands/arguments/blocks/BlockStateArgument","block"),
    ("net/minecraft/commands/arguments/CompoundTagArgument","compoundTag"),
    ("net/minecraft/commands/arguments/UuidArgument","uuid"),
    ("net/minecraft/commands/arguments/NbtPathArgument","nbtPath"),
];
const DIMENSION:&str="net/minecraft/commands/arguments/DimensionArgument";
const BLOCK_PREDICATE:&str="net/minecraft/commands/arguments/blocks/BlockPredicateArgument";
const ITEM_PREDICATE:&str="net/minecraft/commands/arguments/item/ItemPredicateArgument";
const SUGGESTION:&str="net/minecraft/commands/suggestions/ServerOnlyCustomSuggestion";
const ITEM_STACK:&str="io/calcite/brigadier/ItemStackArgument";
const BLOCK_STATE:&str="io/calcite/brigadier/BlockStateArgument";
const SIMPLE_EXCEPTION: &str = "com/mojang/brigadier/exceptions/SimpleCommandExceptionType";

const WORLD_ARGUMENT:&str="io/calcite/brigadier/WorldArgument";
const COMPONENT_ARGUMENT:&str="io/calcite/brigadier/ComponentArgument";
const KEYWORD_ARGUMENT:&str="io/calcite/brigadier/KeywordArgument";
const SIGNED_ARGUMENT:&str="io/calcite/brigadier/SignedMessageArgument";
const RANGE_ARGUMENT:&str="io/calcite/brigadier/RangeArgument";
const TYPED_KEY_ARGUMENT:&str="io/calcite/brigadier/TypedKeyArgument";
const SIGNED_RESOLVER:&str="io/papermc/paper/command/brigadier/argument/SignedMessageResolver";
const RANGE_PROVIDER:&str="io/papermc/paper/command/brigadier/argument/range/RangeProvider";
const DOUBLE_RANGE:&str="io/papermc/paper/command/brigadier/argument/range/DoubleRangeProvider";
const INTEGER_RANGE:&str="io/papermc/paper/command/brigadier/argument/range/IntegerRangeProvider";
const PAPER_ARGUMENTS:&[(&str,&str)]=&[
    ("key",NAMESPACED_KEY),
    ("namespacedKey",NAMESPACED_KEY),
    ("itemStack",ITEM_STACK),
    ("blockState",BLOCK_STATE),
    ("namedColor",COLOR_ARGUMENT),
    ("world",WORLD_ARGUMENT),
    ("component",COMPONENT_ARGUMENT),
    ("signedMessage",SIGNED_ARGUMENT),
    ("doubleRange",RANGE_ARGUMENT),
    ("integerRange",RANGE_ARGUMENT),
    ("gameMode",KEYWORD_ARGUMENT),
    ("heightMap",KEYWORD_ARGUMENT),
    ("templateMirror",KEYWORD_ARGUMENT),
    ("templateRotation",KEYWORD_ARGUMENT),
    ("entityAnchor",KEYWORD_ARGUMENT),
];
const KEYWORDS:&[(&str,&str,&[(&str,&str)])]=&[
    ("gameMode","org/bukkit/GameMode",&[("survival","SURVIVAL"),("creative","CREATIVE"),("adventure","ADVENTURE"),("spectator","SPECTATOR")]),
    ("heightMap","org/bukkit/HeightMap",&[("world_surface","WORLD_SURFACE"),("motion_blocking","MOTION_BLOCKING"),("motion_blocking_no_leaves","MOTION_BLOCKING_NO_LEAVES"),("ocean_floor","OCEAN_FLOOR")]),
    ("templateMirror","org/bukkit/block/structure/Mirror",&[("none","NONE"),("front_back","FRONT_BACK"),("left_right","LEFT_RIGHT")]),
    ("templateRotation","org/bukkit/block/structure/StructureRotation",&[("none","NONE"),("clockwise_90","CLOCKWISE_90"),("180","CLOCKWISE_180"),("counterclockwise_90","COUNTERCLOCKWISE_90")]),
    ("entityAnchor","io/papermc/paper/entity/LookAnchor",&[("feet","FEET"),("eyes","EYES")]),
];

fn paper_argument(name:&str)->Option<&'static str>{
    PAPER_ARGUMENTS.iter().find(|&&(factory,_)|factory==name).map(|&(_,class)|class)
}

const CUSTOM_ARGUMENT:&str="io/papermc/paper/command/brigadier/argument/CustomArgumentType";
const CONVERTED_ARGUMENT:&str="io/papermc/paper/command/brigadier/argument/CustomArgumentType$Converted";

fn block_state_length(input:&str)->(usize,usize){
    let mut state=input.find(|c:char|!(c.is_ascii_alphanumeric()||"_:/.-".contains(c))).unwrap_or(input.len());
    if input[state..].starts_with('['){
        state=input[state..].find(']').map_or(input.len(),|end|state+end+1);
    }
    let mut end=state;
    if input[end..].starts_with('{'){
        let mut depth=0;
        let mut quote=None;
        let mut escaped=false;
        for (index,c) in input[end..].char_indices(){
            match (quote,c){
                (Some(_),'\\') if !escaped=>{escaped=true;continue}
                (Some(open),c) if c==open&&!escaped=>quote=None,
                (None,'"'|'\'')=>quote=Some(c),
                (None,'{')=>depth+=1,
                (None,'}')=>{
                    depth-=1;
                    if depth==0{end+=index+1;break}
                }
                _=>{}
            }
            escaped=false;
        }
        if depth!=0{end=input.len();}
    }
    (state,end)
}

pub(super) fn native(class: &str) -> bool {
    class==registry::INFOS||exceptions::native(class)||coordinates::native(class)||selectors::native(class)||matches!(class, MESSAGE_SERIALIZER | PAPER_BRIGADIER | CUSTOM_ARGUMENT | CONVERTED_ARGUMENT | NAMESPACED_KEY | RESOURCE_ARGUMENT | TIME_ARGUMENT | ITEM_STACK | BLOCK_STATE | COLOR_ARGUMENT
        | WORLD_ARGUMENT | COMPONENT_ARGUMENT | KEYWORD_ARGUMENT | SIGNED_ARGUMENT | RANGE_ARGUMENT | TYPED_KEY_ARGUMENT | SIGNED_RESOLVER | DOUBLE_RANGE | INTEGER_RANGE | VANILLA_WRAPPER|NATIVE_SOURCE| COMMANDS | BASIC | SOURCE | LITERAL | REQUIRED | BUILDER | COMMAND | LITERAL_NODE
        | ARGUMENT_NODE | CONTEXT | RANGE | PARSED | SYNTAX | EXCEPTIONS | SIMPLE_EXCEPTION | PARSE_BOX | PARSE_RESULT | PARSE_CONTEXT | CONTEXT_CHAIN
        | dispatcher::DISPATCHER | dispatcher::ROOT_NODE | dispatcher::MIRROR_ROOT | dispatcher::RESULTS | reader::READER
        | suggestions::BUILDER | suggestions::RESULT | suggestions::ENTRY
        | "com/mojang/brigadier/Command" | "com/mojang/brigadier/Message"
        | "com/mojang/brigadier/suggestion/SuggestionProvider")
        || matches!(class.strip_prefix("com/mojang/brigadier/arguments/"),
            Some("ArgumentType" | "BoolArgumentType" | "DoubleArgumentType" | "FloatArgumentType"
                | "StringArgumentType" | "LongArgumentType" | "IntegerArgumentType"))
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    if name==PERMISSION_PREDICATE&&target=="java/util/function/Predicate"{return true;}
    if exceptions::assignable(name,target)||coordinates::assignable(name,target)||selectors::assignable(name,target){return true;}
    match target {
        "com/mojang/brigadier/Message"=>name==super::inventory::NATIVE_COMPONENT,
        "net/kyori/adventure/text/serializer/ComponentSerializer"=>name==MESSAGE_SERIALIZER,
        BUILDER => matches!(name, LITERAL | REQUIRED),
        SOURCE=>name==NATIVE_SOURCE,
        COMMAND => matches!(name, LITERAL_NODE | ARGUMENT_NODE | dispatcher::ROOT_NODE | dispatcher::MIRROR_ROOT),
        dispatcher::ROOT_NODE => name == dispatcher::MIRROR_ROOT,
        CUSTOM_ARGUMENT=>name==CONVERTED_ARGUMENT,
        RANGE_PROVIDER=>matches!(name,DOUBLE_RANGE|INTEGER_RANGE),
        "com/mojang/brigadier/arguments/ArgumentType" =>matches!(name,CUSTOM_ARGUMENT|CONVERTED_ARGUMENT|NAMESPACED_KEY|RESOURCE_ARGUMENT|TIME_ARGUMENT|IDENTIFIER_ARGUMENT|ITEM_STACK|BLOCK_STATE|HEX_COLOR|COLOR_ARGUMENT|DIMENSION|BLOCK_PREDICATE|ITEM_PREDICATE
            |WORLD_ARGUMENT|COMPONENT_ARGUMENT|KEYWORD_ARGUMENT|SIGNED_ARGUMENT|RANGE_ARGUMENT|TYPED_KEY_ARGUMENT)||name.starts_with("com/mojang/brigadier/arguments/")||SINGLETON_ARGUMENTS.iter().any(|&(class,_)|class==name),
        _ => false,
    }
}

impl Execution<'_> {
    fn range_bound(&mut self,text:&str,integer:bool)->Result<(Value,Option<f64>)>{
        if text.is_empty(){return Ok((Value::Null,None));}
        if integer{
            let value=text.parse::<i32>().map_err(|_|Fault::new(SYNTAX,"parsing.int.invalid"))?;
            Ok((self.boxed("java/lang/Integer",Value::Int(value))?,Some(f64::from(value))))
        }else{
            let value=text.parse::<f64>().map_err(|_|Fault::new(SYNTAX,"parsing.double.invalid"))?;
            Ok((self.boxed("java/lang/Double",Value::Double(value))?,Some(value)))
        }
    }

    fn command_argument(&self, context: Value, key: Value) -> Result<Value> {
        let name = self.text(key)?;
        let value = self.field(context, &format!("arg.{name}"));
        if value == Value::Null { return Err(Fault::new("java/lang/IllegalArgumentException", name)); }
        Ok(value)
    }

    pub(super) fn command_source(&mut self, sender: Value) -> Result<Value> {
        if self.vm.plugins[self.owner].info.platform==crate::Platform::Velocity{
            let actor=self.as_sender(sender).ok_or_else(Fault::null)?;
            return self.proxy_sender(actor,true);
        }
        let source = self.new_object(NATIVE_SOURCE)?;
        self.put(source, "sender", sender)?;
        let executor = if self.vm.heap.class(sender)? == super::commands::PROXIED { self.field(sender, "callee") } else { sender };
        if self.is_entity_class(self.vm.heap.class(executor)?) { self.put(source,"executor",executor)?; }
        Ok(source)
    }

    fn register_paper_command(&mut self, m: Member<'_>, args: &[Value]) -> Result<Value> {
        use Value::Null;
        let mut tree = Null;
        let mut executor = Null;
        let mut aliases = Vec::new();
        let mut label = Null;
        let mut description = Null;
        for (desc, &v) in m.arguments().zip(args) {
            match reference_type(desc) {
                Some("java/util/Set") if m.name=="registerWithFlags"=>{
                    for flag in self.vm.heap.values(v)?.as_ref(){
                        if self.text(*flag)?!="FLATTEN_ALIASES"{return Err(Fault::invalid("unsupported command registration flag"));}
                    }
                }
                Some(LITERAL_NODE) => { tree = v; label = self.field(tree, "name"); }
                Some("java/lang/String") if label == Null => label = v,
                Some("java/lang/String") => description = v,
                Some("java/util/Collection" | "java/util/List" | "java/util/Set") if v != Null => {
                    aliases = self.iterable_items(v)?.iter().map(|&alias| self.text(alias).map(str::to_owned)).collect::<Result<Vec<_>>>()?;
                }
                Some(BASIC) => executor = v,
                _ => (),
            }
        }
        if label == Null || tree == Null && executor == Null { return Err(Fault::missing(&m)); }
        let name = self.text(label)?.to_owned();
        if name.is_empty() || name.contains(char::is_whitespace) { return Err(Fault::new("java/lang/IllegalArgumentException", "invalid command name")); }
        let object = self.allocate(PLUGIN_COMMAND, Data::Text(name.clone()))?;
        self.put(object,"tree",tree)?;
        self.put(object,"reloadable",(self.vm.bindings.registrar==Some(self.owner)).into())?;
        self.put(object,"basic",executor)?;
        self.put(object,"plugin",self.vm.plugins[self.owner].instance)?;
        self.put(object,"description",description)?;
        let mut names = aliases.iter().map(|s| self.string(s)).collect::<Result<Vec<_>>>()?;
        let list = self.list(names.clone())?;
        self.put(object,"aliases",list)?;
        self.bind(object, &name, &aliases)?;
        if m.result() == "V" { return Ok(Null); }
        names.push(label);
        let namespace = super::commands::command_namespace(&self.vm.plugins[self.owner].info.name);
        for alias in std::iter::once(&name).chain(aliases.iter()) {
            names.push(self.string(format!("{namespace}:{alias}"))?);
        }
        self.set(names)
    }

    pub(super) fn run_paper_command(&mut self, object: Value, label: &str, sender: Value, line: &str) -> Result<bool> {
        let tree = self.field(object,"tree");
        if tree != Value::Null {
            match self.run_tree(tree,label,sender,line) {
                Err(e) if e.class == SYNTAX => {
                    let actor = self.as_sender(sender).ok_or_else(Fault::null)?;
                    self.server_mut()?.send(actor, &e.message);
                }
                Err(e) => return Err(e),
                _ => (),
            }
            return Ok(true);
        }
        let basic = self.field(object,"basic");
        if basic == Value::Null { return Ok(false); }
        let allowed = self.basic_permission(basic, sender)?;
        if allowed {
            let source = self.command_source(sender)?;
            let args = self.strings_array(line.split_whitespace().skip(1))?;
            self.virtual_call(basic, "execute", "(Lio/papermc/paper/command/brigadier/CommandSourceStack;[Ljava/lang/String;)V", &[source,args])?;
        } else {
            let actor = self.as_sender(sender).ok_or_else(Fault::null)?;
            self.server_mut()?.send(actor,"You do not have permission to use this command.");
        }
        Ok(true)
    }

    fn run_queued_command(&mut self,entry:Value)->Result<()>{
        let callback=self.field(entry,"callback");
        let outcome=match self.execute_parsed(self.field(self.field(entry,"chain"),"parsed")){
            Ok(result)=>(true,result.int().unwrap_or(1)),
            Err(e) if e.class==SYNTAX=>{
                let sender=self.field(self.field(entry,"source"),"sender");
                let actor=self.as_sender(sender).ok_or_else(Fault::null)?;
                self.server_mut()?.send(actor,&e.message);
                (false,0)
            }
            Err(e)=>return Err(e),
        };
        if callback!=Value::Null&&callback!=self.named(RESULT_CALLBACK,"EMPTY")?{
            self.virtual_call(callback,"onResult","(ZI)V",&[outcome.0.into(),Value::Int(outcome.1)])?;
        }
        Ok(())
    }

    pub(super) fn basic_permission(&mut self, basic: Value, sender: Value) -> Result<bool> {
        if let Some(allowed) = self.override_call(basic,"canUse","(Lorg/bukkit/command/CommandSender;)Z",&[sender])? {
            return Ok(allowed.truth());
        }
        let Some(node) = self.override_call(basic,"permission","()Ljava/lang/String;",&[])? else { return Ok(true) };
        let actor = self.as_sender(sender).ok_or_else(Fault::null)?;
        Ok(node == Value::Null || self.allowed(actor,&self.text(node)?.to_owned())?)
    }

    fn command_builder(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args,0);
        let result = match m.name {
            "literal" | "argument" => {
                let ty = if m.name == "literal" { LITERAL } else { REQUIRED };
                let builder = self.allocate(ty, Data::Values(Vec::new()))?;
                self.put(builder, "name", first()?)?;
                if ty == REQUIRED { self.put(builder,"parser",arg(args,1)?)?; }
                builder
            }
            "requires" | "executes" | "suggests" | "redirect" if args.len() == 1 => {
                self.put(this, m.name, first()?)?;
                this
            }
            "redirect" | "fork" | "forward" if args.len() >= 2 => {
                self.put(this,"redirect",first()?)?;
                self.put(this,"modifier",arg(args,1)?)?;
                let fork=m.name=="fork"||m.name=="forward"&&arg(args,2)?.truth();
                self.put(this,"fork",fork.into())?;
                this
            }
            "then" | "addChild" => {
                self.add_child(this,first()?)?;
                if m.result() == "V" { Null } else { this }
            }
            "build" => self.build_node(this)?,
            "createBuilder" => self.builder_from_node(this)?,
            "getName" | "getLiteral" => self.field(this,"name"),
            "getCommand" => self.field(this,"executes"),
            "getRequirement" => self.node_requirement(this)?,
            "getRedirect" => self.field(this,"redirect"),
            "getRedirectModifier" => self.field(this,"modifier"),
            "isFork" => self.field(this,"fork").truth().into(),
            "getCustomSuggestions"|"getSuggestionsProvider"=>self.field(this,"suggests"),
            "getType" => self.field(this,"parser"),
            "getChildren" | "getArguments" => self.list(self.child_nodes(this)?)?,
            "removeCommand"=>{
                let name=first()?;
                if self.field(this,"liveRoot").truth(){
                    let key=self.text(name)?.to_ascii_lowercase();
                    if self.vm.bindings.commands.remove(&key).is_some(){self.refresh_commands();}
                }
                for group in ["children","literals","arguments"]{
                    let map=if group=="children"{self.node_map(this,group)?}else{self.field(this,group)};
                    if map!=Null{self.virtual_call(map,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[name])?;}
                }
                Null
            }
            "getChild" => {
                let name = first()?;
                self.named_child(this,name)?.unwrap_or_default()
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn brigadier(&mut self,m: Member<'_>,this: Value,args: &[Value],plugin: bool) -> Result<Option<Value>> {
        use Value::{Int,Null};
        let first = || arg(args,0);
        let result = match (m.class,m.name) {
            (class,_) if exceptions::native(class)||matches!(class,SYNTAX|SIMPLE_EXCEPTION)=>return self.brigadier_exception(m,this,args),
            ("net/minecraft/commands/arguments/SerializableArgument","toBrigadier") if self.is_instance(this,"com/mojang/brigadier/arguments/ArgumentType")?=>this,
            (super::MINECRAFT_SERVER|super::DEDICATED_SERVER,"getCommands")=>self.named(NMS_COMMANDS,"server")?,
            (class,name) if matches!(m.descriptor.split_once(')').map(|(params,_)|params),Some("("|"(Lnet/minecraft/commands/CommandBuildContext;"))
                &&SINGLETON_ARGUMENTS.contains(&(class,name))=>self.named(class,"INSTANCE")?,
            (class,"<init>") if m.descriptor=="()V"&&(class==IDENTIFIER_ARGUMENT||SINGLETON_ARGUMENTS.iter().any(|&(singleton,_)|singleton==class))=>Null,
            (BUILD_CONTEXT,"simple")=>self.named(BUILD_CONTEXT,"server")?,
            ("net/minecraft/commands/Commands","hasPermission")=>self.boxed(PERMISSION_PREDICATE,self.field(first()?,"value"))?,
            (PERMISSION_PREDICATE,"<init>")=>{
                let level=self.field(first()?,"value");
                self.put(this,"value",if level==Null{Int(0)}else{level})?;
                Null
            }
            (PERMISSION_PREDICATE,"test") if self.field(this,"value").int()?<=0=>true.into(),
            (PERMISSION_PREDICATE,"test")=>{
                let sender=self.as_sender(self.field(first()?,"sender")).ok_or_else(Fault::null)?;
                let level=match sender{
                    crate::Sender::Player(id)=>self.server()?.op_level(id),
                    _=>4,
                };
                (i32::from(level)>=self.field(this,"value").int()?).into()
            }
            (MESSAGE_SERIALIZER,"message")=>self.named(MESSAGE_SERIALIZER,"message")?,
            (MESSAGE_SERIALIZER,"serialize")|(PAPER_BRIGADIER,"message")=>{
                let message=self.message(first()?)?;
                self.allocate(super::inventory::NATIVE_COMPONENT,Data::Rich(Box::new(message)))?
            }
            (MESSAGE_SERIALIZER,"deserialize")|(PAPER_BRIGADIER,"componentFromMessage")=>{
                let raw=first()?;
                let message=if self.vm.heap.class(raw)?==super::inventory::NATIVE_COMPONENT{self.message(raw)?}
                    else{
                        let text=self.virtual_call(raw,"getString","()Ljava/lang/String;",&[])?;
                        crate::Message::literal(self.text(text)?)
                    };
                self.component(message)?
            }
            (selectors::FACTORY,name) if paper_argument(name).is_some()=>{
                let argument=self.new_object(paper_argument(name).ok_or_else(||Fault::invalid("unknown argument type"))?)?;
                let kind=self.string(name)?;
                self.put(argument,"kind",kind)?;
                argument
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(WORLD_ARGUMENT)=>{
                let name=self.read_identifier(first()?)?;
                let lookup=self.string(&name)?;
                let world=self.find_world(lookup)?;
                if world==Null{return Err(Fault::new(SYNTAX,format!("argument.dimension.invalid {name}")));}
                world
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(COMPONENT_ARGUMENT)=>{
                let reader=first()?;
                let mut input=calcite_brigadier::StringReader::new(self.command_remaining(reader)?);
                let tag=calcite_snbt::parse::<calcite_snbt::Problem>(&mut input).map_err(|_|Fault::new(SYNTAX,"argument.component.invalid"))?;
                let length=input.cursor();
                self.advance_command_reader(reader,length)?;
                self.component(crate::Message::from_tag(&tag))?
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(KEYWORD_ARGUMENT)=>{
                let reader=first()?;
                let kind=self.text(self.field(this,"kind"))?;
                let &(_,class,names)=KEYWORDS.iter().find(|&&(name,..)|name==kind).ok_or_else(||Fault::invalid("unknown keyword argument"))?;
                let input=self.command_remaining(reader)?;
                let length=input.bytes().take_while(|c|c.is_ascii_alphanumeric()||*c==b'_').count();
                let token=&input[..length];
                let &(_,constant)=names.iter().find(|&&(name,_)|name==token).ok_or_else(||Fault::new(SYNTAX,format!("argument.enum.invalid {token}")))?;
                self.advance_command_reader(reader,length)?;
                self.enum_value(class,constant)?
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(SIGNED_ARGUMENT)=>{
                let reader=first()?;
                let length=self.command_remaining(reader)?.len();
                let text=self.advance_command_reader(reader,length)?;
                let content=self.string(&text)?;
                let resolver=self.new_object(SIGNED_RESOLVER)?;
                self.put(resolver,"content",content)?;
                resolver
            }
            (_,"content") if self.vm.heap.class(this).ok()==Some(SIGNED_RESOLVER)=>self.field(this,"content"),
            (_,"resolveSignedMessage") if self.vm.heap.class(this).ok()==Some(SIGNED_RESOLVER)=>{
                let sender=match self.as_sender(self.field(self.field(arg(args,1)?,"source"),"sender")){
                    Some(crate::Sender::Player(id))=>id,
                    _=>0,
                };
                let message=self.unsigned_message(sender,self.field(this,"content"))?;
                self.completed_future(message)?
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(RANGE_ARGUMENT)=>{
                let reader=first()?;
                let integer=self.text(self.field(this,"kind"))?=="integerRange";
                let input=self.command_remaining(reader)?;
                let length=input.bytes().take_while(|c|c.is_ascii_digit()||b".-".contains(c)).count();
                let token=input[..length].to_owned();
                let (low,high)=token.split_once("..").unwrap_or((&token,&token));
                if low.is_empty()&&high.is_empty(){return Err(Fault::new(SYNTAX,"argument.range.empty"));}
                let (lower,low)=self.range_bound(low,integer)?;
                let (upper,high)=self.range_bound(high,integer)?;
                if low.zip(high).is_some_and(|(low,high)|low>high){return Err(Fault::new(SYNTAX,"argument.range.swapped"));}
                self.advance_command_reader(reader,length)?;
                let range=self.new_object("com/google/common/collect/Range")?;
                self.put(range,"lower",lower)?;
                self.put(range,"lowerAfter",false.into())?;
                self.put(range,"upper",upper)?;
                self.put(range,"upperAfter",true.into())?;
                let provider=self.new_object(if integer{INTEGER_RANGE}else{DOUBLE_RANGE})?;
                self.put(provider,"range",range)?;
                provider
            }
            (_,"range") if matches!(self.vm.heap.class(this).ok(),Some(DOUBLE_RANGE|INTEGER_RANGE))=>self.field(this,"range"),
            ("net/minecraft/commands/Commands","literal"|"argument")=>return self.command_builder(m,this,args),
            (HEX_COLOR,"hexColor")=>self.new_object(HEX_COLOR)?,
            (selectors::FACTORY,"hexColor")=>{
                let argument=self.new_object(HEX_COLOR)?;
                self.put(argument,"adventure",true.into())?;
                argument
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(BLOCK_STATE)=>{
                let reader=first()?;
                let (state,length)=block_state_length(self.command_remaining(reader)?);
                let text=self.command_remaining(reader)?[..state].to_owned();
                let state=self.server()?.resolve_block(&text).ok_or_else(||Fault::new(SYNTAX,format!("argument.block.id.invalid {text}")))?;
                self.advance_command_reader(reader,length)?;
                let data=self.block_data(state)?;
                let snapshot=self.new_object(super::worlds::SNAPSHOT)?;
                self.put(snapshot,"snapshot",data)?;
                snapshot
            }
            (COLOR_ARGUMENT,"color")=>self.new_object(COLOR_ARGUMENT)?,
            (_,"parse") if self.vm.heap.class(this).ok()==Some(COLOR_ARGUMENT)=>{
                let reader=first()?;
                let input=self.command_remaining(reader)?;
                let token=calcite_brigadier::StringReader::new(input).read_unquoted_string().to_owned();
                let name=token.to_ascii_lowercase();
                if !crate::message::COLORS.contains(&name.as_str()){return Err(Fault::new(SYNTAX,"argument.color.invalid"));}
                self.advance_command_reader(reader,token.len())?;
                self.named(super::adventure::NAMED_COLOR,&name)?
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(HEX_COLOR)=>{
                let reader=first()?;
                let input=self.command_remaining(reader)?;
                let token=calcite_brigadier::StringReader::new(input).read_unquoted_string();
                let color=calcite_brigadier::arguments::hex_color(token)
                    .ok_or_else(||Fault::new(SYNTAX,"argument.hexcolor.invalid"))?;
                self.advance_command_reader(reader,token.len())?;
                if self.field(this,"adventure").truth(){
                    let color_class="net/kyori/adventure/text/format/TextColor";
                    self.invoke(Member::new(color_class,"color","(I)Lnet/kyori/adventure/text/format/TextColor;"),None,&[Value::Int(color)],true)?
                }else{self.boxed("java/lang/Integer",Value::Int(color))?}
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some("net/minecraft/commands/arguments/UuidArgument")=>{
                let reader=first()?;
                let end=self.command_remaining(reader)?.bytes().take_while(|c|c.is_ascii_hexdigit()||*c==b'-').count();
                let token=self.advance_command_reader(reader,end)?;
                if token.len()!=36{return Err(Fault::new(SYNTAX,"argument.uuid.invalid"));}
                let text=self.string(token)?;
                self.invoke(Member::new("java/util/UUID","fromString","(Ljava/lang/String;)Ljava/util/UUID;"),None,&[text],true)
                    .map_err(|_|Fault::new(SYNTAX,"argument.uuid.invalid"))?
            }
            (DIMENSION,"dimension")=>self.new_object(DIMENSION)?,
            (_,"parse") if matches!(self.vm.heap.class(this).ok(),Some(DIMENSION|NAMESPACED_KEY|IDENTIFIER_ARGUMENT))=>{
                let name=self.read_identifier(first()?)?;
                if self.vm.heap.class(this)?==NAMESPACED_KEY {
                    self.key(&name)?
                } else {
                    self.named(super::keys::IDENTIFIER,&name)?
                }
            }
            (IDENTIFIER_ARGUMENT,"id")=>self.new_object(IDENTIFIER_ARGUMENT)?,
            (selectors::FACTORY,"resource"|"resourceKey")=>{
                let argument=self.new_object(if m.name=="resource"{RESOURCE_ARGUMENT}else{TYPED_KEY_ARGUMENT})?;
                self.put(argument,"registryKey",first()?)?;
                argument
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(TYPED_KEY_ARGUMENT)=>{
                let name=self.read_identifier(first()?)?;
                let key=self.key_class(&name,super::registry::TYPED)?;
                self.put(key,"registryKey",self.field(this,"registryKey"))?;
                key
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(RESOURCE_ARGUMENT)=>{
                let name=self.read_identifier(first()?)?;
                let key=self.key(&name)?;
                let registry=self.field(self.field(this,"registryKey"),"registry");
                if registry==Null{return Err(Fault::new(SYNTAX,"argument.resource.invalid_type"));}
                let value=self.virtual_call(registry,"get","(Lorg/bukkit/NamespacedKey;)Lorg/bukkit/Keyed;",&[key])?;
                if value==Null{return Err(Fault::new(SYNTAX,format!("argument.resource.not_found {name}")));}
                value
            }
            (selectors::FACTORY,"time")=>{
                let argument=self.new_object(TIME_ARGUMENT)?;
                self.put(argument,"minimum",args.first().copied().unwrap_or(Value::Int(0)))?;
                argument
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(TIME_ARGUMENT)=>{
                let reader=first()?;
                let input=self.command_remaining(reader)?;
                let number=input.bytes().take_while(|c|c.is_ascii_digit()||b".-".contains(c)).count();
                let amount=input[..number].parse::<f32>().map_err(|_|Fault::new(SYNTAX,"parsing.float.expected"))?;
                let unit=input[number..].bytes().take_while(|c|c.is_ascii_alphanumeric()||b"_-.+".contains(c)).count();
                let multiplier=match &input[number..number+unit]{"d"=>24000.0,"s"=>20.0,"t"|""=>1.0,_=>return Err(Fault::new(SYNTAX,"argument.time.invalid_unit"))};
                let ticks=(amount*multiplier).round() as i32;
                if ticks<self.field(this,"minimum").int()?{return Err(Fault::new(SYNTAX,"argument.time.tick_count_too_low"));}
                self.advance_command_reader(reader,number+unit)?;
                self.boxed("java/lang/Integer",Value::Int(ticks))?
            }
            (DIMENSION,"getDimension")=>{
                let id = self.command_argument(first()?, arg(args, 1)?)?;
                let world=self.find_world(id)?;
                if world==Null{return Err(Fault::new(SYNTAX,"unknown dimension"));}
                self.native_level(self.level_index(world)?)?
            }
            (BLOCK_PREDICATE,"blockPredicate")|(ITEM_PREDICATE,"itemPredicate")=>self.new_object(m.class)?,
            (_,"parse") if matches!(self.vm.heap.class(this).ok(),Some(BLOCK_PREDICATE|ITEM_PREDICATE))=>{
                let reader=first()?;
                let input=self.command_remaining(reader)?;
                let block=self.vm.heap.class(this)?==BLOCK_PREDICATE;
                let length=self.server()?.parse_predicate(input,block).map_err(|e|Fault::new(SYNTAX,e))?;
                let token=input.get(..length).ok_or_else(||Fault::invalid("invalid parsed predicate"))?.to_owned();
                self.advance_command_reader(reader,length)?;
                self.allocate(if block{"net/minecraft/commands/arguments/blocks/BlockPredicateArgument$Result"}else{"net/minecraft/commands/arguments/item/ItemPredicateArgument$Result"},Data::Text(token))?
            }
            (SUGGESTION,"toBrigadier")|("net/minecraft/commands/suggestions/SuggestionProviders","serverOnly")=>{
                let provider=self.new_object("com/mojang/brigadier/suggestion/SuggestionProvider")?;
                self.put(provider,"generate",if m.name=="serverOnly"{first()?}else{this})?;
                provider
            }
            (_,"getSuggestions") if self.field(this,"generate")!=Null=>{
                let server=self.named(super::MINECRAFT_SERVER,"Calcite")?;
                self.virtual_call(self.field(this,"generate"),"generate","(Lnet/minecraft/server/MinecraftServer;Lcom/mojang/brigadier/context/CommandContext;Lcom/mojang/brigadier/suggestion/SuggestionsBuilder;)Ljava/util/concurrent/CompletableFuture;",&[server,first()?,arg(args,1)?])?
            }
            (_,"parse") if self.vm.heap.class(this).ok()==Some(ITEM_STACK)=>{
                let reader=first()?;
                let (item,consumed)=self.server()?.parse_item(self.command_remaining(reader)?).map_err(|e|Fault::new(SYNTAX,e))?;
                self.advance_command_reader(reader,consumed)?;
                self.item_value(item)?
            }
            (ty,_) if coordinates::native(ty)||coordinates::native(self.vm.heap.class(this).unwrap_or_default())||ty==selectors::FACTORY&&matches!(m.name,"blockPosition"|"finePosition"|"uuid"|"rotation")=>return self.coordinate_argument(m,this,args),
            (ty,_) if selectors::native(ty)||selectors::native(self.vm.heap.class(this).unwrap_or_default())=>return self.selector_argument(m,this,args),
            (dispatcher::DISPATCHER|dispatcher::RESULTS,_)=>return self.command_dispatcher(m,this,args),
            (LITERAL_NODE|ARGUMENT_NODE|COMMAND,"<init>")=>self.init_node(m,this,args)?,
            (LITERAL|REQUIRED|BUILDER,"<init>")=>self.init_builder(m,this,args)?,
            (dispatcher::MIRROR_ROOT,"getDispatcher")=>self.field(this,"dispatcher"),
            (dispatcher::ROOT_NODE,"<init>")=>{
                self.object_mut(this)?.data=Data::Values(Vec::new());
                Null
            }
            (reader::READER | "com/mojang/brigadier/ImmutableStringReader", _) => return self.command_reader(m,this,args),
            (ty, _) if ty.starts_with("com/mojang/brigadier/suggestion/") => return self.suggestion_api(m,this,args),
            (COMMANDS,"getDispatcher"|"register"|"registerWithFlags") if self.field(this,"invalid").truth()=>
                return Err(Fault::new("java/lang/IllegalStateException","command registration event has finished")),
            (COMMANDS,"restricted")=>first()?,
            (COMMANDS|NMS_COMMANDS,"getDispatcher")=>self.paper_dispatcher(this)?,
            (PARSE_CONTEXT,"of")=>{
                let context=self.new_object(PARSE_CONTEXT)?;
                self.put(context,"source",first()?)?;
                context
            }
            (PARSE_BOX,"parse")=>{
                let commands=match self.field(this,"commands"){Null=>self.named(NMS_COMMANDS,"server")?,commands=>commands};
                let dispatcher=self.paper_dispatcher(commands)?;
                let text=self.text(first()?)?.to_owned();
                let input=self.string(text.strip_prefix('/').unwrap_or(&text).to_owned())?;
                let source=self.field(arg(args,1)?,"source");
                let parsed=self.virtual_call(dispatcher,"parse","(Ljava/lang/String;Ljava/lang/Object;)Lcom/mojang/brigadier/ParseResults;",&[input,source])?;
                let result=self.new_object(PARSE_RESULT)?;
                self.put(result,"parseResults",parsed)?;
                result
            }
            (PARSE_RESULT,"parseResults")=>self.field(this,"parseResults"),
            (PARSE_RESULT,"unpack")=>{
                let chain=self.new_object(CONTEXT_CHAIN)?;
                self.put(chain,"parsed",self.field(this,"parseResults"))?;
                chain
            }
            (CONTEXT_CHAIN,"executeAll")=>self.execute_parsed(self.field(this,"parsed"))?,
            (NMS_COMMANDS,"executeCommandInContext")=>{
                let context=self.allocate(EXECUTION,Data::Values(Vec::new()))?;
                self.virtual_call(arg(args,1)?,"accept","(Ljava/lang/Object;)V",&[context])?;
                let queued=std::mem::take(self.vm.heap.values_mut(context)?);
                for entry in queued{self.run_queued_command(entry)?;}
                Null
            }
            (EXECUTION,"queueInitialCommandExecution")=>{
                let entry=self.new_object(QUEUED)?;
                for (key,index) in [("chain",2),("source",3),("callback",4)]{self.put(entry,key,arg(args,index)?)?;}
                self.vm.heap.values_mut(first()?)?.push(entry);
                Null
            }
            (CONTEXT_CHAIN,"getTopContext")=>self.field(self.field(this,"parsed"),"context"),
            (COMMANDS, "register"|"registerWithFlags") => self.register_paper_command(m,args)?,
            (_, "registerCommand") if plugin => self.register_paper_command(m,args)?,
            (COMMANDS | LITERAL | BUILDER | REQUIRED | COMMAND | ARGUMENT_NODE | LITERAL_NODE | dispatcher::ROOT_NODE | dispatcher::MIRROR_ROOT, _) =>
                return self.command_builder(m,this,args),
            (ty, "integer" | "longArg" | "floatArg" | "doubleArg" | "bool" | "word" | "string" | "greedyString")
                if (ty.starts_with("com/mojang/brigadier/arguments/")||ty.starts_with("net/minecraft/commands/arguments/")) => {
                let parser = self.allocate(ty,Data::Text(m.name.into()))?;
                if let Some(&min) = args.first() { self.put(parser,"min",min)?; }
                if let Some(&max) = args.get(1) { self.put(parser,"max",max)?; }
                parser
            }
            (ty, name) if (ty.starts_with("com/mojang/brigadier/arguments/")||ty.starts_with("net/minecraft/commands/arguments/")) && name.starts_with("get") && args.len() == 2 => {
                let v = self.command_argument(first()?, arg(args, 1)?)?;
                self.adapt(v,m.result())?
            }
            (VANILLA_WRAPPER,"getListener")=>self.command_source(first()?)?,
            (NATIVE_SOURCE,"getServer")=>self.named(super::MINECRAFT_SERVER,"Calcite")?,
            (NATIVE_SOURCE,"sendSystemMessage"|"sendSuccess"|"sendFailure")=>{
                let to=self.as_sender(self.field(this,"sender")).ok_or_else(Fault::null)?;
                let message=if m.name=="sendSuccess"{self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?}else{first()?};
                let mut text=self.message(message)?;
                if m.name=="sendFailure"{text.style(|style|{if style.color.is_none(){style.color=Some("red".into());}});}
                self.server_mut()?.send_rich(to,&text,false);
                Null
            }
            (SOURCE|NATIVE_SOURCE, "getSender"|"getBukkitSender") => self.field(this,"sender"),
            (SOURCE | NATIVE_SOURCE, "getExecutor") | (NATIVE_SOURCE, "getEntity" | "getPlayer" | "isPlayer") => {
                let executor = self.field(this, "executor");
                let player = self.vm.heap.class(executor).ok() == Some(PLAYER);
                match m.name {
                    "isPlayer" => player.into(),
                    "getExecutor" => executor,
                    _ if executor == Null || m.name == "getPlayer" && !player => Null,
                    _ => self.entity_handle(executor)?,
                }
            }
            (SOURCE|NATIVE_SOURCE, "getLocation") => {
                let sender = self.field(this,"sender");
                let location = self.field(sender,"location");
                let loc = if self.vm.heap.class(sender)? == super::commands::PROXIED {
                    Some(self.location(location)?)
                } else if self.vm.heap.class(sender)? == PLAYER {
                    self.server()?.location(self.id(sender)?)
                } else { self.server()?.world(0).map(|w| w.spawn) };
                self.location_object(loc.ok_or_else(Fault::null)?,None)?
            }
            (CONTEXT, "getCommand") => self.field(this,"command"),
            (CONTEXT, "getInput") => self.field(this,"input"),
            (CONTEXT, "getNodes") => self.field(this,"nodes"),
            (CONTEXT, "getRange") => self.field(this,"range"),
            (CONTEXT, "getSource") => self.field(this,"source"),
            (CONTEXT, "getLastChild") => this,
            (CONTEXT, "getChild") => Null,
            (CONTEXT, "getArgument") => self.command_argument(this, first()?)?,
            (PARSED, "getRange") => self.field(this,"range"),
            (PARSED, "getNode") => self.field(this,"node"),
            (RANGE, "get")=>{
                let input=first()?;
                let line=self.text(self.field(input,"input")).or_else(|_|self.text(input))?;
                let start=reader::byte_offset(line,self.field(this,"start").int()?)?;
                let end=reader::byte_offset(line,self.field(this,"end").int()?)?;
                self.string(line.get(start..end).ok_or_else(||Fault::invalid("invalid string range"))?.to_owned())?
            }
            (RANGE, "isEmpty")=>(self.field(this,"start")==self.field(this,"end")).into(),
            (RANGE, "getStart") => self.field(this,"start"),
            (RANGE, "getEnd") => self.field(this,"end"),
            (RANGE, "getLength") => Int(self.field(this,"end").int()?.saturating_sub(self.field(this,"start").int()?)),
            (EXCEPTIONS,"dispatcherUnknownCommand" | "dispatcherUnknownArgument") =>
                self.named(SIMPLE_EXCEPTION, if m.name.ends_with("Command") { "Unknown command" } else { "Incorrect argument" })?,
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
