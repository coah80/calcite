mod alias;
mod completion;
pub(super) mod tab;
mod registry;
pub(super) use registry::{CRAFT_MAP,command_namespace};

use super::{CONSOLE, PLAYER, REMOTE};
use crate::java::arg;
use crate::manifest::{strings, text};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Plugins, Sender, Server};

pub(crate) const FORMATTED: &str = "org/bukkit/command/FormattedCommandAlias";
pub(crate) const PLUGIN_COMMAND: &str = "org/bukkit/command/PluginCommand";
pub(super) const PROXIED: &str = "org/bukkit/command/ProxiedCommandSender";
const PLUGINS: [&str;4] = ["plugins","pl","bukkit:plugins","bukkit:pl"];
const PERFORMANCE: [(&str, &str, &str); 2] = [
    ("tps", "bukkit:tps", "bukkit.command.tps"),
    ("mspt", "paper:mspt", "paper.command.mspt"),
];
const EXECUTE: &str = "(Lorg/bukkit/command/CommandSender;Lorg/bukkit/command/Command;Ljava/lang/String;[Ljava/lang/String;)Z";

#[derive(Clone, Copy)]
pub(super) struct Command {
    pub owner: usize,
    pub object: Value,
}

impl Plugins {
    pub(crate) fn sync_bukkit_commands(&mut self, server: &mut dyn Server) {
        self.bindings.synced = true;
        if !self.listens(super::world_events::REGISTER) { return; }
        if let Some(owner) = self.bindings.commands.values().map(|cmd| cmd.owner).min() {
            self.attempt(Some(server), owner, "command synchronization", |vm| vm.register_brigadier());
        }
    }

    pub fn has_command(&self, label: &str) -> bool {
        self.bindings.commands.contains_key(&label.to_ascii_lowercase())
    }

    pub fn command(&mut self, server: &mut dyn Server, sender: Sender, line: &str, target: Option<(u128, crate::Location)>) -> bool {
        let changed = if target.is_none() { self.command_event(server, sender, line) } else { crate::Change::Keep };
        let line = match &changed {
            crate::Change::Cancel => return true,
            crate::Change::Replace(replacement) => replacement.as_str(),
            crate::Change::Keep => line,
        };
        let Some(label) = line.split_whitespace().next() else { return false };
        let key = label.to_ascii_lowercase();
        if matches!(key.as_str(),"help"|"bukkit:help"|"?"|"bukkit:?")
            && self.command_help(server,sender,line){return true;}
        if let Some(&(name,_,node)) = PERFORMANCE.iter().find(|&&(name,alias,_)| key==name || key==alias) {
            if !self.permission(server,sender,node) {
                server.send(sender,"You do not have permission to use this command.");
            } else if name == "tps" {
                let [one,five,fifteen] = [60,300,900].map(|window| self.bindings.rates.read(window));
                server.send(sender,&format!("TPS from last 1m, 5m, 15m: {one:.2}, {five:.2}, {fifteen:.2}"));
            } else {
                let ms = server.average_tick_ms();
                let peak = server.tick_times().iter().max().copied().unwrap_or_default() as f64 / 1e6;
                server.send(sender,&format!("MSPT (average / max): {ms:.2} / {peak:.2} ms"));
            }
            return true;
        }
        if PLUGINS.contains(&key.as_str()) {
            if self.permission(server, sender, "bukkit.command.plugins") {
                let plugins = self.enabled().map(|(name, _)| name).collect::<Vec<_>>();
                server.send(sender, &format!("Plugins ({}): {}", plugins.len(), plugins.join(", ")));
            } else {
                server.send(sender, "You do not have permission to use this command.");
            }
            return true;
        }
        let Some(cmd) = self.bindings.commands.get(&key).copied() else {
            if matches!(changed, crate::Change::Replace(_)) {
                server.dispatch(sender, line);
                return true;
            }
            return false;
        };
        if self.attempt(Some(server), cmd.owner, &format!("/{label}"), |exec| {
            let supplied = if let Some((id, location)) = target {
                let caller = exec.sender(sender)?;
                let callee = exec.entity_value(id)?;
                if callee == Value::Null { return Err(Fault::invalid("command executor unavailable")); }
                let wrapper = exec.new_object(PROXIED)?;
                let location = exec.location_object(location, None)?;
                exec.put(wrapper, "caller", caller)?;
                exec.put(wrapper, "callee", callee)?;
                exec.put(wrapper, "location", location)?;
                Some(wrapper)
            } else { None };
            exec.run_command(sender, line, cmd, supplied)
        }).is_none() {
            server.send(sender, &format!("Plugin command /{label} failed. See the server log for details."));
        }
        true
    }

}

