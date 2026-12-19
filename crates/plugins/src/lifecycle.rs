use std::path::Path;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::manifest::{self, Candidate, text};
use crate::vm::{Data, Execution, Fault, Loader, Member, Result, Value};
use crate::{DataPack, Environment, Log, Platform, Plugin, Plugins, Server};

impl Plugins {
    pub(crate) fn requires_classpath(&self,plugin:usize,dependency:usize)->bool{
        self.joins_classpath(plugin,dependency,true)
    }

    pub(crate) fn joins_classpath(&self,plugin:usize,dependency:usize,required:bool)->bool{
        self.plugins[plugin].info.dependencies.iter().any(|dep| {
            (dep.required||!required) && dep.classpath && self.names.get(&self.plugins[plugin].info.platform.key(&dep.name))==Some(&dependency)
        })
    }

    pub fn bootstrap(directory: &Path, environment: Environment) -> std::io::Result<Self> {
        let mut errors = Vec::new();
        let candidates = manifest::discover(directory, &mut errors)?;
        for error in errors {
            (environment.log)(Log::Error, &format!("Plugin loader: {error}"));
        }
        let mut vm = Self {
            environment,
            plugins: Vec::new(),
            names: Default::default(),
            classes: Default::default(),
            heap: Default::default(),
            patterns: Default::default(),
            network: crate::java::Network::new(directory,environment.log),
            databases:Default::default(),
            open_files:Vec::new(),
            bindings: Default::default(),
            visible_worlds:0,
            activation_order:Vec::new(),
            stopping: false,
            working_directory:std::env::current_dir().ok().map(|path|path.to_string_lossy().into_owned()),
        };
        if !candidates.is_empty(){vm.classes.entities=crate::api::entities::EntityTypes::new(environment);}
        let mut counts=std::collections::HashMap::new();
        for candidate in &candidates{*counts.entry(candidate.info.name.to_ascii_lowercase()).or_insert(0usize)+=1;}
        for Candidate { jar, info } in candidates {
            let collision=info.platform.proxy()&&counts[&info.name.to_ascii_lowercase()]>1;
            let policy_name=if collision{info.platform.key(&info.name)}else{info.name.clone()};
            let data_dir=if collision{directory.join(format!(".{}",policy_name.replace(':',"-")))}else{directory.join(&info.name)};
            vm.plugins.push(Plugin { info, data_dir,policy_name, instance: Value::Null, bootstrapper: Value::Null, context: Value::Null,
                delete_on_exit: Vec::new(),shutdown_hooks:Vec::new(),drivers:Vec::new(),login_timeout:0,properties:Value::Null,data_packs: Vec::new(), loaded: false, enabled: false });
            vm.classes.loaders.push(Loader::new(jar));
        }
        vm.names = manifest::providers(&vm.plugins.iter().map(|p| &p.info).collect::<Vec<_>>());
        for (i, plugin) in vm.plugins.iter().enumerate() {
            let loader = &mut vm.classes.loaders[i];
            for dep in &plugin.info.dependencies {
                if dep.classpath && let Some(id) = vm.names.get(&plugin.info.platform.key(&dep.name)) {
                    loader.imports.push(*id);
                }
            }
            if plugin.info.platform == Platform::Bukkit {
                let group:Vec<_>=(0..vm.plugins.len())
                    .filter(|&j| j!=i&&vm.plugins[j].info.platform==Platform::Bukkit&&!loader.imports.contains(&j)).collect();
                loader.imports.extend(group);
            }
        }
        for id in 0..vm.plugins.len() {
            let loaded = vm.attempt(None, id, "bootstrap", |exec| exec.bootstrap()).is_some();
            vm.plugins[id].loaded = loaded;
            if !loaded { vm.release(id); }
        }
        vm.collect();
        Ok(vm)
    }

