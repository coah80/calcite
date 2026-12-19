use super::B_MANAGER;
use crate::api::commands::PLUGIN_COMMAND;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::Sender;

pub(super) const MANAGER:&str="com/velocitypowered/api/command/CommandManager";
const META:&str="com/velocitypowered/api/command/CommandMeta";
const BUILDER:&str="com/velocitypowered/api/command/CommandMeta$Builder";
const COMMAND:&str="com/velocitypowered/api/command/Command";
const BRIGADIER:&str="com/velocitypowered/api/command/BrigadierCommand";
const SIMPLE:&str="com/velocitypowered/api/command/SimpleCommand";
const RAW:&str="com/velocitypowered/api/command/RawCommand";
const RAW_INPUT:&str="com/velocitypowered/api/command/RawCommand$Invocation";
const SIMPLE_INPUT:&str="com/velocitypowered/api/command/SimpleCommand$Invocation";
const INPUT:&str="com/velocitypowered/api/command/CommandInvocation";
const B_COMMAND:&str="net/md_5/bungee/api/plugin/Command";
const B_COMPLETER:&str="net/md_5/bungee/api/plugin/TabExecutor";
const B_ARGS:&str="(Lnet/md_5/bungee/api/CommandSender;[Ljava/lang/String;)V";
const B_SUGGEST:&str="(Lnet/md_5/bungee/api/CommandSender;[Ljava/lang/String;)Ljava/lang/Iterable;";
const V_EXECUTE:&str="(Lcom/velocitypowered/api/command/CommandInvocation;)V";
const V_PERMISSION:&str="(Lcom/velocitypowered/api/command/CommandInvocation;)Z";
const V_SUGGEST:&str="(Lcom/velocitypowered/api/command/CommandInvocation;)Ljava/util/List;";
const V_ASYNC:&str="(Lcom/velocitypowered/api/command/CommandInvocation;)Ljava/util/concurrent/CompletableFuture;";

pub(super) fn native(class:&str)->bool{
    matches!(class,MANAGER|META|BUILDER|COMMAND|BRIGADIER|SIMPLE|RAW|SIMPLE_INPUT|RAW_INPUT|INPUT|B_COMMAND|B_COMPLETER)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(SIMPLE|RAW|BRIGADIER,COMMAND)|(SIMPLE_INPUT|RAW_INPUT,INPUT))
}