impl Execution<'_> {
    pub(in crate::api) fn register_brigadier(&mut self) -> Result<()> {
        if self.vm.bindings.registering || !self.vm.bindings.synced || !self.vm.listens(super::world_events::REGISTER) { return Ok(()); }
        self.vm.bindings.registering = true;
        let result = self.wrap_commands();
        self.vm.bindings.registering = false;
        result
    }

    fn wrap_commands(&mut self) -> Result<()> {
        let root = self.allocate("com/mojang/brigadier/tree/RootCommandNode", Data::Values(Vec::new()))?;
        let mut commands = self.vm.bindings.commands.iter().map(|(name, cmd)| (name.clone(), cmd.object)).collect::<Vec<_>>();
        commands.sort_unstable_by(|a,b| a.0.cmp(&b.0));
        self.vm.bindings.registered.clear();
        for (name, object) in commands {
            let tree = self.field(object, "tree");
            if tree != Value::Null {
                self.vm.heap.append_element(root, tree)?;
                continue;
            }
            if self.field(object, "basic") != Value::Null || self.field(object, "proxy") != Value::Null { continue; }
            let label = self.string(name.clone())?;
            let wrapper = self.new_object("org/bukkit/craftbukkit/command/BukkitCommandWrapper")?;
            self.put(wrapper, "bukkitCommand", object)?;
            self.put(wrapper, "label", label)?;
            let args = self.allocate(super::brigadier::ARGUMENT_NODE, Data::Values(Vec::new()))?;
            let key = self.string("args")?;
            let parser = self.allocate("com/mojang/brigadier/arguments/StringArgumentType", Data::Text("greedyString".into()))?;
            self.put(args, "name", key)?;
            self.put(args, "parser", parser)?;
            self.put(args, "executes", wrapper)?;
            self.put(args, "suggests", wrapper)?;
            let literal = self.allocate(super::brigadier::LITERAL_NODE, Data::Values(vec![args]))?;
            self.put(literal, "name", label)?;
            self.put(literal, "executes", wrapper)?;
            self.put(literal, "requires", wrapper)?;
            let event = self.new_object(super::world_events::REGISTER)?;
            for (key, value) in [("command", object), ("wrapper", wrapper), ("label", label), ("literal", literal), ("args", args), ("root", root), ("raw", false.into())] {
                self.put(event, key, value)?;
            }
            self.fire(event)?;
            if !self.cancelled(event) { self.vm.heap.append_element(root, self.field(event, "literal"))?; }
            self.vm.bindings.registered.insert(name, event);
        }
        Ok(())
    }

    pub(in crate::api) fn run_wrapper(&mut self, wrapper: Value, context: Value) -> Result<Value> {
        let sender = self.field(self.field(context, "source"), "sender");
        let from = self.as_sender(sender).ok_or_else(Fault::null)?;
        let line = self.text(self.field(context, "input"))?.to_owned();
        let label = self.text(self.field(wrapper, "label"))?;
        let Some(command) = self.vm.bindings.commands.get(label).copied() else { return Ok(Value::Int(0)) };
        self.as_plugin(command.owner, |exec| exec.run_bukkit(from, &line, command, Some(sender)))?;
        Ok(Value::Int(1))
    }

    pub(crate) fn register_commands(&mut self) -> Result<()> {
        let declarations = self.vm.plugins[self.owner].info.metadata["commands"].as_object().cloned();
        for (label, declaration) in declarations.into_iter().flatten() {
            let command = self.allocate(PLUGIN_COMMAND, Data::Text(label.clone()))?;
            let instance = self.vm.plugins[self.owner].instance;
            self.put(command, "executor", instance)?;
            self.put(command, "plugin", instance)?;
            for field in ["usage", "description", "permission", "permission-message"] {
                if let Some(s) = text(&declaration[field]) {
                    let value = self.string(s)?;
                    self.put(command, field, value)?;
                }
            }
            let aliases = strings(&declaration["aliases"]);
            let values = aliases.iter().map(|s| self.string(s)).collect::<Result<Vec<_>>>()?;
            let list = self.list(values)?;
            self.put(command, "aliases", list)?;
            self.bind(command, &label, &aliases)?;
        }
        Ok(())
    }

    pub(crate) fn sender(&mut self, from: Sender) -> Result<Value> {
        match from {
            Sender::Console => self.named(CONSOLE, "CONSOLE"),
            Sender::Remote => self.named(REMOTE, "Rcon"),
            Sender::Player(id) => {
                if let Some(&object) = self.vm.bindings.senders.get(&id) {
                    return Ok(object);
                }
                let value = self.allocate(PLAYER, Data::Id(id))?;
                self.vm.bindings.senders.insert(id, value);
                Ok(value)
            }
        }
    }

    pub(crate) fn as_sender(&self, value: Value) -> Option<Sender> {
        Some(match self.vm.heap.class(value).ok()? {
            PROXIED => return self.as_sender(self.field(value,"caller")),
            CONSOLE => Sender::Console,
            REMOTE => Sender::Remote,
            PLAYER|super::proxy::players::V_PLAYER|super::proxy::players::B_PLAYER => Sender::Player(self.id(value).ok()?),
            super::proxy::players::V_CONSOLE|super::proxy::players::B_CONSOLE=>{
                let base=self.field(value,"sender");
                if self.vm.heap.class(base).ok()==Some(REMOTE){Sender::Remote}else{Sender::Console}
            }
            _ => return None,
        })
    }

    pub(super) fn dispatch_command(&mut self, from: Sender, line: &str) -> Result<bool> {
        self.dispatch_as(from,line,None)
    }

    pub(super) fn dispatch_as(&mut self,from:Sender,line:&str,sender:Option<Value>)->Result<bool>{
        let key = line.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
        if let Some(cmd) = self.vm.bindings.commands.get(&key).copied() {
            self.as_plugin(cmd.owner,|exec|exec.run_command(from,line,cmd,sender)).map(|_|true)
        } else {
            Ok(self.server_mut()?.dispatch(from, line))
        }
    }

    pub(super) fn can_execute(&mut self,object:Value,from:Sender)->Result<bool>{
        if self.field(object,"proxy")!=Value::Null{
            let label=self.text(self.field(object,"commandLabel"))?.to_owned();
            return self.proxy_permission(object,from,&label,"");
        }
        if self.field(object,"dynamic").truth(){
            let sender=self.sender(from)?;
            if let Some(result)=self.override_call(object,"testPermissionSilent","(Lorg/bukkit/command/CommandSender;)Z",&[sender])?{
                return Ok(result.truth());
            }
        }
        self.has_command_permission(object,from)
    }

    fn run_command(&mut self, from: Sender, line: &str, command: Command, supplied: Option<Value>) -> Result<()> {
        let label = line.split_whitespace().next().unwrap_or_default();
        if let Some(&event) = self.vm.bindings.registered.get(&label.to_ascii_lowercase())
            && !self.cancelled(event) && !self.field(event, "raw").truth() && self.can_execute(command.object, from)? {
            let sender = match supplied { Some(sender) => sender, None => self.sender(from)? };
            return self.run_tree(self.field(event, "literal"), label, sender, line);
        }
        self.run_bukkit(from, line, command, supplied)
    }

    fn run_bukkit(&mut self, from: Sender, line: &str, command: Command, supplied: Option<Value>) -> Result<()> {
        let mut words = line.split_whitespace();
        let label = words.next().ok_or_else(|| Fault::invalid("empty command"))?;
        let object = command.object;
        let proxy=self.field(object,"proxy")!=Value::Null;
        let rest=line.trim_start()[label.len()..].trim_start();
        let allowed=if proxy{self.proxy_permission(object,from,label,rest)?}else{self.can_execute(object,from)?};
        if !allowed {
            let message = self.text(self.field(object, "permission-message"))
                .unwrap_or("You do not have permission to use this command.").to_owned();
            self.server_mut()?.send(from, &message);
            return Ok(());
        }
        if proxy{return self.proxy_execute(object,from,label,rest);}
        let executor = self.field(object, "executor");
        let sender=match supplied{Some(sender)=>sender,None=>self.sender(from)?};
        if self.run_paper_command(object,label,sender,line)? { return Ok(()); }
        let name = self.string(label)?;
        let args = self.strings_array(words)?;
        let handled=if self.field(object,"dynamic").truth(){
            self.virtual_call(object,"execute","(Lorg/bukkit/command/CommandSender;Ljava/lang/String;[Ljava/lang/String;)Z",&[sender,name,args])?
        }else{self.virtual_call(executor, "onCommand", EXECUTE, &[sender, object, name, args])?};
        if !handled.truth() && let Ok(usage) = self.text(self.field(object, "usage")) {
            let usage = usage.replace("<command>", label);
            self.server_mut()?.send(from, &usage);
        }
        Ok(())
    }

    pub(super) fn command_api(
        &mut self, m: Member<'_>, this: Value, args: &[Value], plugin: bool, server: bool,
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if self.vm.heap.class(this).ok() == Some(PROXIED) {
            match m.name {
                "getCaller" => return Ok(Some(self.field(this, "caller"))),
                "getCallee" => return Ok(Some(self.field(this, "callee"))),
                "getName" | "name" => return self.virtual_call(self.field(this,"callee"),m.name,m.descriptor,args).map(Some),
                _ => {}
            }
        }
        if let Some(value)=self.command_map(m,this,args,server)?{return Ok(Some(value));}
        let result = match m.name {
            "syncCommands" if server => {
                self.register_brigadier()?;
                self.refresh_commands();
                Null
            }
            "getCommand" | "getPluginCommand" if plugin || server => {
                let mut name = self.text(first()?)?.to_ascii_lowercase();
                if plugin { name = format!("{}:{name}", command_namespace(&self.vm.plugins[self.module(this)].info.name)); }
                self.vm.bindings.commands.get(&name).map_or(Null, |cmd| cmd.object)
            }
            _ => {
                let Some(sender) = self.as_sender(this) else { return Ok(None) };
                match m.name {
                    "getName" | "getDisplayName" | "getPlayerListName" | "name" | "displayName" | "playerListName"
                        if args.is_empty() => {
                        let name = match sender {
                            Sender::Player(id) => self.session_name(this,id)?,
                            _ => self.text(this)?.to_owned(),
                        };
                        if m.name.starts_with("get") { self.string(name)? }
                        else { self.component(crate::Message::literal(&name))? }
                    }
                    "getPing" => Int(self.server()?.ping(self.id(this)?)),
                    "isOp" => self.vm.is_operator(self.server()?, sender).into(),
                    "updateCommands"=>{
                        if let Sender::Player(id)=sender{self.vm.bindings.command_updates.insert(id);}
                        Null
                    }
                    "performCommand" => self.dispatch_command(sender, &self.text(first()?)?.to_owned())?.into(),
                    "getProtocolVersion" => Int(self.vm.environment.protocol),
                    _ => return Ok(None),
                }
            }
        };
        Ok(Some(result))
    }
}
