use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const CONFIG: &str = "com/electronwill/nightconfig/core/file/CommentedFileConfig";
const BUILDER: &str = "com/electronwill/nightconfig/core/file/CommentedFileConfigBuilder";
const GENERIC: &str = "com/electronwill/nightconfig/core/file/GenericBuilder";
const FILE: &str = "com/electronwill/nightconfig/core/file/FileConfig";
const BASE: &str = "com/electronwill/nightconfig/core/Config";
const COMMENTED: &str = "com/electronwill/nightconfig/core/CommentedConfig";
const ENTRY: &str = "com/electronwill/nightconfig/core/CommentedConfig$Entry";
const READ: &str = "com/electronwill/nightconfig/core/UnmodifiableConfig";

pub(super) fn native(class: &str) -> bool {
    matches!(class, CONFIG | BUILDER | GENERIC | FILE | BASE | READ | COMMENTED | ENTRY)
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (CONFIG, FILE | BASE | READ | COMMENTED | "java/lang/AutoCloseable") | (BUILDER, GENERIC)
            | (COMMENTED, BASE | READ)
    )
}

fn toml_entries(output: &mut String, parent: &str, data: &serde_json::Value) {
    if let Some(entries) = data.as_object() {
        if !parent.is_empty() {
            output.push_str(&format!("[{}]\n", parent.trim_end_matches('.')));
        }
        for (key, value) in entries {
            if !value.is_object() && !value.is_null() {
                output.push_str(&format!("{} = {value}\n", serde_json::to_string(key).unwrap_or_default()));
            }
        }
        for (key, value) in entries {
            if value.is_object() {
                let name=serde_json::to_string(key).unwrap_or_default();
                toml_entries(output, &format!("{parent}{name}."), value);
            }
        }
    }
}

impl Execution<'_> {
    fn night_value(&mut self, root: Value, value: Value) -> Result<Value> {
        if self.pairs(value).is_err() { return Ok(value); }
        let section = self.new_object(COMMENTED)?;
        self.put(section, "data", value)?;
        self.put(section, "root", root)?;
        Ok(section)
    }

    fn night_save(&mut self, this: Value) -> Result<()> {
        let path = self.private_path(self.principal, &self.file_path(self.field(this, "path"))?)?;
        let json = self.encode_data(self.field(this, "data"))?;
        let mut output = String::new();
        if path.extension().is_some_and(|ext| ext == "toml") {
            toml_entries(&mut output, "", &json);
        } else {
            output = format!("{json:#}\n");
        }
        self.write_file(&path, output.as_bytes())
    }

    pub(super) fn night_config(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let root = match self.field(this, "root") { Null => this, root => root };
        let result = match (m.class, m.name) {
            (CONFIG | FILE, "builder") => {
                let builder = self.new_object(BUILDER)?;
                self.put(builder, "path", first()?)?;
                builder
            }
            (GENERIC | BUILDER, "defaultData" | "autosave" | "sync" | "preserveInsertionOrder") => {
                self.put(this, m.name, args.first().copied().unwrap_or(true.into()))?;
                this
            }
            (GENERIC | BUILDER, "build") => {
                let config = self.copy_object(this, CONFIG)?;
                let data = self.allocate("java/util/LinkedHashMap", Data::Map(Vec::new()))?;
                self.put(config, "data", data)?;
                config
            }
            (_, "load") => {
                let path = self.file_path(self.field(this, "path"))?;
                let default = self.field(this, "defaultData");
                let bytes = if path.try_exists()? {
                    self.read_file(&path)?
                } else if default != Null {
                    let stream =
                        self.virtual_call(default, "openStream", "()Ljava/io/InputStream;", &[])?;
                    let bytes = self.remaining_bytes(stream);
                    self.virtual_call(stream, "close", "()V", &[])?;
                    let bytes = bytes?;
                    self.write_file(&self.private_path(self.principal, &path)?, &bytes)?;
                    bytes
                } else {
                    Vec::new()
                };
                self.charge(bytes.len())?;
                let json = super::hocon::parse(&bytes).map_err(|e| {
                    Fault::new("com/electronwill/nightconfig/core/io/ParsingException", e)
                })?;
                let data = self.decode_data(json, "java/util/LinkedHashMap")?;
                self.put(this, "data", data)?;
                Null
            }
            (_, "save") => {
                self.night_save(this)?;
                Null
            }
            (_, "close") => {
                self.put(this, "autosave", false.into())?;
                Null
            }
            (ENTRY, "getKey") => self.field(this, "key"),
            (ENTRY, "getValue") => self.night_value(root, self.field(this, "value"))?,
            (_, "entrySet") => {
                let pairs = self.pairs(self.field(this, "data"))?.to_vec();
                let mut entries = Vec::with_capacity(pairs.len());
                for (key, value) in pairs {
                    let entry = self.new_object(ENTRY)?;
                    self.put(entry, "root", root)?;
                    self.put(entry, "key", key)?;
                    self.put(entry, "value", value)?;
                    entries.push(entry);
                }
                self.set(entries)?
            }
            (_, "get" | "getOrElse" | "getInt" | "getIntOrElse" | "set" | "contains" | "remove") => {
                let path = first()?;
                let parts = if self.is_instance(path, "java/util/List")? {
                    let items = self.iterable_items(path)?;
                    items.into_iter().map(|item| self.text(item).map(str::to_owned)).collect::<Result<Vec<_>>>()?
                } else {
                    self.text(path)?.split('.').map(str::to_owned).collect()
                };
                let mut parent = self.field(this, "data");
                let mut value = Null;
                for (index, part) in parts.iter().enumerate() {
                    let key = self.string(part.as_str())?;
                    if self.pairs(parent).is_err() {
                        value = Null;
                        break;
                    }
                    if matches!(m.name,"set"|"remove") && index + 1 == parts.len() {
                        value = if m.name == "remove" {
                            self.virtual_call(parent,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?
                        } else {
                            let item = arg(args, 1)?;
                            let item = if self.vm.heap.class(item).ok()==Some(COMMENTED) { self.field(item,"data") } else { item };
                            self.map_put(parent, key, item)?
                        };
                        if self.field(root, "autosave").truth() {
                            self.night_save(root)?;
                        }
                        break;
                    }
                    value = if let Some(i) = self.collection_index(parent, key)? {
                        self.pairs(parent)?[i].1
                    } else {
                        Null
                    };
                    if value == Null && m.name == "set" {
                        value = self.allocate("java/util/LinkedHashMap", Data::Map(Vec::new()))?;
                        self.map_put(parent, key, value)?;
                    }
                    parent = value;
                }
                match m.name {
                    "contains" => (value != Null).into(),
                    "getOrElse" | "getIntOrElse" if value == Null => arg(args, 1)?,
                    "getInt" | "getIntOrElse" => self.virtual_call(value, "intValue", "()I", &[])?,
                    _ => self.night_value(root, value)?,
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
