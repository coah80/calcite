use std::path::{Path, PathBuf};

use serde_json::Value as Json;
use crate::Log;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const B_CONFIG:&str="net/md_5/bungee/config/Configuration";
pub(super) const B_YAML:&str="net/md_5/bungee/config/YamlConfiguration";
pub(super) const B_PROVIDER:&str="net/md_5/bungee/config/ConfigurationProvider";
pub(super) const B_JSON:&str="net/md_5/bungee/config/JsonConfiguration";
const YAML: &str = "org/bukkit/configuration/file/YamlConfiguration";
const FILE: &str = "org/bukkit/configuration/file/FileConfiguration";
const SECTION: &str = "org/bukkit/configuration/MemorySection";
const CONFIG: &str = "org/bukkit/configuration/MemoryConfiguration";
const DEFAULT: &str = "config.yml";

fn path_parts(path:&str)->impl Iterator<Item=&str>{
    path.split('.').filter(|part|!part.is_empty())
}

pub(crate) fn configuration_class(class:&str)->bool{
    matches!(class,YAML|FILE|CONFIG|SECTION|"org/bukkit/configuration/Configuration"|"org/bukkit/configuration/ConfigurationSection")
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    match target {
        "org/bukkit/configuration/ConfigurationSection" | SECTION => matches!(name, YAML | FILE | CONFIG | SECTION),
        "org/bukkit/configuration/Configuration" | CONFIG => matches!(name, YAML | FILE | CONFIG),
        B_PROVIDER=>matches!(name,B_YAML|B_JSON),
        FILE => name == YAML,
        _ => false,
    }
}

pub(super) fn config_error(error: impl ToString) -> Fault {
    Fault::new("org/bukkit/configuration/InvalidConfigurationException", error.to_string())
}

