use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const LOADER: &str = "java/util/ServiceLoader";
pub(super) const PROVIDER: &str = "java/util/ServiceLoader$Provider";

pub(super) const ITERATOR:&str="java/util/ServiceLoader$3";

fn error(detail: impl Into<String>) -> Fault {
    Fault::new("java/util/ServiceConfigurationError", detail)
}

impl Execution<'_> {
    fn load_providers(&mut self, loader: Value) -> Result<()> {
        let service = self.field(loader, "service");
        let id = self.object(loader)?.owner;
        let name = self.text(service)?.to_owned();
        let path = format!("META-INF/services/{}", name.replace('/', "."));
        let mut classes = Vec::new();
        let source = &self.vm.classes.loaders[id];
        for owner in std::iter::once(id).chain(source.imports.iter().copied()) {
            for archive in self.vm.classes.loaders[owner].archives() {
            let Some(bytes) = archive.read(&path).map_err(error)? else { continue };
            let file = std::str::from_utf8(&bytes).map_err(|_| error("invalid provider configuration"))?;
            for line in file.lines() {
                let class = line.split('#').next().unwrap_or_default().trim().replace('.', "/");
                if class.is_empty() || classes.contains(&class) { continue; }
                if classes.len() >= 4096 { return Err(error("too many service providers")); }
                classes.push(class);
            }
            }
        }
        let mut providers = Vec::with_capacity(classes.len());
        for class in classes {
            if !self.vm.classes.is_a(id, &class, &name)? {
                return Err(error(format!("{class} does not implement {name}")));
            }
            let provider = self.vm.heap.allocate(id, PROVIDER, Data::Text(class))?;
            providers.push(provider);
        }
        let values=self.list(providers)?;
        self.put(loader,"providers",values)?;
        Ok(())
    }

    fn service_instance(&mut self, provider: Value) -> Result<Value> { 
        let instance = self.field(provider, "instance");
        if instance != Value::Null { return Ok(instance); }
        let instance=self.create_provider(provider)?;
        self.put(provider,"instance",instance)?;
        Ok(instance)
    }

    fn create_provider(&mut self,provider:Value)->Result<Value>{
        let name = self.text(provider)?.to_owned();
        let owner = self.object(provider)?.owner;
        self.in_loader(owner,|exec|exec.construct(&name))
            .map_err(|cause|error(format!("{name} could not be instantiated: {cause}")))
    }

    pub(super) fn service_loader(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let class=match self.vm.heap.class(this).unwrap_or(m.class){
            name @ (LOADER|ITERATOR|PROVIDER)=>name,
            _=>m.class,
        };
        let values=self.field(this,"providers");
        let result = match (class, m.name) {
            (LOADER, "load" | "loadInstalled") => {
                let service = arg(args, 0)?;
                let owner = args.get(1).and_then(|&loader| self.object(loader).ok()).map_or(self.owner, |o| o.owner);
                let loader = self.vm.heap.allocate(owner, LOADER, Data::Empty)?;
                self.put(loader, "service", service)?;
                self.load_providers(loader)?;
                loader
            }
            (LOADER, "reload") => { self.load_providers(this)?; Null }
            (LOADER, "findFirst") => {
                let provider = self.vm.heap.values(values)?.first().copied();
                let value = provider.map(|v| self.service_instance(v)).transpose()?.unwrap_or_default();
                self.boxed("java/util/Optional", value)?
            }
            (LOADER, "iterator") => {
                let iterator=self.new_object(ITERATOR)?;
                self.put(iterator,"source",this)?;
                self.put(iterator,"providers",values)?;
                iterator
            }
            (ITERATOR,"hasNext"|"next"|"forEachRemaining")=>{
                let loader=self.field(this,"source");
                loop{
                    if self.field(loader,"providers")!=values{return Err(Fault::new("java/util/ConcurrentModificationException","service loader reloaded"));}
                    let index=self.field(this,"cursor").int().unwrap_or_default();
                    let provider=self.vm.heap.values(values)?.get(index as usize).copied();
                    if m.name=="hasNext"{break provider.is_some().into();}
                    let Some(provider)=provider else{
                        if m.name=="forEachRemaining"{break Null;}
                        return Err(Fault::new("java/util/NoSuchElementException","no further providers"));
                    };
                    self.put(this,"cursor",Value::Int(index+1))?;
                    let item=self.service_instance(provider)?;
                    if m.name=="next"{break item;}
                    self.virtual_call(arg(args,0)?,"accept","(Ljava/lang/Object;)V",&[item])?;
                }
            }
            (ITERATOR,"remove")=>return Err(Fault::new("java/lang/UnsupportedOperationException","providers cannot be removed")),
            (LOADER, "stream") => self.value_stream("java/util/stream/Stream", self.vm.heap.values(values)?.to_vec())?,
            (PROVIDER, "type") => {
                let owner = self.object(this)?.owner;
                self.vm.heap.class_object(owner, &self.text(this)?.to_string())?
            }
            (PROVIDER, "get") => self.create_provider(this)?,
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