    pub fn packs(&self) -> Vec<DataPack> {
        self.plugins.iter().flat_map(|p| p.data_packs.iter().cloned()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    fn available(&mut self,id:usize,enabling:bool)->bool{
        if !self.plugins[id].loaded{return false;}
            let info = &self.plugins[id].info;
            if let Some(dep) = info.dependencies.iter().find(|dep| {
                dep.required && self.names.get(&info.platform.key(&dep.name)).is_none_or(|&index| {
                    !self.plugins[index].loaded || enabling && index < id && !self.plugins[index].enabled
                })
            }) {
                (self.environment.log)(Log::Error, &format!("[{}] requires unavailable plugin {}", info.name, dep.name));
                self.release(id);
                return false;
            }
        true
    }

    pub fn enable(&mut self, server: &mut dyn Server) {
        self.load_plugins(server,false);
        let mut early:Vec<_>=self.plugins.iter().map(|plugin|plugin.info.metadata["load"]=="STARTUP").collect();
        for id in (0..early.len()).rev(){
            if !early[id]{continue;}
            for dependency in &self.plugins[id].info.dependencies{
                if dependency.required && dependency.order==manifest::Order::Before
                    && let Some(&required)=self.names.get(&self.plugins[id].info.platform.key(&dependency.name)){
                    early[required]=true;
                }
            }
        }
        self.enable_phase(server,Some((&early,true)));
        let count=server.world_count();
        for index in 0..count {
            self.visible_worlds=index+1;
            self.world_event(server,index,"org/bukkit/event/world/WorldInitEvent");
        }
        self.visible_worlds=usize::MAX;
        for index in 0..count { self.world_event(server,index,"org/bukkit/event/world/WorldLoadEvent"); }
        self.enable_phase(server,Some((&early,false)));
        self.server_load(server,false);
        self.load_plugins(server,true);
        self.enable_phase(server,None);
        self.collect();
    }

    fn load_plugins(&mut self,server:&mut dyn Server,proxy:bool){
        for stage in ["construction","load"]{
            for id in 0..self.plugins.len(){
                if self.plugins[id].info.platform.proxy()!=proxy||!self.available(id,false){continue;}
                let loaded=self.attempt(Some(server),id,stage,|exec|{
                    if stage=="construction"{exec.create_instance()}
                    else if exec.vm.plugins[id].info.platform.base().is_none(){Ok(())}
                    else{exec.lifecycle("onLoad")}
                }).is_some();
                self.plugins[id].loaded=loaded;
                if !loaded{self.release(id);}
            }
        }
    }

    fn enable_phase(&mut self,server:&mut dyn Server,backend:Option<(&[bool],bool)>){
        for id in 0..self.plugins.len() {
            if self.plugins[id].info.platform.proxy()!=backend.is_none(){continue;}
            if let Some((early,startup))=backend&&early[id]!=startup{continue;}
            if !self.available(id,true){continue;}
            if self.attempt(Some(server),id,"enable",|exec|exec.change_enabled(id,true)).is_none()
                ||!self.plugins[id].enabled {
                self.release(id);
                continue;
            }
            if !self.plugins[id].info.platform.proxy(){self.plugin_event(server, id, "org/bukkit/event/server/PluginEnableEvent");}
            let info = &self.plugins[id].info;
            (self.environment.log)(Log::Info, &format!("Enabled {} v{} ({:?})", info.name, info.version, info.platform));
            if self.heap.needs_gc(){self.collect();}
        }
    }

    pub fn enabled(&self) -> impl Iterator<Item = (&str, &str)> {
        self.plugins.iter().filter(|p| p.enabled).map(|p| (p.info.name.as_str(), p.info.version.as_str()))
    }

    pub fn disable(&mut self, server: &mut dyn Server) {
        self.stopping=true;
        let mut disabled=Vec::new();
        for id in std::mem::take(&mut self.activation_order).into_iter().rev() {
            if self.plugins[id].enabled {
                if !self.plugins[id].info.platform.proxy(){self.plugin_event(server, id, "org/bukkit/event/server/PluginDisableEvent");}
                self.attempt(Some(server),id,"disable",|exec|exec.change_enabled(id,false));
                for hook in std::mem::take(&mut self.plugins[id].shutdown_hooks) {
                    self.attempt(Some(server),id,"shutdown hook",|exec|exec.virtual_call(hook,"run","()V",&[]));
                }
                disabled.push(id);
            }
        }
        for id in disabled{self.release(id);}
        calcite_physics::shape_fields::BAMBOO_COLLISION.set(None);
        calcite_physics::shape_fields::DRIP_SPACE.set(None);
    }

    fn release(&mut self, owner: usize) {
        self.activation_order.retain(|&id|id!=owner);
        let plugin = &mut self.plugins[owner];
        plugin.enabled = false;
        plugin.loaded = false;
        plugin.instance = Value::Null;
        self.bindings.remove(owner);
        self.network.remove(owner);
        self.heap.cleanables.retain(|_,plugin|*plugin!=owner);
        self.databases.close(owner);
        plugin.bootstrapper = Value::Null;
        plugin.context = Value::Null;
        plugin.data_packs.clear();
        plugin.shutdown_hooks.clear();
        plugin.drivers.clear();
        self.classes.release(owner);
        self.clean_temporary_files(owner);
    }

    pub(crate) fn attempt<T>(
        &mut self, server: Option<&mut dyn Server>, id: usize, stage: &str,
        callback: impl FnOnce(&mut Execution<'_>) -> Result<T>,
    ) -> Option<T> {
        let Some(server)=server else{return self.attempt_once(None,id,stage,callback)};
        let result=self.attempt_once(Some(&mut *server),id,stage,callback);
        self.run_immediate(server);
        result
    }

    pub(crate) fn attempt_once<T>(
        &mut self, server: Option<&mut dyn Server>, id: usize, stage: &str,
        callback: impl FnOnce(&mut Execution<'_>) -> Result<T>,
    ) -> Option<T> {
        let scope=self.heap.scope();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut exec = match server {
                Some(server) => Execution::new(self, Some(server), id),
                None => Execution::new(self, None, id),
            };
            if matches!(stage,"bootstrap"|"construction"|"load"|"enable"|"disable"|"org/bukkit/event/world/WorldInitEvent"|"org/bukkit/event/world/WorldLoadEvent") {exec.allow_lifecycle_work();}
            if stage=="org/bukkit/event/server/ServerLoadEvent"{exec.allow_server_load_work();}
            callback(&mut exec).map_err(|mut fault|{
                if fault.object!=Value::Null
                    &&let Ok(Some(message))=exec.override_call(fault.object,"getMessage","()Ljava/lang/String;",&[])
                    &&let Ok(text)=exec.text(message){
                    fault.message=text.to_owned();
                }
                fault
            })
        }));
        self.heap.leave(scope);
        let problem = match result {
            Ok(Ok(value)) => return Some(value),
            Ok(Err(error)) => error.to_string(),
            Err(error) => error.downcast_ref::<String>().cloned().unwrap_or_else(||
                error.downcast_ref::<&str>().copied().unwrap_or("interpreter panic").to_owned()),
        };
        (self.environment.log)(Log::Error, &format!("[{}] {stage} failed: {problem}", self.plugins[id].info.name));
        None
    }

    pub(crate) fn collect(&mut self) {
        let mut roots: Vec<_> = self.plugins.iter().flat_map(|p| [p.instance,p.bootstrapper,p.context,p.properties]).collect();
        roots.extend(self.plugins.iter().flat_map(|p|p.shutdown_hooks.iter().chain(&p.drivers).copied()));
        self.bindings.roots(&mut roots);
        self.network.roots(&mut roots);
        for loader in &self.classes.loaders {
            roots.push(loader.instance);
            roots.extend(loader.libraries.iter().map(|(_, source)| *source));
        }
        for class in &self.classes.runtime {
            roots.extend(class.statics.values().copied());
        }
        self.heap.collect(roots);
    }
}

impl Execution<'_> {
    pub(crate) fn construct(&mut self, name: &str) -> Result<Value> {
        self.vm.classes.required(self.owner, name)?;
        let value = self.new_object(name)?;
        self.invoke(Member::new(name, "<init>", "()V"), Some(value), &[], true)?;
        Ok(value)
    }

