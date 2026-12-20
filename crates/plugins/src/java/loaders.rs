use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(crate) const PAPER:&str="io/papermc/paper/plugin/entrypoint/classloader/PaperPluginClassLoader";
pub(crate) const PLUGIN_LOADER:&str="org/bukkit/plugin/java/PluginClassLoader";
pub(super) const SERVER_MAIN:&str="net/minecraft/server/Main";
const SPIGOT_CONNECTION:&str="net/minecraft/server/network/ServerConnection";
pub(crate) const URL_PATH:&str="jdk/internal/loader/URLClassPath";
pub(crate) const URL_LOADER: &str = "java/net/URLClassLoader";
const BOOT_TYPES:&[&str]=&["java/lang/Comparable","java/lang/Cloneable","java/lang/Iterable","java/lang/Runnable","java/lang/AutoCloseable",
    "java/lang/constant/Constable","java/lang/constant/ConstantDesc","java/io/Serializable","java/io/Closeable",
    "java/util/Iterator","java/util/ListIterator","java/util/Map$Entry","java/util/Comparator",
    "java/util/AbstractList", "java/util/AbstractCollection", "java/util/AbstractSet", "java/util/AbstractMap",
    "java/util/AbstractSequentialList", "java/util/AbstractQueue"];

pub(crate) fn classgraph(name:&str)->bool{
    name.rsplit_once('/').is_some_and(|(package,class)|{
        (package=="io/github/classgraph"||package.ends_with("/io/github/classgraph"))&&matches!(class,"ClassGraph"|"ScanResult"|"ClassInfoList")
    })
}

fn class_parents(bytes:&[u8],interfaces:bool)->Option<Vec<String>>{
    let mut reader=ristretto_classfile::byte_reader::ByteReader::new(bytes.get(8..)?);
    let constants=ristretto_classfile::ConstantPool::from_bytes(&mut reader).ok()?;
    reader.read_u16().ok()?;
    reader.read_u16().ok()?;
    let parent=reader.read_u16().ok()?;
    let mut parents=Vec::new();
    if parent!=0{parents.push(constants.try_get_class(parent).ok()?.to_rust_string());}
    if interfaces{
        for _ in 0..reader.read_u16().ok()?{
            parents.push(constants.try_get_class(reader.read_u16().ok()?).ok()?.to_rust_string());
        }
    }
    Some(parents)
}

