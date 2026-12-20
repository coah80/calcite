use std::collections::{HashMap,HashSet};

use calcite_brigadier::{Suggestions, SuggestionsBuilder};

use super::{Command, PERFORMANCE, PLUGINS};
use crate::vm::{Execution,Result,Value};
use crate::{Message,Plugins,Sender,Server};

const COMPLETE: &str = "(Lorg/bukkit/command/CommandSender;Lorg/bukkit/command/Command;Ljava/lang/String;[Ljava/lang/String;)Ljava/util/List;";
const SUGGEST: &str = "(Lio/papermc/paper/command/brigadier/CommandSourceStack;[Ljava/lang/String;)Ljava/util/Collection;";

impl Plugins {
    pub fn take_command_updates(&mut self)->HashSet<u128>{
        std::mem::take(&mut self.bindings.command_updates)
    }

    pub fn player_commands(&mut self,server:&mut dyn Server,id:u128,base:&[(i32,String)])->(Vec<String>,Vec<i32>){
        let from=Sender::Player(id);
        let mut labels=self.command_labels(server,from);
        labels.retain(|name|!base.iter().any(|(_,key)|key==name));
        labels.extend(base.iter().map(|(_, name)| format!("minecraft:{name}")));
        labels.sort();
        labels.dedup();
        let visible:Option<HashSet<String>>=self.event(server,"org/bukkit/event/player/PlayerCommandSendEvent",|exec,event|{
            let player=exec.sender(from)?;
            let names=base.iter().map(|(_,key)|key).chain(labels.iter()).map(|name|exec.string(name)).collect::<Result<_>>()?;
            let commands=exec.set(names)?;
            exec.put(event,"player",player)?;
            exec.put(event,"commands",commands)?;
            exec.fire(event)?;
            Ok(Some(exec.vm.heap.values(commands)?.iter().filter_map(|&v|exec.text(v).ok().map(str::to_owned)).collect()))
        });
        let mut removed=Vec::new();
        self.bindings.hidden_commands.remove(&id);
        if let Some(visible)=visible{
            let hidden:HashSet<_>=base.iter().map(|(_,name)|name).chain(&labels)
                .filter(|label|!visible.contains(*label)).cloned().collect();
            if !hidden.is_empty(){self.bindings.hidden_commands.insert(id,hidden);}
            labels.retain(|name|visible.contains(name));
            removed.extend(base.iter().filter_map(|(index,name)|(!visible.contains(name)).then_some(*index)));
        }
        (labels,removed)
    }

    pub fn hidden_command(&self,sender:Sender,label:&str)->bool{
        matches!(sender,Sender::Player(id) if self.bindings.hidden_commands.get(&id).is_some_and(|hidden|hidden.contains(&label.to_ascii_lowercase())))
    }

    pub fn command_labels(&mut self, server:&mut dyn Server, sender:Sender)->Vec<String> {
        let commands:Vec<_>=self.bindings.commands.iter().map(|(name,&command)|(name.clone(),command)).collect();
        let mut visible = HashMap::new();
        let mut labels = Vec::new();
        if self.permission(server,sender,"bukkit.command.plugins") {
            labels.extend(PLUGINS.map(String::from));
        }
        for (name,alias,node) in PERFORMANCE {
            if self.permission(server,sender,node) { labels.extend([name.to_owned(),alias.to_owned()]); }
        }
        for (name,command) in commands {
            let Value::Ref(id) = command.object else { continue };
            if let Some(&event) = self.bindings.registered.get(&name) && self.heap.field(event,"cancelled").truth() { continue; }
            if !self.plugins[command.owner].enabled || name.is_empty() || name.contains(char::is_whitespace) || name.len()>256 { continue; }
            if *visible.entry(id).or_insert_with(||self.attempt(Some(server),command.owner,"command permission",|vm| {
                vm.command_visible(command,sender)
            }).unwrap_or(false)) {
                labels.push(name);
            }
        }
        labels.sort();
        labels.dedup();
        labels
    }

