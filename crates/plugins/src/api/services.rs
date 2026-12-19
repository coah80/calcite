use crate::java::arg;
use crate::vm::{Data, Execution, Member, Result, Value};

pub(super) const MANAGER: &str = "org/bukkit/plugin/ServicesManager";
pub(super) const REGISTRATION: &str = "org/bukkit/plugin/RegisteredServiceProvider";
pub(super) const PRIORITY: [&str; 5] = ["Lowest", "Low", "Normal", "High", "Highest"];

pub(super) struct Registration {
    pub owner: usize,
    pub object: Value,
    service: String,
    rank: usize,
}

impl Execution<'_> {
    pub(crate) fn provides_service(&self,owner:usize,receiver:Value)->bool{
        self.vm.bindings.services.iter().any(|entry|entry.owner==owner&&self.field(entry.object,"provider")==receiver)
    }

    pub(super) fn services(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (MANAGER, "register") => {
                let service = self.text(first()?)?.to_owned();
                let provider = arg(args, 1)?;
                let plugin = arg(args, 2)?;
                let priority = arg(args, 3)?;
                let owner = self.module(plugin);
                let rank = PRIORITY.iter().position(|p| self.text(priority).ok() == Some(*p)).unwrap_or(2);
                let object = self.allocate(REGISTRATION, Data::Empty)?;
                self.put(object, "service", first()?)?;
                self.put(object, "provider", provider)?;
                self.put(object, "priority", priority)?;
                self.put(object, "plugin", plugin)?;
                let registrations = &mut self.vm.bindings.services;
                let index = registrations.partition_point(|r| r.rank >= rank);
                registrations.insert(index, Registration { object, owner, rank, service });
                self.service_event(object, "org/bukkit/event/server/ServiceRegisterEvent")?;
                Null
            }
            (MANAGER, "getRegistration" | "load" | "isProvidedFor") => {
                let service = self.text(first()?)?.to_owned();
                let entry = self.vm.bindings.services.iter().find(|r| r.service == service).map(|r| r.object);
                let entry = if entry.is_some() { entry } else { self.bundled_service(&service)? };
                match m.name {
                    "load" => entry.map_or(Null, |r| self.field(r, "provider")),
                    "isProvidedFor" => entry.is_some().into(),
                    _ => entry.unwrap_or(Null),
                }
            }
            (MANAGER, "getRegistrations") => {
                let value = first()?;
                let plugin = self.is_plugin(value);
                let items = self.vm.bindings.services.iter().filter(|s| {
                    if plugin { s.owner == self.module(value) }
                    else { self.text(value).ok() == Some(s.service.as_str()) }
                }).map(|s| s.object).collect();
                self.list(items)?
            }
            (MANAGER, "getKnownServices") => {
                let mut services = Vec::new();
                for r in &self.vm.bindings.services {
                    let service = self.field(r.object, "service");
                    if !services.contains(&service) { services.push(service); }
                }
                self.set(services)?
            }
            (MANAGER, "unregisterAll" | "unregister") => {
                let value = first()?;
                let registrations = std::mem::take(&mut self.vm.bindings.services);
                let mut removed = Vec::new();
                for entry in registrations {
                    let provider = self.field(entry.object, "provider");
                    let remove = if m.name == "unregisterAll" {
                        self.module(value) == entry.owner
                    } else if args.len() > 1 {
                        self.text(value).ok() == Some(entry.service.as_str()) && provider == args[1]
                    } else { provider == value };
                    if remove { removed.push(entry.object); } else { self.vm.bindings.services.push(entry); }
                }
                for object in removed {
                    self.service_event(object, "org/bukkit/event/server/ServiceUnregisterEvent")?;
                }
                Null
            }
            (REGISTRATION, "getService" | "getPlugin" | "getProvider" | "getPriority") =>
                self.field(this, &m.name[3..].to_ascii_lowercase()),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn service_event(&mut self, registration: Value, class: &str) -> Result<()> {
        if self.vm.listens(class) {
            let event = self.allocate(class, Data::Empty)?;
            self.put(event, "provider", registration)?;
            self.fire(event)?;
        }
        Ok(())
    }
}
