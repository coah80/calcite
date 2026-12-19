use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::sync::Arc;

use calcite_data::NameHasher;

use ristretto_classfile::attributes::{Annotation, Attribute, BootstrapMethod};
use ristretto_classfile::{ClassAccessFlags, ClassFile, Constant, Method, MethodAccessFlags};

use super::{Fault, Handle, Member, Result, Value};
use crate::archive::Archive;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    New,
    Initializing,
    Ready,
    Failed,
}

pub(crate) struct Class {
    pub owner: usize,
    pub name: String,
    pub parent: Option<String>,
    pub interfaces: Vec<String>,
    pub file: ClassFile<'static>,
    pub slot: usize,
    pub size: usize,
    text: Box<str>,
    spans: Box<[(u32,u32)]>,
    field_order: Box<[u16]>,
    method_order: Box<[u16]>,
}

impl Class {
    pub fn parse(slot: usize, owner: usize, name: &str, bytes: &[u8]) -> Result<Self> {
        let mut file = ClassFile::from_bytes(bytes)?;
        let actual=file.class_name()?.to_rust_string();
        if !name.is_empty() && actual!=name {
            return Err(Fault::invalid(format!("wrong class in {name}.class")));
        }
        let pool = &file.constant_pool;
        let parent = (file.super_class != 0)
            .then(|| pool.try_get_class(file.super_class).map(|v| v.to_rust_string()))
            .transpose()?;
        let interfaces = file.interfaces.iter()
            .map(|&i| pool.try_get_class(i).map(|s| s.to_rust_string()))
            .collect::<std::result::Result<_, _>>()?;
        for method in &mut file.methods {
            for attr in &mut method.attributes {
                if let Attribute::Code { attributes, .. } = attr {
                    *attributes = Vec::new();
                }
            }
        }
        let mut text=String::new();
        let mut spans=vec![(0,0);file.constant_pool.len()+1];
        for (index,span) in spans.iter_mut().enumerate().skip(1){
            let Ok(Constant::Utf8(value))=file.constant_pool.try_get(index as u16) else{continue};
            let start=text.len() as u32;
            match value.as_str(){
                Some(plain)=>text.push_str(plain),
                None=>text.push_str(&value.to_rust_string()),
            }
            *span=(start,text.len() as u32);
        }
        let mut class=Self {
            owner,
            name: actual,
            parent,
            interfaces,
            file,
            slot,
            size: bytes.len(),
            text: text.into_boxed_str(),
            spans: spans.into_boxed_slice(),
            method_order: Box::default(),
            field_order: Box::default(),
        };
        class.method_order=class.index(true);
        class.field_order=class.index(false);
        Ok(class)
    }

    fn key(&self,method:bool,index:usize)->(&str,&str){
        let (name,desc)=if method{
            let m=&self.file.methods[index];
            (m.name_index,m.descriptor_index)
        }else{
            let f=&self.file.fields[index];
            (f.name_index,f.descriptor_index)
        };
        (self.utf8(name).unwrap_or_default(),self.utf8(desc).unwrap_or_default())
    }

    fn index(&self,method:bool)->Box<[u16]>{
        let n=if method{self.file.methods.len()}else{self.file.fields.len()};
        if n<=8{return Box::default();}
        let mut ids=(0..n as u16).collect::<Vec<_>>();
        ids.sort_unstable_by_key(|id|self.key(method,usize::from(*id)));
        ids.into_boxed_slice()
    }

    fn find_member(&self,method:bool,name:&str,desc:&str)->Option<usize>{
        let order=if method{&self.method_order}else{&self.field_order};
        if order.is_empty(){
            let n=if method{self.file.methods.len()}else{self.file.fields.len()};
            return (0..n).find(|&i|self.key(method,i)==(name,desc));
        }
        let pos=order.binary_search_by_key(&(name,desc),|&id|self.key(method,usize::from(id))).ok()?;
        Some(usize::from(order[pos]))
    }

    pub fn utf8(&self, index: u16) -> Result<&str> {
        if let Some(&(start,end))=self.spans.get(usize::from(index)).filter(|span|span.1!=0)
            && let Some(text)=self.text.get(start as usize..end as usize){
            return Ok(text);
        }
        self.file.constant_pool.try_get_utf8(index)?.as_str().ok_or_else(||Fault::invalid("invalid JVM string"))
    }

    pub fn class_name(&self, index: u16) -> Result<&str> {
        self.file.constant_pool.try_get_class(index)?.as_str()
            .ok_or_else(|| Fault::invalid("invalid class name"))
    }

