use super::PAPER_META;
use crate::{DataPack, PackResource};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};

pub(super) const TYPES: &str = "io/papermc/paper/plugin/lifecycle/event/types/LifecycleEvents";
pub(super) const REGISTRY_EVENTS:&str="io/papermc/paper/registry/event/RegistryEvents";
pub(super) const PROVIDER_TYPE:&str="io/papermc/paper/registry/event/RegistryEventProvider";
const TAGS:&str="io/papermc/paper/plugin/lifecycle/event/types/TagEventTypeProvider";
const MANAGER: &str = "io/papermc/paper/plugin/lifecycle/event/LifecycleEventManager";
pub(super) const REGISTRAR_EVENT: &str = "io/papermc/paper/plugin/lifecycle/event/registrar/RegistrarEvent";
pub(super) const RELOADABLE: &str = "io/papermc/paper/plugin/lifecycle/event/registrar/ReloadableRegistrarEvent";
const REGISTRAR: &str = "io/papermc/paper/datapack/DatapackRegistrar";
pub(super) const CAUSE:&str="io/papermc/paper/plugin/lifecycle/event/registrar/ReloadableRegistrarEvent$Cause";
use super::brigadier::COMMANDS;
const CONTEXT: &str = "io/papermc/paper/plugin/bootstrap/BootstrapContext";
const PROVIDER: &str = "io/papermc/paper/plugin/bootstrap/PluginProviderContext";
const OWNER: &str = "io/papermc/paper/plugin/lifecycle/event/LifecycleEventOwner";

const TYPE:&str="io/papermc/paper/plugin/lifecycle/event/types/LifecycleEventType";
const PRIORITIZABLE:&str="io/papermc/paper/plugin/lifecycle/event/types/LifecycleEventType$Prioritizable";
const CONFIG:&str="io/papermc/paper/plugin/lifecycle/event/handler/configuration/LifecycleEventHandlerConfiguration";
const PRIORITIZED:&str="io/papermc/paper/plugin/lifecycle/event/handler/configuration/PrioritizedLifecycleEventHandlerConfiguration";

pub(super) fn native(name:&str)->bool{
    matches!(name,TAGS|REGISTRY_EVENTS|PROVIDER_TYPE|TYPES|MANAGER|REGISTRAR_EVENT|RELOADABLE|REGISTRAR|COMMANDS|CONTEXT|PROVIDER|OWNER|TYPE|PRIORITIZABLE|CONFIG|PRIORITIZED)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(PRIORITIZABLE,TYPE)|(PRIORITIZED,CONFIG)|(CONTEXT,PROVIDER)|(RELOADABLE,REGISTRAR_EVENT)|(CONTEXT,OWNER))
        ||target==OWNER&&matches!(name,super::JAVA_PLUGIN|super::PLUGIN|"org/bukkit/plugin/PluginBase")
}

pub(super) struct Handler {
    priority:Option<i32>,
    pub owner: usize,
    pub kind: String,
    pub handler: Value,
}

