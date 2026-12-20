use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const RESOURCE_LOCATION:&str="net/minecraft/resources/ResourceLocation";
pub(crate) const IDENTIFIER:&str="net/minecraft/resources/Identifier";
pub(super) const CRAFT_KEY: &str = "org/bukkit/craftbukkit/util/CraftNamespacedKey";
pub(super) const KEY: &str = "org/bukkit/NamespacedKey";
pub(super) const ADVENTURE_KEY: &str = "net/kyori/adventure/key/Key";
pub(super) const BUILD_INFO: &str = "io/papermc/paper/ServerBuildInfo";

fn allowed(unit: u32, slash: bool) -> bool {
    char::from_u32(unit).is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit() ||
        matches!(c, '_' | '-' | '.') || slash && c == '/')
}

pub(super) fn valid(name: &str, slash: bool) -> bool {
    !name.is_empty() && name.chars().all(|c| allowed(u32::from(c), slash))
}

impl Execution<'_> {
    pub(super) fn key(&mut self, name: &str) -> Result<Value> {
        self.key_class(name,KEY)
    }

    pub(super) fn random_key(&mut self)->Result<Value>{
        let uuid=calcite_java_core::uuid::random_uuid().map_err(|e|Fault::invalid(e.to_string()))?;
        self.key(&format!("bukkit:{}",calcite_java_core::uuid::uuid_to_string(uuid)))
    }

    pub(super) fn key_class(&mut self,name:&str,class:&str)->Result<Value>{
        let (namespace, key) = name.split_once(':').unwrap_or(("minecraft", name));
        if !valid(namespace, false) || !valid(key, true) {
            return Err(Fault::new("java/lang/IllegalArgumentException", format!("invalid key {name}")));
        }
        self.allocate(class, Data::Text(format!("{namespace}:{key}")))
    }

    pub(super) fn keys(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (ADVENTURE_KEY, "parseableNamespace" | "parseableValue") => valid(self.text(first()?)?, m.name=="parseableValue").into(),
            (ADVENTURE_KEY, "allowedInNamespace" | "allowedInValue") => allowed(first()?.int()? as u32, m.name=="allowedInValue").into(),
            (ADVENTURE_KEY, "checkNamespace" | "checkValue") => {
                let slash = m.name=="checkValue";
                let invalid = self.text(first()?)?.encode_utf16().position(|unit| !allowed(u32::from(unit), slash));
                self.boxed("java/util/OptionalInt", invalid.map_or(Value::Null, |index| Value::Int(index as i32)))?
            }
            (CRAFT_KEY, "toResourceKey") => {
                let registry = self.text(self.field(first()?, "id"))?.to_owned();
                let key = self.text(arg(args, 1)?)?.to_owned();
                self.resource_key(&registry, &key)?
            }
            (CRAFT_KEY, "fromResourceKey") => {
                let id = self.text(self.field(first()?, "id"))?.to_owned();
                self.key(&id)?
            }
            (CRAFT_KEY, "toMinecraft" | "fromMinecraft" | "fromString") => {
                let class = if m.name=="toMinecraft"{IDENTIFIER}else{KEY};
                self.key_class(&self.text(first()?)?.to_owned(),class)?
            }
            (BUILD_INFO, "buildInfo") => self.named(BUILD_INFO, "Calcite")?,
            (BUILD_INFO, "brandName") => self.string("Calcite")?,
            (BUILD_INFO, "brandId") => self.key("calcite:calcite")?,
            (BUILD_INFO, "minecraftVersionId" | "minecraftVersionName") => self.string(self.vm.environment.version)?,
            (BUILD_INFO, "isBrandCompatible") => matches!(self.text(first()?)?, "calcite:calcite" | "papermc:paper").into(),
            (BUILD_INFO, "buildNumber") => self.boxed("java/util/OptionalInt", Value::Null)?,
            (BUILD_INFO, "gitBranch" | "gitCommit") => self.boxed("java/util/Optional", Value::Null)?,
            (BUILD_INFO, "asString") => self.string(format!("Calcite {}", self.vm.environment.version))?,
            (_, "value" | "namespace" | "getKey" | "getPath" | "getNamespace" | "asString" | "asMinimalString")
                if this != Value::Null => {
                let text = self.text(this)?;
                let (namespace, value) = text.split_once(':').unwrap_or(("minecraft", text));
                let output = match m.name {
                    "value" | "getKey" | "getPath" => value,
                    "getNamespace" | "namespace" => namespace,
                    "asMinimalString" if namespace == "minecraft" => value,
                    _ => text,
                };
                self.string(output.to_owned())?
            }
            (KEY|ADVENTURE_KEY, "key") if args.is_empty() && this != Value::Null => this,
            (KEY, "randomKey") => self.random_key()?,
            (_, "<init>" | "minecraft" | "key" | "fromString"|"parse"|"tryParse"|"fromNamespaceAndPath"|"withDefaultNamespace"|"tryBuild") => {
                let source = first()?;
                let name = if self.is_plugin(source) {
                    let namespace = self.vm.plugins[self.module(source)].info.name.to_ascii_lowercase();
                    format!("{namespace}:{}", self.text(arg(args, 1)?)?.to_ascii_lowercase())
                } else {
                    let input = self.text(source)?;
                    match args.get(1) {
                        Some(&v) if self.is_plugin(v) && !input.contains(':') => {
                            let namespace = self.vm.plugins[self.module(v)].info.name.to_ascii_lowercase();
                            format!("{namespace}:{input}")
                        }
                        Some(&v) if m.name != "fromString" && matches!(v, Value::Ref(_)) =>
                            format!("{input}:{}", self.text(v)?),
                        _ if input.starts_with(':') => format!("minecraft{input}"),
                        _ => input.to_owned(),
                    }
                };
                let class=if matches!(m.class,IDENTIFIER|RESOURCE_LOCATION){m.class}else{KEY};
                let key = match self.key_class(&name,class) {
                    Err(_) if matches!(m.name,"fromString"|"tryParse"|"tryBuild") => return Ok(Some(Value::Null)),
                    result => result?,
                };
                if m.name == "<init>" {
                    let data = std::mem::take(&mut self.object_mut(key)?.data);
                    self.object_mut(this)?.data = data;
                    Value::Null
                } else { key }
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