    pub fn member(&self, index: u16) -> Result<Member<'_>> {
        match self.file.constant_pool.try_get(index)? {
            Constant::MethodRef { class_index, name_and_type_index }
            | Constant::InterfaceMethodRef { class_index, name_and_type_index }
            | Constant::FieldRef { class_index, name_and_type_index } => {
                self.named(self.class_name(*class_index)?, *name_and_type_index)
            }
            _ => Err(Fault::invalid("invalid member reference")),
        }
    }

    pub fn named<'a>(&'a self, owner: &'a str, index: u16) -> Result<Member<'a>> {
        let (&name, &desc) = self.file.constant_pool.try_get_name_and_type(index)?;
        Ok(Member::new(owner, self.utf8(name)?, self.utf8(desc)?))
    }

    pub fn handle(&self, index: u16) -> Result<Handle> {
        let (kind, &member) = self.file.constant_pool.try_get_method_handle(index)?;
        let target = self.member(member)?;
        Ok(Handle {
            method: None,
            class: target.class.to_owned(),
            name: target.name.to_owned(),
            descriptor: target.descriptor.to_owned(),
            kind: kind.clone(),
        })
    }

    pub fn bootstrap(&self, index: u16) -> Result<&BootstrapMethod> {
        self.file.attributes.iter().find_map(|attribute| match attribute {
            Attribute::BootstrapMethods { methods, .. } => methods.get(usize::from(index)),
            _ => None,
        }).ok_or_else(|| Fault::invalid("unknown bootstrap method"))
    }

    pub fn method(&self, name: &str, desc: &str) -> Option<usize> {
        self.find_member(true,name,desc).filter(|&i|!self.file.methods[i].access_flags.contains(MethodAccessFlags::ABSTRACT))
    }

    pub fn signature<'a>(&'a self, method: &Method) -> Result<Member<'a>> {
        Ok(Member::new(&self.name, self.utf8(method.name_index)?, self.utf8(method.descriptor_index)?))
    }

    pub fn generic_signature(&self, attrs: &[Attribute]) -> Option<&str> {
        attrs.iter().find_map(|a| match a {
            Attribute::Signature { signature_index, .. } => self.utf8(*signature_index).ok(),
            _ => None,
        })
    }

    pub fn annotations<'a>(&self, attrs: &'a [Attribute]) -> &'a [Annotation] {
        attrs.iter().find_map(|a| match a {
            Attribute::RuntimeVisibleAnnotations { annotations, .. } => Some(annotations.as_slice()),
            _ => None,
        }).unwrap_or_default()
    }
}

const MAX_MISSING: usize = 16_384;

pub(crate) type NameTable<V> = HashMap<String, V, BuildHasherDefault<NameHasher>>;

pub(crate) struct Loader {
    pub jar: Archive,
    pub libraries: Vec<(Archive, Value)>,
    pub instance: Value,
    pub imports: Vec<usize>,
    pub loaded: NameTable<Arc<Class>>,
    pub missing: HashSet<String, BuildHasherDefault<NameHasher>>,
}

impl Loader {
    pub fn new(jar: Archive) -> Self {
        Self { jar, libraries: Vec::new(), instance: Value::Null, imports: Vec::new(), loaded: NameTable::default(), missing: HashSet::default() }
    }

    pub fn archives(&self) -> impl Iterator<Item = &Archive> {
        std::iter::once(&self.jar).chain(self.libraries.iter().map(|(archive,_)|archive))
    }

    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        if name == "version.json" {
            return Ok(Some(version_json()));
        }
        match self.archives().find(|a| a.has(name)) {
            Some(jar) => jar.read(name).map_err(Fault::invalid),
            None => Ok(None),
        }
    }

    pub fn definition(&self, class: &str) -> (&Archive, Value) {
        let entry = format!("{class}.class");
        if !self.jar.has(&entry) {
            for (library,loader) in &self.libraries {
                if library.has(&entry) { return (library,*loader); }
            }
        }
        (&self.jar, self.instance)
    }

    pub fn add_library(&mut self, path: &std::path::Path, loader: Value) -> Result<()> {
        if self.archives().any(|archive| archive.path == path) { return Ok(()); }
        if self.libraries.len() >= 128 { return Err(Fault::invalid("plugin library count exceeds 128")); }
        let archive = Archive::open(path).map_err(|e| Fault::new("java/io/IOException", e))?;
        self.libraries.push((archive,loader));
        Ok(())
    }
}