impl Execution<'_> {
    pub(super) fn classpath_entries(&self,owner:usize)->Result<Vec<(usize,String)>>{
        let mut names=Vec::new();
        let mut seen=std::collections::HashSet::new();
        let loaders=&self.vm.classes.loaders;
        let mut bytes=0usize;
        for id in std::iter::once(owner).chain(loaders[owner].imports.iter().copied()){
            for archive in loaders[id].archives(){
                for path in archive.names(){
                    if path=="META-INF/MANIFEST.MF"||path.ends_with('/')||!seen.insert(path){continue;}
                    bytes=bytes.saturating_add(path.len());
                    if names.len()>=65_536||bytes>8*1024*1024{return Err(Fault::invalid("class path too large"));}
                    names.push((id,path.to_owned()));
                }
            }
        }
        Ok(names)
    }

    fn scanned_subclasses(&mut self,scan:Value,base:Value,mode:&str)->Result<Vec<Value>>{
        let owner=self.object(scan)?.owner;
        let target=self.text(base)?.replace('.',"/");
        let packages=self.field(scan,"packages");
        let mut filters=Vec::new();
        if packages!=Value::Null{
            for &item in self.vm.heap.values(packages)?.iter(){
                let package=self.text(item)?.replace('.',"/");
                if package.is_empty()||package=="*"{filters.clear();break;}
                filters.push(format!("{}/",package.trim_end_matches("/*")));
            }
        }
        let mut matches=Vec::new();
        let mut children=std::collections::HashMap::<String,Vec<(usize,String)>>::new();
        let mut total=0usize;
        for (id,path) in self.classpath_entries(owner)?{
            let Some(name)=path.strip_suffix(".class")else{continue};
            if name.starts_with("META-INF/")||name=="module-info"{continue;}
            if mode=="getClassesWithAnnotation"&&!filters.is_empty()&&!filters.iter().any(|prefix|name.starts_with(prefix)){continue;}
            let Some(bytes)=self.vm.classes.loaders[id].read(&path)?else{continue};
            total=total.saturating_add(bytes.len());
            if total>256<<20{return Err(Fault::invalid("class graph exceeds 256 MiB"));}
            self.charge(16+bytes.len()/32)?;
            if mode=="getClassesWithAnnotation"{
                let class=self.vm.heap.class_object(id,name)?;
                let annotation=self.vm.heap.class_object(owner,&target)?;
                if self.annotations_api(Member::new("java/lang/Class","isAnnotationPresent","(Ljava/lang/Class;)Z"),class,&[annotation])?.truth(){
                    matches.push((name.to_owned(),id));
                }
                continue;
            }
            for parent in class_parents(&bytes,mode=="getClassesImplementing").unwrap_or_default(){children.entry(parent).or_default().push((id,name.to_owned()));}
        }
        let mut pending=vec![target.clone()];
        while let Some(parent)=pending.pop(){
            for (id,name) in children.remove(&parent).unwrap_or_default(){
                if name!=target&&(filters.is_empty()||filters.iter().any(|prefix|name.starts_with(prefix))){
                    matches.push((name.clone(),id));
                }
                pending.push(name);
            }
        }
        matches.sort_unstable();
        matches.dedup();
        matches.into_iter().map(|(name,id)|self.resolve_class(id,&name,false,true)).collect()
    }

    pub(super) fn classgraph_call(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let result=match m.name{
            "<init>"=>Value::Null,
            "enableAllInfo"|"enableClassInfo"|"enableAnnotationInfo"=>this,
            "acceptPackages"=>{
                self.put(this,"packages",arg(args,0)?)?;
                this
            }
            "scan"=>self.copy_object(this,crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?)?,
            "getSubclasses"|"getClassesImplementing"|"getClassesWithAnnotation"=>{
                if self.field(this,"closed").truth(){return Err(Fault::new("java/lang/IllegalArgumentException","scan result is closed"));}
                let classes=self.scanned_subclasses(this,arg(args,0)?,m.name)?;
                self.allocate(crate::vm::reference_type(m.result()).ok_or_else(||Fault::missing(&m))?,Data::Values(classes))?
            }
            "loadClasses"=>{
                let mut classes=self.vm.heap.values(this)?.into_owned();
                if let Some(&base @ Value::Ref(_))=args.first(){
                    let mut checked=Vec::new();
                    for class in classes{
                        if self.virtual_call(base,"isAssignableFrom","(Ljava/lang/Class;)Z",&[class])?.truth(){checked.push(class);}
                        else if !args.get(1).is_some_and(|v|v.truth()){return Err(Fault::new("java/lang/IllegalArgumentException","class is not assignable"));}
                    }
                    classes=checked;
                }
                self.list(classes)?
            }
            "close"=>{self.put(this,"closed",true.into())?;Value::Null}
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn unnamed_module(&mut self,loader:Value)->Result<Value>{
        let module=self.field(loader,"unnamedModule");
        if module!=Value::Null{return Ok(module);}
        let module=self.vm.heap.allocate(self.object(loader)?.owner,"java/lang/Module",Data::Empty)?;
        self.put(module,"loader",loader)?;
        self.put(loader,"unnamedModule",module)?;
        Ok(module)
    }

    pub(super) fn archive_url(&mut self,owner:usize,path:&std::path::Path)->Result<Value>{
        let path=std::path::absolute(path)?;
        let file=self.vm.heap.allocate(owner,"java/io/File",Data::Text(path.to_string_lossy().into_owned()))?;
        let url=self.vm.heap.allocate(owner,"java/net/URL",Data::Text(super::uri::file_url(&path)?))?;
        self.put(url,"file",file)?;
        Ok(url)
    }

    pub(crate) fn loader_object(&mut self, owner: usize) -> Result<Value> {
        let mut instance = self.vm.classes.loaders[owner].instance;
        if instance == Value::Null {
            let path=self.vm.classes.loaders[owner].jar.path.clone();
            let url=self.archive_url(owner,&path)?;
            let urls=self.vm.heap.allocate(owner,"java/util/ArrayList",Data::Values(vec![url]))?;
            let platform=self.vm.plugins[owner].info.platform;
            let paper=platform==crate::Platform::Paper;
            let class=match platform{crate::Platform::Paper=>PAPER,crate::Platform::Bukkit=>PLUGIN_LOADER,_=>URL_LOADER};
            instance = self.vm.heap.allocate(owner, class, Data::Empty)?;
            if class == PLUGIN_LOADER {
                let description = self.vm.heap.allocate(owner, "org/bukkit/plugin/PluginDescriptionFile", Data::Empty)?;
                self.put(instance, "description", description)?;
            }
            if paper{
                let libraries=self.vm.heap.allocate(owner,URL_LOADER,Data::Empty)?;
                let entries=self.vm.heap.allocate(owner,"java/util/ArrayList",Data::Values(Vec::new()))?;
                self.put(libraries,"urls",entries)?;
                self.put(instance,&format!("{PAPER}.libraryLoader"),libraries)?;
            }
            self.put(instance,"urls",urls)?;
            self.vm.classes.loaders[owner].instance = instance;
        }
        Ok(instance)
    }

    pub(super) fn resolve_class(&mut self,owner:usize,name:&str,initialize:bool,parents:bool)->Result<Value>{
        if name.starts_with("<hidden>/"){return Err(Fault::new("java/lang/ClassNotFoundException",name));}
        let name=if name==SPIGOT_CONNECTION{crate::api::ACCEPTOR}else{name};
        let owner=if let Some(class)=self.vm.classes.find(owner,name)?{
            if initialize{self.initialize(&class)?;}
            class.owner
        }else if parents&&(self.native_class(name)||BOOT_TYPES.contains(&name)){owner}
        else{return Err(Fault::new("java/lang/ClassNotFoundException",name));};
        self.vm.heap.class_object(owner,name)
    }

    pub(crate) fn loader_path(&mut self,loader:Value)->Result<Value>{
        let current=self.field(loader,"ucp");
        if current!=Value::Null{return Ok(current);}
        let path=self.new_object(URL_PATH)?;
        let queue=self.allocate("java/util/ArrayDeque",Data::Values(Vec::new()))?;
        self.put(queue,"libraryLoader",loader)?;
        self.put(path,"unopenedUrls",queue)?;
        self.put(path,"path",self.field(loader,"urls"))?;
        self.put(loader,"ucp",path)?;
        Ok(path)
    }

    pub(super) fn add_class_url(&mut self, owner: usize, loader: Value, url: Value) -> Result<()> {
        let path = self.field(url, "file");
        if path == Value::Null {
            return Err(Fault::new("java/net/MalformedURLException", "only local plugin libraries can be loaded"));
        }
        let path = self.input_path(path)?.0;
        self.vm.classes.add_library(owner,&path,loader)
    }

    fn loaded_package(&mut self,loader:Value,name:&str,source:&str)->Result<Value>{
        let package=self.vm.heap.allocate(self.object(loader)?.owner,"java/lang/Package",Data::Text(name.to_owned()))?;
        let source=self.string(source)?;
        self.put(package,"sourceClass",source)?;
        self.put(loader,&format!("package.{name}"),package)?;
        Ok(package)
    }

    pub(super) fn loader_resource(&self,owner:usize,path:&str,local:bool)->Result<(usize,String)>{
        let loaders=&self.vm.classes.loaders;
        let sources=std::iter::once(owner).chain(loaders[owner].imports.iter().copied().filter(|_|!local));
        for id in sources.clone(){
            if loaders[id].archives().any(|jar|jar.contains_resource(path)){return Ok((id,path.to_owned()));}
        }
        if path.ends_with(".kotlin_builtins")&&!path.contains(".."){
            let canonical=path.rsplit_once("/kotlin/").map_or_else(||path.to_owned(),|(_,tail)|format!("kotlin/{tail}"));
            let suffix=format!("/{canonical}");
            for id in sources{
                for jar in loaders[id].archives(){
                    if let Some(name)=jar.paths().find(|name|*name==canonical||name.ends_with(&suffix)){
                        return Ok((id,name.to_owned()));
                    }
                }
            }
        }
        Ok((owner,path.to_owned()))
    }

    pub(super) fn loaders(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args,0);
        let owner = self.object(this).map_or(self.owner, |o| o.owner);
        let result = match (m.class, m.name) {
            ("java/lang/Package", name) if name.starts_with("getImplementation") || name.starts_with("getSpecification") => {
                if let Some(value)=self.object(this)?.get(name){return Ok(Some(value));}
                let attr = if let Some(field) = name.strip_prefix("getImplementation") {
                    format!("implementation-{}",field.to_ascii_lowercase())
                } else { format!("specification-{}",name["getSpecification".len()..].to_ascii_lowercase()) };
                let Ok(class)=self.text(self.field(this,"sourceClass"))else{return Ok(Some(Null));};
                let (jar,_)=self.vm.classes.loaders[owner].definition(class);
                let value=jar.attributes.get(&attr).cloned();
                if let Some(value) = value { self.string(value)? } else { Null }
            }
            (_,"getPackages"|"getDefinedPackages")=>{
                let loader=if this==Null{self.loader_object(owner)?}else{this};
                let mut packages=std::collections::BTreeMap::new();
                for (key,value) in &self.object(loader)?.fields{
                    if let Some(name)=key.strip_prefix("package."){packages.insert(name.to_owned(),*value);}
                }
                let sources=self.vm.classes.loaders[owner].loaded.keys().cloned().collect::<Vec<_>>();
                for source in sources{
                    let Some((prefix,_))=source.rsplit_once('/')else{continue};
                    let name=prefix.replace('/',".");
                    if !packages.contains_key(&name){
                        let package=self.loaded_package(loader,&name,&source)?;
                        packages.insert(name,package);
                    }
                }
                if m.name=="getPackages"{
                    let mut platform=vec!["java/lang/Object","java/util/Map","java/io/File","java/net/URI"];
                    if !self.vm.plugins[owner].info.platform.proxy(){platform.extend(["org/bukkit/Bukkit","org/bukkit/plugin/java/JavaPlugin",PAPER]);}
                    for source in platform{
                        if let Some((prefix,_))=source.rsplit_once('/'){
                            let name=prefix.replace('/',".");
                            packages.insert(name.clone(),self.named("java/lang/Package",&name)?);
                        }
                    }
                }
                self.allocate(m.result(),Data::Values(packages.into_values().collect()))?
            }
            ("java/lang/Package","getName")=>self.string(self.text(this)?.to_owned())?,
            ("java/lang/Package","isSealed")=>(self.field(this,"sealBase")!=Null&&(args.is_empty()||self.equal(self.field(this,"sealBase"),first()?))).into(),
            (_,"getPackage"|"getDefinedPackage"|"definePackage")=>{
                let name=self.text(first()?)?.to_owned();
                let key=format!("package.{name}");
                let existing=self.field(this,&key);
                if m.name=="definePackage"{
                    if existing!=Null{return Err(Fault::new("java/lang/IllegalArgumentException",name));}
                    let package=self.allocate("java/lang/Package",Data::Text(name))?;
                    for (key,&value) in ["getSpecificationTitle","getSpecificationVersion","getSpecificationVendor",
                        "getImplementationTitle","getImplementationVersion","getImplementationVendor","sealBase"].iter().zip(&args[1..]){
                        self.put(package,key,value)?;
                    }
                    self.put(this,&key,package)?;
                    package
                }else if existing!=Null{existing}
                else{
                    let package=name.replace('.',"/");
                    let source=self.vm.classes.loaders[owner].loaded.keys()
                        .find(|full|full.rsplit_once('/').is_some_and(|(p,_)|p==package)).cloned();
                    if let Some(source)=source{
                        self.loaded_package(this,&name,&source)?
                    }else{Null}
                }
            }
            (_,"getUnnamedModule")=>self.unnamed_module(this)?,
            (_, "registerAsParallelCapable") => true.into(),
            (_, "getSystemClassLoader" | "getPlatformClassLoader") => self.loader_object(owner)?,
            (URL_LOADER, "<init>" | "newInstance") => {
                let loader = if this == Null { self.allocate(URL_LOADER,Data::Empty)? } else { this };
                let index = usize::from(m.descriptor.starts_with("(Ljava/lang/String;"));
                let urls = arg(args, index)?;
                let parent = args.get(index + 1).copied().unwrap_or(self.loader_object(owner)?);
                self.put(loader,"parent",parent)?;
                let entries=self.vm.heap.values(urls)?.to_vec();
                for &url in &entries{self.add_class_url(owner,loader,url)?;}
                let list=self.list(entries)?;
                self.put(loader,"urls",list)?;
                if this == Null { loader } else { Null }
            }
            (_, "<init>") => {
                self.put(this,"parent",args.last().copied().unwrap_or_default())?;
                Null
            }
            (_, "addURL") => {
                let url = first()?;
                self.add_class_url(owner,this,url)?;
                let urls=self.field(this,"urls");
                self.vm.heap.append_element(urls,url)?;
                Null
            }
            (_, "getURLs") => {
                let list = self.vm.heap.values(self.field(this,"urls")).unwrap_or_default().to_vec();
                self.allocate("[Ljava/net/URL;",Data::Values(list))?
            }
            (_, "getParent") => self.field(this,"parent"),
            (PLUGIN_LOADER, "getPlugin") => self.vm.plugins[owner].instance,
            (_, "loadClass" | "findClass" | "findLoadedClass") => {
                let class = self.text(first()?)?.replace('.',"/");
                let existing = self.vm.classes.loaders[owner].loaded.get(&class).map(|c| c.owner);
                if m.name == "findLoadedClass" && existing.is_none() { return Ok(Some(Null)); }
                match self.resolve_class(owner,&class,false,m.name=="loadClass"){
                    Ok(value)=>value,
                    Err(e) if e.class=="java/lang/ClassNotFoundException"&&m.name=="loadClass"=>{
                        let Some(result)=self.override_call(this,"findClass","(Ljava/lang/String;)Ljava/lang/Class;",&[first()?])? else{return Err(e)};
                        result
                    }
                    Err(e)=>return Err(e),
                }
            }
            (_,"defineClass") if m.descriptor.contains("[B")=>{
                if self.owner!=owner{return Err(Fault::new("java/lang/SecurityException","cannot define a class in another plugin"));}
                let offset=usize::from(m.descriptor.starts_with("(Ljava/lang/String;"));
                let name=if offset==1&&first()?!=Null{self.text(first()?)?.replace('.',"/")}else{String::new()};
                let start=arg(args,offset+1)?.int()? as usize;
                let count=arg(args,offset+2)?.int()? as usize;
                self.charge(count/8+1)?;
                let bytes=self.bytes(arg(args,offset)?)?.get(start..start.saturating_add(count))
                    .ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid class byte range"))?.to_vec();
                let class=self.vm.classes.define(owner,&name,&bytes).map_err(|e|{
                    if e.class=="java/lang/VerifyError"{Fault::new("java/lang/ClassFormatError",e.to_string())}else{e}
                })?;
                let result=self.vm.heap.class_object(owner,&class.name)?;
                self.put(result,"loader",this)?;
                result
            }
            (_, "getClassLoadingLock") => this,
            (_, "resolveClass") => {
                let name = self.text(first()?)?.to_owned();
                if !self.native_class(&name) { self.vm.classes.required(owner,&name)?; }
                Null
            }
            (_, "getResource" | "getResourceAsStream" | "findResource" | "getSystemResource" | "getSystemResourceAsStream") => {
                let path = self.text(first()?)?.to_owned();
                if self.field(this,"closed").truth() { return Ok(Some(Null)); }
                let (source,path)=self.loader_resource(owner,&path,m.name=="findResource")?;
                if m.name.ends_with("AsStream") { self.resource(source,&path)? } else { self.resource_url(source,&path)? }
            }
            (_, "getResources" | "getSystemResources" | "findResources") => {
                let path = self.text(first()?)?.to_owned();
                let mut sources = vec![owner];
                if m.name != "findResources" { sources.extend_from_slice(&self.vm.classes.loaders[owner].imports); }
                let mut items = Vec::new();
                for id in sources {
                    let item = self.resource_url(id,&path)?;
                    if item != Null { items.push(item); }
                }
                self.enumeration(items)?
            }
            (_, "close") => {
                self.put(this,"closed",true.into())?;
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