    pub fn suggestions(&mut self,server:&mut dyn Server,from:Sender,line:&str)->Option<Suggestions<Message>> {
        let Some((label,rest))=line.split_once(' ') else {
            let mut builder = SuggestionsBuilder::new(line,0);
            for name in self.command_labels(server,from) {
                if name.starts_with(builder.remaining_lower()) { builder.suggest(&name); }
            }
            return Some(builder.build());
        };
        let cmd = self.bindings.commands.get(&label.to_ascii_lowercase()).copied()?;
        let result=self.attempt(Some(server),cmd.owner,"tab completion",|vm| vm.completion_handler(|vm| {
            if !vm.command_visible(cmd,from)? { return Ok(Suggestions::empty()); }
            let sender=vm.sender(from)?;
            if let Some(&event) = vm.vm.bindings.registered.get(&label.to_ascii_lowercase()) {
                if vm.cancelled(event) { return Ok(Suggestions::empty()); }
                return vm.suggest_tree(vm.field(event, "literal"),label,sender,line);
            }
            let root=vm.field(cmd.object,"tree");
            if root!=Value::Null { return vm.suggest_tree(root,label,sender,line); }
            vm.bukkit_suggestions(cmd.object, sender, label, rest, line)
        }));
        Some(result.unwrap_or_else(Suggestions::empty))
    }
}

impl Execution<'_>{
    fn command_visible(&mut self,cmd:Command,from:Sender)->Result<bool>{
        let object=cmd.object;
        if !self.can_execute(object,from)? {return Ok(false);}
        let basic=self.field(object,"basic");
        let requires=self.field(self.field(object,"tree"),"requires");
        if basic==Value::Null && requires==Value::Null {return Ok(true);}
        let sender=self.sender(from)?;
        if basic!=Value::Null {return self.basic_permission(basic,sender);}
        let source=self.command_source(sender)?;
        Ok(self.virtual_call(requires,"test","(Ljava/lang/Object;)Z",&[source])?.truth())
    }

    pub(in crate::api) fn bukkit_suggestions(&mut self, object:Value, sender:Value, label:&str, rest:&str, line:&str)->Result<Suggestions<Message>> {
        let from = self.as_sender(sender);
        let values=self.complete_arguments(object,sender,label,rest)?;
        let mut builder = SuggestionsBuilder::new(line,line.rfind(' ').map_or(0,|i|i+1));
        if values==Value::Null {
            for id in self.server()?.online() {
                if let Some(Sender::Player(viewer)) = from && !self.server()?.can_see(viewer, id) { continue; }
                if let Some(name)=self.server()?.player_name(id) && name.to_lowercase().starts_with(builder.remaining_lower()) {
                    builder.suggest(&name);
                }
            }
        }else{
            for &v in self.vm.heap.values(values)?.iter().take(4096) {
                if let Ok(text)=self.text(v) && text.len() <= 32767 {builder.suggest(text);}
            }
        }
        Ok(builder.build())
    }

    fn complete_arguments(&mut self,object:Value,sender:Value,label:&str,rest:&str)->Result<Value>{
        if self.field(object,"proxy")!=Value::Null{
            let from=self.as_sender(sender).ok_or_else(crate::vm::Fault::null)?;
            return self.proxy_suggest(object,from,label,rest);
        }
        let args=self.strings_array(rest.split(' '))?;
        let basic=self.field(object,"basic");
        if basic!=Value::Null {
            let source=self.command_source(sender)?;
            return match self.override_call(basic,"suggest",SUGGEST,&[source,args])? {
                Some(value)=>Ok(value),
                None=>self.list(Vec::new()),
            };
        }
        let alias=self.string(label)?;
        if self.field(object,"dynamic").truth(){
            let desc="(Lorg/bukkit/command/CommandSender;Ljava/lang/String;[Ljava/lang/String;)Ljava/util/List;";
            if let Some(list)=self.override_call(object,"tabComplete",desc,&[sender,alias,args])?{return Ok(list);}
        }
        let completer=self.field(object,"tabcompleter");
        let executor=self.field(object,"executor");
        for target in [completer,executor] {
            if target!=Value::Null && let Some(value)=self.override_call(target,"onTabComplete",COMPLETE,&[sender,object,alias,args])?
                && value!=Value::Null {return Ok(value);}
        }
        Ok(Value::Null)
    }
}