impl Execution<'_>{
    pub(crate) fn sponge_command(&mut self,sender:Sender,line:&str)->Result<bool>{
        self.dispatch_command(sender,line)
    }

    pub(crate) fn bind_sponge(&mut self,command:Value,names:&[Value])->Result<Value>{
        let primary=arg(names,0)?;
        let name=self.text(primary)?.to_owned();
        let aliases=names[1..].iter().map(|&v|self.text(v).map(str::to_owned)).collect::<Result<Vec<_>>>()?;
        let object=self.allocate(PLUGIN_COMMAND,Data::Text(name.clone()))?;
        self.put(object,"commandName",primary)?;
        self.put(object,"plugin",self.vm.plugins[self.owner].instance)?;
        self.put(object,"proxy",command)?;
        self.put(object,"sponge",true.into())?;
        self.put(object,"permission",self.field(command,"permission"))?;
        let list=self.list(names[1..].to_vec())?;
        self.put(object,"aliases",list)?;
        self.bind(object,&name,&aliases)?;
        Ok(object)
    }

    fn bind_proxy(&mut self,meta:Value,executor:Value,velocity:bool)->Result<()>{
        let tree=self.field(executor,"commandTree");
        if tree==Value::Null&&velocity&&!self.is_instance(executor,SIMPLE)?&&!self.is_instance(executor,RAW)?{
            return Err(Fault::invalid(format!("unsupported proxy command {}",self.vm.heap.class(executor)?)));
        }
        let name=self.text(self.field(meta,"commandName"))?.to_owned();
        let previous=self.vm.bindings.commands.get(&name.to_ascii_lowercase()).filter(|entry|entry.owner==self.owner)
            .map(|entry|entry.object).unwrap_or_default();
        let root=self.field(previous,"tree");
        let object=if velocity&&tree!=Value::Null&&root!=Value::Null&&self.field(previous,"velocity").truth(){
            self.merge_command(root,tree)?;
            self.refresh_commands();
            previous
        }else{self.allocate(PLUGIN_COMMAND,Data::Text(name.clone()))?};
        self.put(object,"plugin",self.vm.plugins[self.owner].instance)?;
        if object!=previous{
            if tree!=Value::Null{self.put(object,"tree",tree)?;}
            else{self.put(object,"proxy",executor)?;}
        }
        self.put(object,"proxyMeta",meta)?;
        self.put(object,"velocity",velocity.into())?;
        let aliases=self.field(meta,"aliases");
        let aliases=if aliases==Value::Null{Vec::new()}else{self.iterable_items(aliases)?};
        let names=aliases.iter().map(|&alias|self.text(alias).map(str::to_owned)).collect::<Result<Vec<_>>>()?;
        let list=self.list(aliases)?;
        self.put(object,"aliases",list)?;
        self.put(object,"commandName",self.field(meta,"commandName"))?;
        self.put(object,"permission",self.field(meta,"permission"))?;
        self.put(object,"permission-message",self.field(meta,"permissionMessage"))?;
        self.bind(object,&name,&names)
    }

    fn velocity_input(&mut self,command:Value,sender:Value,label:&str,rest:&str,suggest:bool)->Result<Value>{
        let raw=self.is_instance(command,RAW)?;
        let input=self.new_object(if raw{RAW_INPUT}else{SIMPLE_INPUT})?;
        let args=if raw{self.string(rest)?}
            else if suggest{self.strings_array(rest.split(' '))?}
            else{self.strings_array(rest.split_whitespace())?};
        let alias=self.string(label)?;
        self.put(input,"source",sender)?;
        self.put(input,"alias",alias)?;
        self.put(input,"arguments",args)?;
        Ok(input)
    }

    pub(in crate::api) fn proxy_permission(&mut self,object:Value,from:Sender,label:&str,rest:&str)->Result<bool>{
        if self.field(object,"sponge").truth(){return Ok(self.has_command_permission(object,from)?&&crate::sponge::allowed(self,self.field(object,"proxy"),from)?);}
        let velocity=self.field(object,"velocity").truth();
        let command=self.field(object,"proxy");
        let source=self.proxy_sender(from,velocity)?;
        if velocity{
            let input=self.velocity_input(command,source,label,rest,false)?;
            Ok(self.override_call(command,"hasPermission",V_PERMISSION,&[input])?.is_none_or(Value::truth))
        }else if let Some(result)=self.override_call(command,"hasPermission","(Lnet/md_5/bungee/api/CommandSender;)Z",&[source])?{
            Ok(result.truth())
        }else{self.has_command_permission(command,from)}
    }

    pub(in crate::api) fn proxy_execute(&mut self,object:Value,from:Sender,label:&str,rest:&str)->Result<()>{
        if self.field(object,"sponge").truth(){return crate::sponge::run(self,self.field(object,"proxy"),from,rest);}
        let velocity=self.field(object,"velocity").truth();
        let command=self.field(object,"proxy");
        let source=self.proxy_sender(from,velocity)?;
        if velocity{
            let input=self.velocity_input(command,source,label,rest,false)?;
            self.virtual_call(command,"execute",V_EXECUTE,&[input])?;
        }else{
            let args=self.strings_array(rest.split_whitespace())?;
            self.virtual_call(command,"execute",B_ARGS,&[source,args])?;
        }
        Ok(())
    }

    pub(in crate::api) fn proxy_suggest(&mut self,object:Value,from:Sender,label:&str,rest:&str)->Result<Value>{
        if self.field(object,"sponge").truth(){return crate::sponge::suggest(self,self.field(object,"proxy"),from,rest);}
        let velocity=self.field(object,"velocity").truth();
        let command=self.field(object,"proxy");
        let source=self.proxy_sender(from,velocity)?;
        if velocity{
            let input=self.velocity_input(command,source,label,rest,true)?;
            if let Some(future)=self.override_call(command,"suggestAsync",V_ASYNC,&[input])?{
                return self.virtual_call(future,"join","()Ljava/lang/Object;",&[]);
            }
            if let Some(suggestions)=self.override_call(command,"suggest",V_SUGGEST,&[input])?{return Ok(suggestions);}
        }else if self.is_instance(command,B_COMPLETER)?{
            let args=self.strings_array(rest.split(' '))?;
            let result=self.virtual_call(command,"onTabComplete",B_SUGGEST,&[source,args])?;
            let items=self.iterable_items(result)?;
            return self.list(items);
        }
        self.list(Vec::new())
    }

    pub(super) fn proxy_command_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (BRIGADIER,"<init>")=>{
                let node=if self.vm.heap.class(first()?)?==crate::api::brigadier::LITERAL_NODE{first()?}else{self.build_node(first()?)?};
                self.put(this,"commandTree",node)?;
                self.put(this,"commandName",self.field(node,"name"))?;
                Null
            }
            (BRIGADIER,"getNode")=>self.field(this,"commandTree"),
            (BRIGADIER,"literalArgumentBuilder"|"requiredArgumentBuilder")=>{
                let literal=args.len()==1;
                let ty=if literal{"com/mojang/brigadier/builder/LiteralArgumentBuilder"}else{"com/mojang/brigadier/builder/RequiredArgumentBuilder"};
                self.invoke(Member::new(ty,if literal{"literal"}else{"argument"},m.descriptor),None,args,true)?
            }
            (MANAGER,"metaBuilder")=>{
                let builder=self.new_object(BUILDER)?;
                let label=self.field(first()?,"commandName");
                self.put(builder,"commandName",if label==Null{first()?}else{label})?;
                builder
            }
            (BUILDER,"aliases"|"plugin"|"hint")=>{self.put(this,m.name,first()?)?;this}
            (BUILDER,"build")=>self.copy_object(this,META)?,
            (META,"getPlugin")=>self.field(this,"plugin"),
            (META,"getAliases")=>{
                let mut aliases=vec![self.field(this,"commandName")];
                let array=self.field(this,"aliases");
                if array!=Null{aliases.extend(self.iterable_items(array)?);}
                self.list(aliases)?
            }
            (MANAGER,"register")=>{
                let meta=if self.vm.heap.class(first()?)?=="java/lang/String"{
                    let meta=self.new_object(META)?;
                    self.put(meta,"commandName",first()?)?;
                    if let Some(&aliases)=args.get(2){self.put(meta,"aliases",aliases)?;}
                    meta
                }else{first()?};
                self.bind_proxy(meta,args.get(1).copied().unwrap_or(meta),true)?;
                Null
            }
            (INPUT|SIMPLE_INPUT|RAW_INPUT,"source"|"alias"|"arguments")=>self.field(this,m.name),
            (MANAGER,"getAliases")=>{
                let names=self.vm.bindings.commands.iter().filter(|(key,c)|!key.contains(':')&&self.field(c.object,"velocity").truth()).map(|(k,_)|k.clone()).collect::<Vec<_>>();
                let values=names.into_iter().map(|n|self.string(n)).collect::<Result<_>>()?;
                self.list(values)?
            }
            (MANAGER,"hasCommand"|"getCommandMeta")=>{
                let object=self.vm.bindings.commands.get(&self.text(first()?)?.to_ascii_lowercase()).map_or(Null,|c|c.object);
                let meta=self.field(object,"proxyMeta");
                if m.name=="hasCommand"{(meta!=Null).into()}else{meta}
            }
            (MANAGER,"unregister")|(B_MANAGER,"unregisterCommand"|"unregisterCommands")=>{
                let target=first()?;
                let key=self.text(target).ok().map(str::to_ascii_lowercase);
                let command=key.and_then(|k|self.vm.bindings.commands.get(&k).map(|c|c.object));
                let owner=self.owner;
                let heap=&self.vm.heap;
                self.vm.bindings.commands.retain(|_,entry|entry.owner!=owner||!(m.name=="unregisterCommands"||
                    command==Some(entry.object)||heap.field(entry.object,"proxyMeta")==target||heap.field(entry.object,"proxy")==target));
                self.refresh_commands();
                Null
            }
            (B_COMMAND,"<init>")=>{
                self.put(this,"commandName",first()?)?;
                let permission=args.get(1).copied().unwrap_or(Null);
                let aliases=if let Some(&a)=args.get(2){a}else{self.strings_array(std::iter::empty::<&str>())?};
                self.put(this,"permission",permission)?;
                self.put(this,"aliases",aliases)?;
                Null
            }
            (B_COMMAND,"getName")=>self.field(this,"commandName"),
            (B_COMMAND,"getAliases")=>self.field(this,"aliases"),
            (B_COMMAND,"getPermission")=>self.field(this,"permission"),
            (B_COMMAND,"getPermissionMessage")=>self.field(this,"permissionMessage"),
            (B_COMMAND,"setPermissionMessage")=>{self.put(this,"permissionMessage",first()?)?;Null}
            (B_COMMAND,"hasPermission")=>{
                let from=self.as_sender(first()?).ok_or_else(Fault::null)?;
                self.has_command_permission(this,from)?.into()
            }
            (B_MANAGER,"registerCommand")=>{
                let executor=arg(args,1)?;
                self.bind_proxy(executor,executor,false)?;
                Null
            }
            (B_MANAGER,"dispatchCommand")|(MANAGER,"executeAsync"|"executeImmediatelyAsync")=>{
                let from=self.as_sender(first()?).ok_or_else(Fault::null)?;
                let command=self.text(arg(args,1)?)?.trim_start_matches('/').to_owned();
                let success=self.dispatch_command(from,&command)?;
                if m.class==B_MANAGER{success.into()}else{
                    let result=self.boxed("java/lang/Boolean",success.into())?;
                    self.completed_future(result)?
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