impl Execution<'_> {
    fn config_path(&self, owner: usize, relative: &str) -> Result<PathBuf> {
        self.private_path(owner, &self.vm.plugins[owner].data_dir.join(relative))
    }

    fn save_resource(&mut self, owner: usize, path: &str, replace: bool) -> Result<()> {
        let path = path.replace('\\', "/");
        let dest = self.config_path(owner, &path)?;
        if !replace && dest.exists() { return Ok(()); }
        let bytes = self.vm.classes.loaders[owner].read(&path)?
            .ok_or_else(|| Fault::new("java/lang/IllegalArgumentException", format!("missing resource {path}")))?;
        self.write_file(&dest, &bytes)
    }

    fn parse_config(&mut self, bytes: &[u8]) -> Result<Value> {
        let data=crate::java::parse_yaml(bytes).map_err(config_error)?;
        self.configuration_map(data)
    }

    pub(super) fn configuration_map(&mut self, data: Json) -> Result<Value> {
        let map = match data {
            Json::Null => self.allocate(YAML, Data::Map(Vec::new()))?,
            Json::Object(_) => self.decode_configuration(data, SECTION)?,
            _ => return Err(config_error("configuration must have a mapping at its root")),
        };
        self.object_mut(map)?.class = YAML.into();
        self.link_sections(map,0)?;
        Ok(map)
    }

    fn read_config(&mut self, path: &Path) -> Result<Value> {
        let bytes = if path.exists() { self.read_file(path)? } else { Vec::new() };
        self.parse_config(&bytes)
    }

    fn plugin_config(&mut self, id: usize, reload: bool) -> Result<Value> {
        let instance = self.vm.plugins[id].instance;
        let current = self.field(instance, "config:root");
        if current != Value::Null && !reload { return Ok(current); }
        let path = self.config_path(id, DEFAULT)?;
        let config = self.read_config(&path)?;
        if let Some(bytes) = self.vm.classes.loaders[id].read(DEFAULT)? {
            let defaults = self.parse_config(&bytes)?;
            self.put(config, "defaults", defaults)?;
        }
        self.put(instance, "config:root", config)?;
        Ok(config)
    }

    fn config_string(&mut self, value: Value) -> Result<String> {
        let data = self.encode_configuration(value)?;
        let mut options = serde_saphyr::SerializerOptions::default();
        options.prefer_block_scalars = false;
        let body = serde_saphyr::to_string_with_options(&data, options).map_err(config_error)?;
        let header = self.config_comment(value, "header")?;
        let footer = self.config_comment(value, "footer")?;
        let mut text = String::new();
        if !header.is_empty() { text.push_str(&header); text.push('\n'); }
        text.push_str(&body);
        text.push_str(&footer);
        Ok(text)
    }

    fn section_from_map(&mut self, map: Value, depth: usize) -> Result<Value> {
        if depth > 64 { return Err(Fault::new("java/lang/StackOverflowError", "configuration section nesting")); }
        let mut entries = Vec::new();
        for (key, value) in self.pairs(map)?.to_vec() {
            let key = if self.vm.heap.class(key)? == "java/lang/String" { key } else {
                let text = self.describe(key, "Ljava/lang/Object;")?;
                self.string(text)?
            };
            let nested = value != Value::Null && !matches!(self.vm.heap.class(value)?, SECTION | CONFIG | YAML)
                && self.is_instance(value, "java/util/Map")?;
            let value = if nested { self.section_from_map(value, depth + 1)? } else { value };
            entries.push((key, value));
        }
        self.allocate(SECTION, Data::Map(entries))
    }

    fn config_comment(&self, config: Value, key: &str) -> Result<String> {
        let lines = self.field(config, key);
        if lines == Value::Null { return Ok(String::new()); }
        let mut text = String::new();
        for &line in self.vm.heap.values(lines)?.iter() {
            let line = if line == Value::Null { "" } else { self.text(line)? };
            text.push('#');
            if !line.is_empty() { text.push(' '); text.push_str(line); }
            text.push('\n');
        }
        Ok(text)
    }

    fn config_lines(&mut self, config: Value, key: &str) -> Result<Value> {
        let lines = self.field(config, key);
        if lines != Value::Null { return Ok(lines); }
        self.list(Vec::new())
    }

    pub(super) fn plugin_configuration(
        &mut self, id: usize, name: &str, args: &[Value],
    ) -> Result<Option<Value>> {
        match name {
            "getConfig" => return self.plugin_config(id, false).map(Some),
            "reloadConfig" => { self.plugin_config(id, true)?; }
            "saveDefaultConfig" => self.save_resource(id, DEFAULT, false)?,
            "saveResource" => {
                let path = self.text(arg(args, 0)?)?.to_owned();
                self.save_resource(id, &path, arg(args, 1)?.truth())?;
            }
            "saveConfig" => {
                let config = self.plugin_config(id, false)?;
                let text = self.config_string(config)?;
                self.write_file(&self.config_path(id, DEFAULT)?, text.as_bytes())?;
            }
            _ => return Ok(None),
        }
        Ok(Some(Value::Null))
    }

    pub(super) fn section_value(&self, mut section: Value, path: &str) -> Value {
        for key in path_parts(path) {
            let Ok(entries) = self.pairs(section) else { return Value::Null };
            let Some((_, v)) = entries.iter().find(|(k, _)| self.text(*k).ok() == Some(key)) else {
                return Value::Null;
            };
            section = *v;
        }
        section
    }

    fn link_sections(&mut self,section:Value,depth:usize)->Result<()>{
        if depth>=64{return Err(config_error("configuration nesting exceeds 64"));}
        for (key,item) in self.pairs(section)?.to_vec(){
            if self.vm.heap.class(item).ok()==Some(SECTION){
                self.put(item,"sectionParent",section)?;
                self.put(item,"sectionName",key)?;
                self.link_sections(item,depth+1)?;
            }
        }
        Ok(())
    }

    fn config_set(&mut self, mut section: Value, path: &str, item: Value) -> Result<()> {
        let mut parts=path_parts(path).peekable();
        if parts.peek().is_none(){return Err(config_error("empty configuration key"));}
        while let Some(key)=parts.next(){
            if parts.peek().is_some() {
                let mut child = self.section_value(section, key);
                if self.pairs(child).is_err() {
                    let k = self.string(key)?;
                    let class=if self.vm.heap.class(section)?==B_CONFIG{B_CONFIG}else{SECTION};
                    child = self.allocate(class, Data::Map(Vec::new()))?;
                    self.map_put(section, k, child)?;
                    if class==SECTION{
                        self.put(child,"sectionParent",section)?;
                        self.put(child,"sectionName",k)?;
                    }
                }
                section = child;
            } else if item == Value::Null {
                let index = self.pairs(section)?.iter().position(|(k, _)| self.text(*k).ok() == Some(key));
                if let Some(i) = index { self.pairs_mut(section)?.remove(i); }
            } else {
                let k = self.string(key)?;
                self.map_put(section, k, item)?;
                if self.vm.heap.class(item).ok()==Some(SECTION)&&self.field(item,"sectionParent")==Value::Null{
                    self.put(item,"sectionParent",section)?;
                    self.put(item,"sectionName",k)?;
                    self.link_sections(item,0)?;
                }
            }
        }
        Ok(())
    }

    fn config_entries(&mut self, section: Value, deep: bool) -> Result<Vec<(Value, Value)>> {
        let mut entries = Vec::new();
        let mut stack = vec![(section, String::new(), 0)];
        while let Some((current, prefix, index)) = stack.pop() {
            if stack.len() > 64 { return Err(config_error("configuration cycle")); }
            let Some(&(key,item))=self.pairs(current)?.get(index) else{continue};
            let path = format!("{prefix}{}", self.text(key)?);
            self.charge(1 + path.len())?;
            let key = if prefix.is_empty() { key } else { self.string(&path)? };
            entries.push((key, item));
            stack.push((current,prefix,index+1));
            if deep && self.pairs(item).is_ok() {
                stack.push((item, format!("{path}."), 0));
            }
        }
        Ok(entries)
    }

    fn copy_defaults(&mut self, config: Value) -> Result<()> {
        let defaults = self.field(config, "defaults");
        if defaults == Value::Null { return Ok(()); }
        for (key, item) in self.config_entries(defaults, true)? {
            let key = self.text(key)?.to_owned();
            if self.section_value(config, &key) == Value::Null && self.pairs(item).is_err() {
                self.config_set(config, &key, item)?;
            }
        }
        Ok(())
    }

    fn get_config_value(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Double, Int, Long, Null};
        let path = self.text(arg(args, 0)?)?;
        let mut item = self.section_value(this, path);
        let fallback = args.get(1).copied();
        if item == Null && m.name != "isSet" && (fallback.is_none() || m.name == "contains" && !args[1].truth()) {
            item = self.section_value(self.field(this, "defaults"), path);
        }
        let boxed = self.field(item, "value");
        let ty = self.vm.heap.class(item).unwrap_or_default();
        let list = self.vm.heap.values(item).ok();
        let numeric = !matches!(ty, "java/lang/Boolean" | "java/lang/Character") && boxed.number().is_ok();
        let result = match m.name {
            "getDefault"=>self.section_value(self.field(this,"defaults"),path),
            "getSection" if m.class==B_CONFIG=>{
                if self.pairs(item).is_ok(){item}else{
                    let path=path.to_owned();
                    let config=self.allocate(B_CONFIG,Data::Map(Vec::new()))?;
                    self.config_set(this,&path,config)?;
                    config
                }
            }
            "getString" if m.class==B_CONFIG&&ty!="java/lang/String"=>if let Some(value)=fallback{value}else{self.string("")?},
            "get" => if item != Null { item } else { fallback.unwrap_or_default() },
            "getString" => if item != Null {
                let text = self.describe(item, "")?;
                self.string(text)?
            } else { fallback.unwrap_or_default() },
            "isSet" | "contains" => (item != Null).into(),
            "isString" => (ty == "java/lang/String").into(),
            "isBoolean" => (ty == "java/lang/Boolean").into(),
            "isInt" => (ty == "java/lang/Integer").into(),
            "isLong" => (ty == "java/lang/Long").into(),
            "isDouble" => (ty == "java/lang/Double").into(),
            "isList" => list.is_some().into(),
            "isConfigurationSection" => self.pairs(item).is_ok().into(),
            "getBoolean" => if ty == "java/lang/Boolean" { boxed } else { fallback.unwrap_or(Int(0)) },
            "getInt" => if numeric { Int(boxed.number()? as i32) } else { fallback.unwrap_or(Int(0)) },
            "getLong" => if numeric {
                if matches!(boxed, Long(_)) { boxed } else { Long(boxed.number()? as i64) }
            } else { fallback.unwrap_or(Long(0)) },
            "getDouble" => if numeric { Double(boxed.number()?) } else { fallback.unwrap_or(Double(0.0)) },
            "getConfigurationSection" => if self.pairs(item).is_ok() { item } else { Null },
            "getLocation" | "getVector" | "getItemStack" | "getColor" | "getOfflinePlayer" => {
                let target=crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                if self.is_instance(item,target)? {item}else{fallback.unwrap_or_default()}
            }
            "isLocation" | "isVector" | "isItemStack" | "isColor" | "isOfflinePlayer" => {
                let ty=match m.name {
                    "isLocation"=>super::location::LOCATION,
                    "isVector"=>super::location::VECTOR,
                    "isItemStack"=>"org/bukkit/inventory/ItemStack",
                    "isColor"=>"org/bukkit/Color",
                    _=>"org/bukkit/OfflinePlayer",
                };
                self.is_instance(item,ty)?.into()
            }
            "getObject" | "getSerializable" => {
                let ty=self.text(arg(args,1)?)?.to_owned();
                if self.is_instance(item,&ty)? {item}else{args.get(2).copied().unwrap_or_default()}
            }
            "getList" => if list.is_some() { item } else { fallback.unwrap_or_default() },
            "getStringList" | "getIntegerList" | "getDoubleList" | "getLongList" | "getBooleanList" | "getMapList"
            | "getShortList" | "getByteList" | "getFloatList" | "getCharacterList" => {
                let mut result = Vec::new();
                for &value in &list.unwrap_or_default().to_vec() {
                    let ty = self.vm.heap.class(value).unwrap_or_default().to_owned();
                    if m.name == "getMapList" {
                        if self.pairs(value).is_ok() { result.push(value); }
                    } else if ty.starts_with("java/lang/") {
                        let text = self.describe(value, "")?;
                        let whole = text.parse::<i64>().ok().or_else(|| text.parse::<f64>().ok().map(|n| n as i64));
                        let entry = match m.name {
                            "getIntegerList" => text.parse::<i32>().ok().map(|n| self.boxed("java/lang/Integer", Int(n))),
                            "getLongList" => text.parse::<i64>().ok().map(|n| self.boxed("java/lang/Long", Long(n))),
                            "getShortList" => whole.map(|n| self.boxed("java/lang/Short", Int(i32::from(n as i16)))),
                            "getByteList" => whole.map(|n| self.boxed("java/lang/Byte", Int(i32::from(n as i8)))),
                            "getDoubleList" => text.parse::<f64>().ok().map(|n| self.boxed("java/lang/Double", Double(n))),
                            "getFloatList" => text.parse::<f32>().ok().map(|n| self.boxed("java/lang/Float", Value::Float(n))),
                            "getCharacterList" => {
                                let mut chars = text.encode_utf16();
                                let code = match (&*ty, chars.next(), chars.next()) {
                                    ("java/lang/Character" | "java/lang/String", Some(c), None) => Some(i32::from(c)),
                                    ("java/lang/String", ..) => None,
                                    _ => whole.map(|n| i32::from(n as u16)),
                                };
                                code.map(|c| self.boxed("java/lang/Character", Int(c)))
                            }
                            "getBooleanList" => text.parse::<bool>().ok().map(|b| self.boxed("java/lang/Boolean", b.into())),
                            _ => Some(self.string(text)),
                        };
                        if let Some(v) = entry { result.push(v?); }
                    }
                }
                self.list(result)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn configuration_provider(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match m.name{
            "getProvider"=>{
                let class=self.text(first()?)?.to_owned();
                if !matches!(class.as_str(),B_YAML|B_JSON){return Ok(Some(Null));}
                self.named(&class,"configuration")?
            }
            "load"=>{
                let input=first()?;
                let bytes=match self.vm.heap.class(input)?{
                    "java/io/File"=>self.read_file(&self.file_path(input)?)?,
                    "java/lang/String"=>self.bytes(input)?.to_vec(),
                    _=>self.remaining_bytes(input)?
                };
                let error=|e:String|Fault::new("java/io/IOException",e);
                let data=if self.vm.heap.class(this)?==B_JSON{
                    serde_json::from_slice(&bytes).map_err(|e|error(e.to_string()))?
                }else{crate::java::parse_yaml(&bytes).map_err(error)?};
                let config=match data{
                    Json::Null=>self.allocate(B_CONFIG,Data::Map(Vec::new()))?,
                    Json::Object(_)=>self.decode_data(data,B_CONFIG)?,
                    _=>return Err(error("expected a mapping".to_owned()))
                };
                if let Some(&defaults)=args.get(1){self.put(config,"defaults",defaults)?;}
                config
            }
            "save"=>{
                let output=arg(args,1)?;
                let text=if self.vm.heap.class(this)?==B_JSON{
                    serde_json::to_string_pretty(&self.encode_configuration(first()?)?).map_err(config_error)?
                }else{self.config_string(first()?)?};
                if self.vm.heap.class(output)?=="java/io/File"{
                    self.write_file(&self.file_path(output)?,text.as_bytes())?;
                }else{
                    let value=self.string(text)?;
                    self.virtual_call(output,"write","(Ljava/lang/String;)V",&[value])?;
                }
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(super) fn configuration(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let result = match m.name {
            "<init>" => {
                self.object_mut(this)?.data = Data::Map(Vec::new());
                if let Some(&defaults) = args.first() { self.put(this, "defaults", defaults)?; }
                Null
            }
            "loadConfiguration" | "load" | "loadFromString" => {
                let v = first()?;
                let parsed = if m.name == "loadFromString" {
                    self.parse_config(&self.text(v)?.as_bytes().to_vec())
                } else if matches!(self.object(v)?.data, Data::Bytes(_)) {
                    let bytes = self.remaining_bytes(v)?;
                    self.parse_config(&bytes)
                } else {
                    self.input_path(v).and_then(|(path,_)|self.read_config(&path))
                };
                if m.name == "loadConfiguration" {
                    match parsed {
                        Ok(config) => config,
                        Err(error) => {
                            self.log(Log::Error, &error.to_string());
                            self.allocate(YAML, Data::Map(Vec::new()))?
                        }
                    }
                } else {
                    let config = parsed?;
                    let data = std::mem::take(&mut self.object_mut(config)?.data);
                    self.object_mut(this)?.data = data;
                    self.link_sections(this,0)?;
                    Null
                }
            }
            "getParent"=>self.field(this,"sectionParent"),
            "getName"|"getCurrentPath"|"getRoot"=>{
                let mut section=this;
                let mut parts=Vec::new();
                while self.field(section,"sectionParent")!=Null{
                    if parts.len()>=64{return Err(config_error("configuration cycle"));}
                    parts.push(self.text(self.field(section,"sectionName"))?.to_owned());
                    section=self.field(section,"sectionParent");
                    if m.name=="getName"{break;}
                }
                if m.name=="getRoot"{section}else{
                    parts.reverse();
                    self.string(parts.join("."))?
                }
            }
            "saveToString" => {
                let text = self.config_string(this)?;
                self.string(text)?
            }
            "save" => {
                let path = self.file_path(first()?)?;
                let text = self.config_string(this)?;
                self.write_file(&path, text.as_bytes())?;
                Null
            }
            "getComments" | "getInlineComments" | "setComments" | "setInlineComments" => {
                let key = format!("{}:{}", &m.name[3..],self.text(first()?)?);
                if m.name.starts_with("set") {
                    self.put(this,&key,arg(args,1)?)?;
                    Null
                } else {
                    let saved = self.field(this,&key);
                    if saved == Null { self.list(Vec::new())? } else { saved }
                }
            }
            "getKeys" | "getValues" => {
                let entries = self.config_entries(this, args.first().is_some_and(|item|item.truth()))?;
                if m.name == "getKeys" { self.set(entries.into_iter().map(|(k, _)| k).collect())? }
                else { self.allocate("java/util/LinkedHashMap", Data::Map(entries))? }
            }
            "addDefault" | "addDefaults" => {
                let mut defaults = self.field(this, "defaults");
                if defaults == Null {
                    defaults = self.allocate(CONFIG, Data::Map(Vec::new()))?;
                    self.put(this, "defaults", defaults)?;
                }
                let entries = if m.name == "addDefault" {
                    vec![(first()?,arg(args,1)?)]
                } else if m.descriptor.starts_with("(Ljava/util/Map;") {
                    self.map_items(first()?)?
                } else {
                    self.config_entries(first()?,true)?.into_iter()
                        .filter(|(_,v)| self.pairs(*v).is_err()).collect()
                };
                for (key,value) in entries {
                    self.config_set(defaults,&self.text(key)?.to_owned(),value)?;
                }
                if self.field(this,"copyDefaults").truth() { self.copy_defaults(this)?; }
                Null
            }
            "set" | "createSection" => {
                let path = self.text(first()?)?.to_owned();
                let value = if m.name == "createSection" {
                    match args.get(1) { Some(&map) => self.section_from_map(map, 0)?, None => self.allocate(SECTION, Data::Map(Vec::new()))? }
                } else { arg(args, 1)? };
                self.config_set(this, &path, value)?;
                if self.field(this, "copyDefaults").truth() { self.copy_defaults(this)?; }
                if m.name == "createSection" { value } else { Null }
            }
            "setDefaults" => {
                self.put(this, "defaults", first()?)?;
                Null
            }
            "getDefaults"|"getDefaultSection" => self.field(this, "defaults"),
            "options" => {
                let options = self.allocate("org/bukkit/configuration/file/YamlConfigurationOptions", Data::Empty)?;
                self.put(options, "configuration", this)?;
                options
            }
            "configuration" => self.field(this, "configuration"),
            "getHeader" | "getFooter" => {
                let config = self.field(this, "configuration");
                self.config_lines(config, if m.name == "getHeader" { "header" } else { "footer" })?
            }
            "setHeader" | "setFooter" => {
                let config = self.field(this, "configuration");
                let input = first()?;
                let lines = if input == Null { Vec::new() } else { self.iterable_items(input)? };
                let lines = self.list(lines)?;
                self.put(config, if m.name == "setHeader" { "header" } else { "footer" }, lines)?;
                this
            }
            "header" => {
                let config = self.field(this, "configuration");
                if args.is_empty() {
                    let lines = self.field(config, "header");
                    if lines == Null { Null } else {
                        let joined = self.vm.heap.values(lines)?.iter()
                            .map(|&line| if line == Null { Ok(String::new()) } else { self.text(line).map(str::to_owned) })
                            .collect::<Result<Vec<_>>>()?.join("\n");
                        self.string(joined)?
                    }
                } else {
                    let input = first()?;
                    let lines = if input == Null { Vec::new() } else {
                        let text = self.text(input)?.to_owned();
                        text.split('\n').map(|line| self.string(line.to_owned())).collect::<Result<_>>()?
                    };
                    let lines = self.list(lines)?;
                    self.put(config, "header", lines)?;
                    this
                }
            }
            "copyDefaults" | "copyHeader" | "parseComments"
                | "pathSeparator" | "indent" | "width" => {
                let config = self.field(this, "configuration");
                if args.is_empty() {
                    self.object(config)?.get(m.name).unwrap_or_else(|| Value::zero(m.result()))
                } else {
                    self.put(config, m.name, first()?)?;
                    if m.name == "copyDefaults" && first()?.truth() { self.copy_defaults(config)?; }
                    this
                }
            }
            _ if !args.is_empty() => return self.get_config_value(m, this, args),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