impl Execution<'_> {
    pub(super) fn reload_data(&mut self)->Result<()>{
        if self.vm.bindings.reloading||self.vm.bindings.registrar.is_some(){
            return Err(Fault::new("java/lang/IllegalStateException","recursive data reload"));
        }
        if !self.server_mut()?.reload_data(){return Err(Fault::new("java/lang/IllegalStateException","failed to reload game data"));}
        self.vm.bindings.reloading=true;
        let owners=self.vm.activation_order.clone();
        let result=owners.into_iter().try_for_each(|owner|self.as_plugin(owner,|exec|exec.reload_registrar(owner)));
        self.vm.bindings.reloading=false;
        result
    }

    pub(super) fn reload_registrar(&mut self,owner:usize)->Result<()>{
        if !self.vm.bindings.lifecycle.iter().any(|h|h.owner==owner&&h.kind=="COMMANDS"){return Ok(());}
        let previous=self.vm.bindings.commands.clone();
        self.vm.heap.retain(&previous.values().map(|v|v.object).collect::<Vec<_>>());
        let heap=&self.vm.heap;
        self.vm.bindings.commands.retain(|_,command|{
            command.owner!=owner||!heap.object(command.object).ok().and_then(|v|v.get("reloadable")).is_some_and(Value::truth)
        });
        if let Err(error)=self.fire_registrar("COMMANDS",true){
            self.vm.bindings.commands=previous;
            return Err(error);
        }
        self.refresh_commands();
        Ok(())
    }

    pub(crate) fn fire_lifecycle(&mut self, kind: &str) -> Result<()> {
        self.fire_registrar(kind,false)
    }

    fn fire_registrar(&mut self, kind: &str,reload:bool) -> Result<()> {
        let handlers = self.vm.bindings.lifecycle.iter()
            .filter(|h| h.owner == self.owner && h.kind == kind)
            .map(|h| h.handler)
            .collect::<Vec<_>>();
        if handlers.is_empty() {
            return Ok(());
        }
        let class = match kind {
            "DATAPACK_DISCOVERY" => REGISTRAR,
            "COMMANDS" => COMMANDS,
            _ => return Err(Fault::invalid(format!("unknown lifecycle event {kind}"))),
        };
        let registrar = self.allocate(class, Data::Empty)?;
        let event = self.allocate(if class == COMMANDS { RELOADABLE } else { REGISTRAR_EVENT }, Data::Empty)?;
        self.put(event, "registrar", registrar)?;
        let cause=self.enum_value(CAUSE,if reload{"RELOAD"}else{"INITIAL"})?;
        self.put(event,"cause",cause)?;
        let previous=self.vm.bindings.registrar.replace(self.owner);
        let result=handlers.into_iter().try_for_each(|handler|{
            self.virtual_call(handler,"run","(Lio/papermc/paper/plugin/lifecycle/event/LifecycleEvent;)V",&[event]).map(|_|())
        });
        self.vm.bindings.registrar=previous;
        if class==COMMANDS{self.put(registrar,"invalid",true.into())?;}
        result
    }

    pub(super) fn lifecycle_api(
        &mut self, m: Member<'_>, this: Value, args: &[Value], plugin: bool,
    ) -> Result<Option<Value>> {
        let value = match (m.class, m.name) {
            ("io/papermc/paper/plugin/bootstrap/PluginBootstrap", "createPlugin") => {
                self.default_plugin(&self.vm.plugins[self.owner].info.main.clone())?
            }
            (_, "getLifecycleManager") if plugin || matches!(m.class, CONTEXT | PROVIDER | OWNER) =>
                self.allocate(MANAGER, Data::Empty)?,
            (CONTEXT | PROVIDER, "getConfiguration" | "getPluginMeta") => self.allocate(PAPER_META, Data::Empty)?,
            (CONTEXT | PROVIDER, "getDataDirectory" | "getPluginSource") => {
                let path = if m.name == "getDataDirectory" {
                    &self.vm.plugins[self.owner].data_dir
                } else {
                    &self.vm.classes.loaders[self.owner].jar.path
                };
                self.allocate("java/nio/file/Path", Data::Text(path.to_string_lossy().into_owned()))?
            }
            (CONTEXT | PROVIDER, "getLogger") => {
                let ty = reference_type(m.result()).ok_or_else(|| Fault::missing(&m))?;
                self.named(ty, &self.vm.plugins[self.owner].info.name.clone())?
            }
            (TAGS,"preFlatten"|"postFlatten")|(REGISTRY_EVENTS|PROVIDER_TYPE,"compose"|"freeze"|"entryAdd")=>{
                let registry=if m.class==PROVIDER_TYPE{this}else{arg(args,0)?};
                self.named(PRIORITIZABLE,&format!("{}:{}",m.name,self.text(registry)?))?
            }
            (TYPE|PRIORITIZABLE,"name")=>self.string(self.text(this)?.to_owned())?,
            (TYPE|PRIORITIZABLE,"newHandler")=>{
                let config=self.new_object(if self.vm.heap.class(this)?==PRIORITIZABLE{PRIORITIZED}else{CONFIG})?;
                self.put(config,"type",this)?;
                self.put(config,"handler",arg(args,0)?)?;
                self.put(config,"priority",Value::Int(0))?;
                config
            }
            (PRIORITIZED,"priority"|"monitor")=>{
                let priority=if m.name=="monitor"{Value::Null}else{arg(args,0)?};
                self.put(this,"priority",priority)?;
                this
            }
            (MANAGER, "registerEventHandler") => {
                let first=arg(args,0)?;
                let (event,handler,priority)=if args.len()==1{
                    (self.field(first,"type"),self.field(first,"handler"),self.field(first,"priority").int().ok())
                }else{(first,arg(args,1)?,Some(0))};
                let kind = self.text(event)?.to_owned();
                if handler==Value::Null{return Err(Fault::null());}
                let registrations=&mut self.vm.bindings.lifecycle;
                if registrations.len()>=4096{return Err(Fault::invalid("too many lifecycle event handlers"));}
                let order=|p:Option<i32>|(p.is_none(),p.unwrap_or_default());
                let index=registrations.partition_point(|h|order(h.priority)<=order(priority));
                registrations.insert(index, Handler { owner: self.owner, kind, handler,priority });
                Value::Null
            }
            (RELOADABLE, "cause")=>self.field(this,"cause"),
            (REGISTRAR_EVENT | RELOADABLE, "registrar") => self.field(this, "registrar"),
            (REGISTRAR, "discoverPack") if args.len() == 2 => {
                let path = self.field(args[0], "resource");
                let id = self.text(args[1])?.to_owned();
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
                    return Err(Fault::new("java/lang/IllegalArgumentException", "invalid data pack id"));
                }
                let (path, archive) = if path == Value::Null {
                    let requested = std::path::Path::new(self.text(args[0])?);
                    let path = self.file_path(args[0]).or_else(|error| {
                        (0..self.vm.plugins.len())
                            .filter(|&dep| self.vm.requires_classpath(self.principal, dep))
                            .find_map(|dep| self.private_path(dep, requested).ok())
                            .ok_or(error)
                    })?;
                    if !path.exists() {
                        return Ok(Some(Value::Null));
                    }
                    (path, None)
                } else {
                    let prefix = format!("{}/", self.text(path)?.trim_matches('/'));
                    let jar = &self.vm.classes.loaders[self.owner].jar;
                    let Some(bytes) = jar.read(&format!("{prefix}pack.mcmeta")).map_err(Fault::invalid)? else {
                        return Ok(Some(Value::Null));
                    };
                    let metadata = String::from_utf8(bytes).map_err(|e| Fault::invalid(e.to_string()))?;
                    (jar.path.clone(), Some(PackResource { prefix, metadata }))
                };
                let plugin = &mut self.vm.plugins[self.owner];
                let id = format!("{}/{}", plugin.info.name.to_ascii_lowercase(), id);
                let pack = DataPack { id: id.clone(), path, archive };
                plugin.data_packs.push(pack);
                self.allocate("io/papermc/paper/datapack/DiscoveredDatapack", Data::Text(id))?
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