fn version_json() -> Vec<u8> {
    let (resource_major, resource_minor) = calcite_data::RESOURCE_PACK_VERSION.split_once('.')
        .map_or((0, 0), |(major, minor)| (major.parse().unwrap_or(0), if minor == "*" { i32::MAX } else { minor.parse().unwrap_or(0) }));
    let [data_major, data_minor] = calcite_data::DATA_PACK_FORMAT;
    let version = serde_json::json!({
        "id": calcite_data::VERSION_ID,
        "name": calcite_data::VERSION_NAME,
        "world_version": calcite_data::WORLD_VERSION,
        "series_id": calcite_data::VERSION_SERIES,
        "protocol_version": calcite_data::PROTOCOL_VERSION,
        "pack_version": {
            "resource_major": resource_major,
            "resource_minor": resource_minor,
            "data_major": data_major,
            "data_minor": data_minor,
        },
        "build_time": calcite_data::BUILD_TIME,
        "stable": calcite_data::STABLE,
    });
    serde_json::to_vec_pretty(&version).unwrap_or_default()
}

pub(crate) struct ClassState {
    pub state: State,
    pub statics: HashMap<String, Value>,
}

#[derive(Default)]
pub(crate) struct Classes {
    pub(super) links:super::links::Links,
    pub runtime: Vec<ClassState>,
    pub loaders: Vec<Loader>,
    pub entities: crate::api::entities::EntityTypes,
    metadata:NameTable<Arc<Class>>,
    metadata_bytes:usize,
    bytes: usize,
}

fn bundled_adventure(name:&str)->bool{
    ["net/kyori/adventure/nbt/","net/kyori/adventure/text/feature/","net/kyori/adventure/text/serializer/bungeecord/"]
        .iter().any(|module|name.starts_with(module))
}

impl Classes {
    pub fn add_library(&mut self, owner: usize, path: &std::path::Path, loader: Value) -> Result<()> {
        self.loaders[owner].add_library(path, loader)?;
        self.links = Default::default();
        for loader in &mut self.loaders {
            loader.missing.clear();
        }
        Ok(())
    }

    pub fn release(&mut self, owner: usize) {
        self.links=Default::default();
        for loader in &mut self.loaders {
            loader.imports.retain(|id| *id != owner);
            loader.missing.clear();
        }
        self.loaders[owner].libraries.clear();
        self.loaders[owner].instance = Value::Null;
        for class in self.loaders[owner].loaded.drain().map(|(_, class)| class) {
            self.runtime[class.slot].statics = HashMap::new();
            self.bytes -= class.size;
        }
    }

    pub(crate) fn platform(name:&str)->bool{
        if crate::sponge::native(name){return true;}
        if crate::java::sql::native(name) || crate::java::loaders::classgraph(name) || name.starts_with("javax/net/") || name.starts_with("com/sun/net/httpserver/") { return true; }
        matches!(name,"org/slf4j/LoggerFactory"|"org/slf4j/Logger"|"org/slf4j/ILoggerFactory")||name.starts_with('[') || name.starts_with("java/") || name.starts_with("net/minecraft/")&&calcite_data::vanilla_class(name).is_some() || name.starts_with("org/bukkit/")
            || name.starts_with("io/papermc/paper/") || name.starts_with("com/mojang/brigadier/")
            || name.starts_with("net/kyori/adventure/")&&!bundled_adventure(name) || name.starts_with("com/google/gson/") || crate::java::guava_class(name)
    }

    fn source(&self,owner:usize,name:&str,entry:&str)->Option<usize>{
        std::iter::once(owner).chain(self.loaders[owner].imports.iter().copied()).find(|&id|{
            let loader=&self.loaders[id];
            loader.loaded.contains_key(name)||loader.archives().any(|jar|jar.has(entry))
        })
    }

    pub fn literal_owner(&self,owner:usize,name:&str)->Option<usize>{
        if Self::platform(name){return Some(owner);}
        self.source(owner,name,&format!("{name}.class"))
    }

    pub(crate) fn metadata(&mut self,owner:usize,name:&str)->Result<Option<Arc<Class>>>{
        if let Some(interface)=super::lambda_interface(name){return self.lambda_metadata(owner,name,interface).map(Some);}
        if !name.starts_with("net/minecraft/"){return self.find(owner,name);}
        if let Some(class)=self.metadata.get(name){return Ok(Some(Arc::clone(class)));}
        let Some(location)=calcite_data::vanilla_class(name)else{return self.find(owner,name)};
        let bytes=calcite_data::read_game_entry(location).map_err(|e|Fault::new("java/io/IOException",e.to_string()))?;
        let mut class=Class::parse(usize::MAX,0,name,&bytes)?;
        for method in &mut class.file.methods{
            method.attributes.retain(|attribute|!matches!(attribute,Attribute::Code{..}));
        }
        class.file.attributes.retain(|attribute|!matches!(attribute,Attribute::BootstrapMethods{..}));
        let class=Arc::new(class);
        if self.metadata_bytes.saturating_add(bytes.len())>2<<20{
            self.metadata.clear();
            self.metadata_bytes=0;
        }
        self.metadata_bytes+=bytes.len();
        self.metadata.insert(name.to_owned(),Arc::clone(&class));
        Ok(Some(class))
    }