    fn bootstrap(&mut self) -> Result<()> {
        self.platform_libraries()?;
        let info = &self.vm.plugins[self.owner].info;
        if info.platform.proxy(){return Ok(());}
        let loader = text(&info.metadata["loader"]).or_else(|| text(&info.metadata["paper-plugin-loader"]));
        let bootstrapper = text(&info.metadata["bootstrapper"]);
        self.setup_classpath(loader)?;
        if let Some(bootstrapper) = bootstrapper {
            let name = bootstrapper.replace('.', "/");
            let bootstrap = self.construct(&name)?;
            let context = self.allocate("io/papermc/paper/plugin/bootstrap/BootstrapContext", Data::Empty)?;
            self.virtual_call(bootstrap, "bootstrap", "(Lio/papermc/paper/plugin/bootstrap/BootstrapContext;)V",
                &[context])?;
            self.vm.plugins[self.owner].bootstrapper = bootstrap;
            self.vm.plugins[self.owner].context = context;
            self.fire_lifecycle("DATAPACK_DISCOVERY")?;
        }
        Ok(())
    }

    fn create_instance(&mut self) -> Result<()> {
        let plugin = &self.vm.plugins[self.owner];
        let platform = plugin.info.platform;
        let main = plugin.info.main.clone();
        let bootstrap = plugin.bootstrapper;
        let context = plugin.context;
        let mut instance = None;
        if bootstrap != Value::Null {
            let name = self.vm.heap.class(bootstrap)?.to_owned();
            let desc = "(Lio/papermc/paper/plugin/bootstrap/PluginProviderContext;)Lorg/bukkit/plugin/java/JavaPlugin;";
            let factory = Member::new(&name, "createPlugin", desc);
            if self.vm.classes.resolve(self.owner, &name, factory)?.is_some() {
                instance = Some(self.invoke(factory, Some(bootstrap), &[context], false)?);
            }
        }
        let plugin = match instance {
            Some(value) => value,
            None if platform==Platform::Velocity=>self.velocity_plugin(&main)?,
            None if platform==Platform::Sponge=>crate::sponge::construct(self,&main)?,
            None => self.default_plugin(&main)?,
        };
        if let Some(base) = platform.base() && !self.is_instance(plugin, base)? {
            return Err(Fault::invalid("entry point returned an invalid plugin"));
        }
        self.vm.plugins[self.owner].instance = plugin;
        Ok(())
    }

