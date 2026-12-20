use super::{Command,PLUGIN_COMMAND};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::Sender;

const COMMAND:&str="org/bukkit/command/Command";
const MAP:&str="org/bukkit/command/CommandMap";
const SIMPLE:&str="org/bukkit/command/SimpleCommandMap";
pub(in crate::api) const CRAFT_MAP:&str="org/bukkit/craftbukkit/command/CraftCommandMap";

pub(in crate::api) fn command_namespace(name:&str)->String{
    name.trim().replace(' ',"_").to_ascii_lowercase()
}

fn valid_name(name:&str)->bool{
    !name.is_empty()&&name.len()<=256&&!name.contains(|c:char|c.is_whitespace()||c.is_control())
}

impl Execution<'_>{
    pub(in crate::api) fn bind(&mut self,object:Value,label:&str,aliases:&[String])->Result<()>{
        let namespace=self.vm.plugins[self.owner].info.name.clone();
        self.bind_named(object,&namespace,label,aliases)?;
        Ok(())
    }

    pub(in crate::api) fn refresh_commands(&mut self){
        self.vm.bindings.command_updates.extend(self.vm.bindings.senders.keys().copied());
    }

    fn bind_named(&mut self,object:Value,namespace:&str,label:&str,aliases:&[String])->Result<bool>{
        let namespace=command_namespace(namespace);
        if !valid_name(&namespace){return Err(Fault::new("java/lang/IllegalArgumentException","invalid command namespace"));}
        if !valid_name(label){return Ok(false);}
        let command=Command{owner:self.owner,object};
        let key=label.to_ascii_lowercase();
        let primary=self.vm.bindings.commands.get(&key).is_none_or(|cmd|cmd.object==object);
        let visible=if primary{key.clone()}else{format!("{namespace}:{key}")};
        let value=self.string(visible)?;
        self.put(object,"commandLabel",value)?;
        let registered=self.vm.bindings.commands.len();
        for name in std::iter::once(label).chain(aliases.iter().map(String::as_str)).filter(|v|valid_name(v)){
            let key=name.to_ascii_lowercase();
            if namespace != "minecraft" {
                self.vm.bindings.commands.entry(format!("{namespace}:{key}")).or_insert(command);
            }
            if !key.starts_with("minecraft:") {
                self.vm.bindings.commands.entry(key).or_insert(command);
            }
        }
        if registered!=self.vm.bindings.commands.len(){self.refresh_commands();self.register_brigadier()?;}
        Ok(primary)
    }

    fn dynamic_register(&mut self,namespace:&str,label:Option<Value>,object:Value)->Result<bool>{
        let name=label.or_else(||self.object(object).ok()?.get("commandName"));
        let label=self.text(name.unwrap_or(object))?.to_owned();
        let aliases=self.field(object,"aliases");
        let aliases=if aliases==Value::Null{Vec::new()}else{
            self.iterable_items(aliases)?.into_iter().map(|v|self.text(v).map(str::to_owned)).collect::<Result<Vec<_>>>()?
        };
        self.bind_named(object,namespace,&label,&aliases)
    }

    pub(in crate::api) fn has_command_permission(&mut self,object:Value,sender:Sender)->Result<bool>{
        let permission=self.field(object,"permission");
        if permission==Value::Null{return Ok(true);}
        for node in self.text(permission)?.to_owned().split(';'){
            if self.allowed(sender,node)?{return Ok(true);}
        }
        Ok(false)
    }

    fn init_command(&mut self,object:Value,args:&[Value],plugin:bool)->Result<Value>{
        let name=arg(args,0)?;
        self.put(object,"commandName",name)?;
        self.put(object,"commandLabel",name)?;
        self.put(object,"dynamic",(!plugin).into())?;
        if plugin{
            let owner=arg(args,1)?;
            self.put(object,"plugin",owner)?;
            self.put(object,"executor",owner)?;
        }
        let desc=if args.len()==4{arg(args,1)?}else{self.string("")?};
        let usage=if args.len()==4{arg(args,2)?}else{self.string(format!("/{}",self.text(name)?))?};
        let aliases=if args.len()==4{arg(args,3)?}else{self.list(Vec::new())?};
        self.put(object,"description",desc)?;
        self.put(object,"usage",usage)?;
        self.put(object,"aliases",aliases)?;
        Ok(Value::Null)
    }

    pub(crate) fn sync_command_map(&mut self,map:Value,write:bool)->Result<()>{
        let entries=self.pairs(map)?;
        if !write{
            if entries.len()==self.vm.bindings.commands.len()&&entries.iter().all(|&(key,value)|{
                self.text(key).ok().and_then(|name|self.vm.bindings.commands.get(name)).is_some_and(|cmd|cmd.object==value)
            }){return Ok(());}
            let mut commands=self.vm.bindings.commands.iter().map(|(k,v)|(k.clone(),v.object)).collect::<Vec<_>>();
            commands.sort_unstable_by(|a,b|a.0.cmp(&b.0));
            let pairs=commands.into_iter().map(|(k,v)|Ok((self.string(k)?,v))).collect::<Result<Vec<_>>>()?;
            self.vm.heap.reserve(size_of_val(pairs.as_slice()))?;
            *self.pairs_mut(map)?=pairs;
            return Ok(());
        }
        let mut commands=std::collections::HashMap::with_capacity(entries.len());
        let current=self.vm.bindings.commands.values().filter_map(|c|Some((c.object.index().ok()?,c.owner))).collect::<std::collections::HashMap<_,_>>();
        for (key,object) in entries.to_vec(){
            let key=self.text(key)?.to_owned();
            let index=object.index()?;
            if !valid_name(&key)||!current.contains_key(&index)&&!self.is_instance(object,COMMAND)?{
                return Err(Fault::new("java/lang/IllegalArgumentException","invalid command mapping"));
            }
            let owner=current.get(&index).copied().unwrap_or(self.object(object)?.owner);
            commands.insert(key,Command{owner,object});
        }
        self.vm.bindings.commands=commands;
        self.register_brigadier()?;
        self.refresh_commands();
        Ok(())
    }

    pub(crate) fn command_map_object(&mut self)->Result<Value>{
        self.named(CRAFT_MAP,"server")
    }

    pub(super) fn command_map(&mut self,m:Member<'_>,this:Value,args:&[Value],server:bool)->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if server&&m.name=="getCommandMap"{return self.command_map_object().map(Some);}
        if matches!(m.class,MAP|SIMPLE|CRAFT_MAP)||matches!(self.vm.heap.class(this).ok(),Some(SIMPLE|CRAFT_MAP)){
            let result=match m.name{
                "<init>"=>{self.put(this,"server",first()?)?;Null}
                "getCommand"=>{
                    let name=self.text(first()?)?.to_ascii_lowercase();
                    self.vm.bindings.commands.get(&name).map_or(Null,|v|v.object)
                }
                "register"=>{
                    let label=if args.len()==3{Some(first()?)}else{None};
                    let prefix=self.text(arg(args,args.len().saturating_sub(2))?)?.to_owned();
                    self.dynamic_register(&prefix,label,*args.last().ok_or_else(Fault::null)?)?.into()
                }
                "registerAll"=>{
                    let prefix=self.text(first()?)?.to_owned();
                    for cmd in self.iterable_items(arg(args,1)?)?{self.dynamic_register(&prefix,None,cmd)?;}
                    Null
                }
                "getCommands"|"getKnownCommands"=>{
                    let mut map=self.field(this,"knownCommands");
                    if map==Null{
                        map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                        self.put(map,"commandView",true.into())?;
                        self.put(this,"knownCommands",map)?;
                    }
                    self.sync_command_map(map,false)?;
                    if m.name=="getCommands"{self.list(self.pairs(map)?.iter().map(|(_,v)|*v).collect())?}else{map}
                }
                "dispatch"=>{
                    let from=self.as_sender(first()?).ok_or_else(Fault::null)?;
                    self.dispatch_command(from,&self.text(arg(args,1)?)?.to_owned())?.into()
                }
                _=>return Ok(None),
            };
            return Ok(Some(result));
        }
        if m.class==super::FORMATTED&&m.name=="<init>"{
            self.init_command(this,args,false)?;
            self.put(this,"formatStrings",arg(args,1)?)?;
            return Ok(Some(Null));
        }
        if matches!(m.name,"buildCommand"|"execute")&&self.vm.heap.class(this).ok()==Some(super::FORMATTED){
            return self.alias_command(this,m.name,args).map(Some);
        }
        if m.name=="<init>"&&matches!(m.class,COMMAND|PLUGIN_COMMAND|"org/bukkit/command/defaults/BukkitCommand"){
            return self.init_command(this,args,m.class==PLUGIN_COMMAND).map(Some);
        }
        if this==Null||self.vm.heap.class(this)?!=PLUGIN_COMMAND&&self.field(this,"commandName")==Null{return Ok(None);}
        let result=match m.name{
            "getName"=>if self.field(this,"commandName")!=Null{self.field(this,"commandName")}else{self.string(self.text(this)?.to_owned())?},
            "getLabel"=>self.field(this,"commandLabel"),
            "getPermissionMessage"=>self.field(this,"permission-message"),
            "permissionMessage" if args.is_empty()=>{
                let legacy=self.field(this,"permission-message");
                if legacy==Null{Null}else{
                    let text=self.text(legacy)?.to_owned();
                    self.component(crate::Message::legacy_with_hex(&text,'§','x'))?
                }
            }
            "permissionMessage"=>{
                let message=first()?;
                let legacy=if message==Null{Null}else{
                    let text=self.message(message)?.legacy_string('§','x',true,true);
                    self.string(text)?
                };
                self.put(this,"permission-message",legacy)?;
                Null
            }
            "getExecutor"|"getPlugin"|"getAliases"|"getPermission"|"getUsage"|"getDescription"|"getTabCompleter"=>{
                let value=self.field(this,&m.name[3..].to_ascii_lowercase());
                if value==Null&&matches!(m.name,"getDescription"|"getUsage"){self.string("")?}else{value}
            }
            "setExecutor"|"setTabCompleter"|"setPermissionMessage"|"setPermission"|"setDescription"|"setUsage"|"setAliases"=>{
                let key=if m.name=="setPermissionMessage"{"permission-message".into()}else{m.name[3..].to_ascii_lowercase()};
                let value=if key=="executor"&&first()?==Null{self.field(this,"plugin")}else{first()?};
                self.put(this,&key,value)?;
                if m.name=="setPermission"{self.refresh_commands();}
                if m.result()=="V"{Null}else{this}
            }
            "setName"|"setLabel"|"isRegistered"=>{
                let registered=self.vm.bindings.commands.values().any(|c|c.object==this);
                if m.name=="isRegistered"{registered.into()}else{
                    if !registered{self.put(this,if m.name=="setName"{"commandName"}else{"commandLabel"},first()?)?;}
                    (!registered).into()
                }
            }
            "register"=>self.dynamic_register(&self.vm.plugins[self.owner].info.name.clone(),None,this)?.into(),
            "unregister"=>{
                let n=self.vm.bindings.commands.len();
                self.vm.bindings.commands.retain(|_,c|c.object!=this);
                let changed=n!=self.vm.bindings.commands.len();
                if changed { self.register_brigadier()?; }
                if changed{self.refresh_commands();}
                changed.into()
            }
            "testPermission"|"testPermissionSilent"=>{
                let from=self.as_sender(first()?).ok_or_else(Fault::null)?;
                let allowed=if m.name=="testPermission"{self.can_execute(this,from)?}else{self.has_command_permission(this,from)?};
                if !allowed&&m.name=="testPermission"{
                    let message=self.text(self.field(this,"permission-message")).unwrap_or("You do not have permission to use this command.").to_owned();
                    self.server_mut()?.send(from,&message);
                }
                allowed.into()
            }
            "tabComplete"=>self.list(Vec::new())?,
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