    fn lambda_metadata(&mut self,owner:usize,name:&str,interface:&str)->Result<Arc<Class>>{
        let source=self.find(owner,interface)?.map_or(owner,|class|class.owner);
        let mut file=ClassFile{access_flags:ClassAccessFlags::FINAL|ClassAccessFlags::SYNTHETIC,..ClassFile::default()};
        file.this_class=file.constant_pool.add_class(name)?;
        file.super_class=file.constant_pool.add_class("java/lang/Object")?;
        let interface=file.constant_pool.add_class(interface)?;
        file.interfaces.push(interface);
        let mut bytes=Vec::new();
        file.to_bytes(&mut bytes)?;
        Class::parse(usize::MAX,source,name,&bytes).map(Arc::new)
    }

    pub fn find(&mut self, owner: usize, name: &str) -> Result<Option<Arc<Class>>> {
        if Self::platform(name){
            return Ok(None);
        }
        let loader = &self.loaders[owner];
        if let Some(class) = loader.loaded.get(name) {
            return Ok(Some(Arc::clone(class)));
        }
        if loader.missing.contains(name) {
            return Ok(None);
        }
        let entry = format!("{name}.class");
        let source=self.source(owner,name,&entry);
        let Some(source) = source else {
            let missing = &mut self.loaders[owner].missing;
            if missing.len() < MAX_MISSING {
                missing.insert(name.to_owned());
            }
            return Ok(None);
        };
        let loader = &mut self.loaders[source];
        if let Some(class) = loader.loaded.get(name) {
            return Ok(Some(Arc::clone(class)));
        }
        let bytes = loader.read(&entry)?
            .ok_or_else(|| Fault::invalid(format!("missing {entry}")))?;
        self.define(source,name,&bytes).map(Some)
    }

    pub fn define(&mut self,source:usize,name:&str,bytes:&[u8])->Result<Arc<Class>>{
        self.define_in(source,name,bytes,None)
    }

    pub fn define_in(&mut self,source:usize,name:&str,bytes:&[u8],hidden_host:Option<&str>)->Result<Arc<Class>>{
        if bytes.len()>8<<20||self.bytes.saturating_add(bytes.len()) > 64 << 20 {
            return Err(Fault::invalid("loaded plugin classes exceed 64 MiB"));
        }
        let mut class = Class::parse(self.runtime.len(), source, name, bytes)?;
        if let Some(host)=hidden_host{
            if host.rsplit_once('/').map(|p|p.0)!=class.name.rsplit_once('/').map(|p|p.0){
                return Err(Fault::new("java/lang/IllegalArgumentException","hidden class must be in lookup package"));
            }
            class.name=format!("<hidden>/{:016x}/{}",class.slot,class.name);
            let index=class.file.constant_pool.add_utf8(&class.name)?;
            class.file.constant_pool.set(class.file.this_class,Constant::Class(index))?;
        }else if Self::platform(&class.name)||class.name.starts_with("<hidden>/"){
            return Err(Fault::new("java/lang/SecurityException","reserved class name"));
        }
        let class=Arc::new(class);
        if self.loaders[source].loaded.contains_key(&class.name){
            return Err(Fault::new("java/lang/LinkageError",format!("duplicate class {}",class.name)));
        }
        self.runtime.push(ClassState { state: State::New, statics: HashMap::new() });
        self.bytes += bytes.len();
        self.loaders[source].loaded.insert(class.name.clone(),Arc::clone(&class));
        let mut probed=false;
        for loader in &mut self.loaders {
            probed|=loader.missing.remove(&class.name)||loader.missing.len()>=MAX_MISSING;
        }
        if probed{self.links=Default::default();}
        Ok(class)
    }

    pub fn required(&mut self, owner: usize, name: &str) -> Result<Arc<Class>> {
        self.find(owner, name)?.ok_or_else(|| Fault::new("java/lang/NoClassDefFoundError", name))
    }