    pub(crate) fn default_plugin(&mut self, main: &str) -> Result<Value> {
        if let Some(base) = self.vm.plugins[self.owner].info.platform.base()
            && !self.vm.classes.is_a(self.owner, main, base)?
        {
            return Err(Fault::invalid(format!("{main} does not extend {base}")));
        }
        self.construct(main)
    }

    pub(crate) fn change_enabled(&mut self,id:usize,enabled:bool)->Result<()>{
        if self.vm.plugins[id].enabled==enabled{return Ok(());}
        if enabled&&(!self.vm.plugins[id].loaded||self.vm.stopping){
            return Err(Fault::new("java/lang/IllegalStateException","cannot enable plugin"));
        }
        if !enabled{self.close_owned_inventories(id)?;}
        self.vm.plugins[id].enabled=enabled;
        if enabled{self.vm.activation_order.push(id);}
        let result=self.as_plugin(id,|exec|match exec.vm.plugins[id].info.platform{
            Platform::Velocity=>exec.velocity_lifecycle(enabled),
            Platform::Sponge=>crate::sponge::lifecycle(exec,enabled),
            Platform::Waterfall=>exec.lifecycle(if enabled{"onEnable"}else{"onDisable"}),
            _ if enabled=>{
            exec.register_permissions().and_then(|_|exec.register_commands()).and_then(|_|exec.lifecycle("onEnable")).and_then(|_|exec.fire_lifecycle("COMMANDS"))
            }
            _=>exec.lifecycle("onDisable").and_then(|_|exec.flush_saved_data())
        });
        if !enabled||result.is_err(){
            self.vm.activation_order.retain(|&index|index!=id);
            self.vm.plugins[id].enabled=false;
            if let Some(server) = self.server.as_deref_mut() {
                server.release_hidden(id);
            }
            self.vm.bindings.remove(id);
        }
        result
    }

    fn lifecycle(&mut self, method: &str) -> Result<()> {
        let plugin = self.vm.plugins[self.owner].instance;
        let class = self.vm.heap.class(plugin)?;
        let member = Member::new(class, method, "()V");
        if let Some((class, index)) = self.vm.classes.resolve(self.owner, class, member)? {
            self.execute(&class, index, plugin, &[])?;
        }
        Ok(())
    }
}