    pub fn declaring_field(&mut self,owner:usize,member:Member<'_>)->Result<Option<Arc<Class>>>{
        let Some(class)=self.find(owner,member.class)? else{return Ok(None)};
        let matches=|class:&Class|class.find_member(false,member.name,member.descriptor).is_some();
        if matches(&class){return Ok(Some(class));}
        let mut seen=HashSet::new();
        let mut pending=vec![class];
        while let Some(class)=pending.pop(){
            if !seen.insert(class.slot){continue;}
            if matches(&class){return Ok(Some(class));}
            for name in class.parent.iter().chain(class.interfaces.iter().rev()){
                if let Some(parent)=self.find(class.owner,name)?{pending.push(parent);}
            }
        }
        Ok(None)
    }

    pub fn resolve(&mut self, owner: usize, ty: &str, member: Member<'_>) -> Result<Option<(Arc<Class>, usize)>> {
        let key = [ty, member.class, member.name, member.descriptor];
        if let Some(target) = self.links.resolved(owner, &key) {
            return Ok(target);
        }
        let target = self.lookup(owner, ty, member)?;
        self.links.remember_resolved(owner, &key, target.clone());
        Ok(target)
    }

    fn lookup(&mut self, owner: usize, ty: &str, member: Member<'_>) -> Result<Option<(Arc<Class>, usize)>> {
        let Some(class) = self.find(owner, ty)? else { return Ok(None) };
        if let Some(index) = class.method(member.name, member.descriptor) {
            return Ok(Some((class, index)));
        }
        if matches!(member.name, "<init>" | "<clinit>") {
            return Ok(None);
        }
        let mut seen = HashSet::new();
        let mut pending = vec![class];
        while let Some(class) = pending.pop() {
            if !seen.insert(class.slot) {
                continue;
            }
            if let Some(index) = class.method(member.name, member.descriptor)
                && (!class.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::INTERFACE)
                    || class.name==member.class && class.file.methods[index].access_flags.contains(MethodAccessFlags::PRIVATE)
                    || !class.file.methods[index].access_flags.intersects(MethodAccessFlags::PRIVATE | MethodAccessFlags::STATIC)) {
                return Ok(Some((class, index)));
            }
            for name in class.interfaces.iter().chain(class.parent.iter()) {
                match self.find(class.owner, name)? {
                    Some(base) => pending.push(base),
                    None if class.parent.as_ref() == Some(name) && super::hierarchy::platform_declares(name, member) => return Ok(None),
                    None => {}
                }
            }
        }
        Ok(None)
    }

    pub fn is_a(&mut self, owner: usize, ty: &str, target: &str) -> Result<bool> {
        if ty == target || target == "java/lang/Object" {
            return Ok(true);
        }
        if let Some(assignable) = self.links.ancestry(owner, &[ty, target]) {
            return Ok(assignable);
        }
        let assignable = self.ancestry(owner, ty, target)?;
        self.links.remember_ancestry(owner, &[ty, target], assignable);
        Ok(assignable)
    }

    fn ancestry(&mut self, owner: usize, ty: &str, target: &str) -> Result<bool> {
        if let Some(interface) = super::lambda_interface(ty) {
            return self.is_a(owner, interface, target);
        }
        if ty.starts_with('[') {
            let mut source = ty;
            let mut dest = target;
            while let Some(component) = source.strip_prefix('[') {
                if matches!(dest, "java/lang/Object" | "java/lang/Cloneable" | "java/io/Serializable") { return Ok(true); }
                let Some(element) = dest.strip_prefix('[') else { return Ok(false) };
                source = component;
                dest = element;
                if let Some(target) = super::reference_type(dest) {
                    return match super::reference_type(source) {
                        Some(name) => self.is_a(owner, name, target),
                        None => Ok(source.starts_with('[') && matches!(target, "java/lang/Object" |
                            "java/lang/Cloneable" | "java/io/Serializable")),
                    };
                }
            }
            return Ok(source == dest);
        }
        let mut seen = HashSet::new();
        let mut pending = vec![(owner, ty.to_owned())];
        while let Some((id, name)) = pending.pop() {
            if name == target || self.entities.assignable(&name,target) || crate::java::assignable(&name, target) || crate::api::assignable(&name, target) {
                return Ok(true);
            }
            if !seen.insert((id, name.clone())) {
                continue;
            }
            if let Some(class) = self.metadata(id, &name)? {
                for base in class.interfaces.iter().chain(class.parent.iter()) {
                    pending.push((class.owner, base.clone()));
                }
            }
            for &base in super::hierarchy::supertypes(&name) {
                pending.push((id, base.to_owned()));
            }
        }
        Ok(false)
    }
}
