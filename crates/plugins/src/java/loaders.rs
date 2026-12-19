use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const PAPER:&str="io/papermc/paper/plugin/entrypoint/classloader/PaperPluginClassLoader";
pub(crate) const URL_PATH:&str="jdk/internal/loader/URLClassPath";
pub(crate) const URL_LOADER: &str = "java/net/URLClassLoader";

impl Execution<'_> {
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
            let paper=self.vm.plugins[owner].info.platform==crate::Platform::Paper;
            instance = self.vm.heap.allocate(owner, if paper{PAPER}else{URL_LOADER}, Data::Empty)?;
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
        if std::env::var_os("CALCITE_TRACE_JAR").is_some()&&name.starts_with("org/mvplugins/multiverse/")&&name.contains("InventoriesConfig"){eprintln!("TRACE_CLASS {name} owner={owner} source={} requesting={}",self.owner,self.principal);}
        if name.starts_with("<hidden>/"){return Err(Fault::new("java/lang/ClassNotFoundException",name));}
        let owner=if let Some(class)=self.vm.classes.find(owner,name)?{
            if initialize{self.initialize(&class)?;}
            class.owner
        }else if parents&&self.native_class(name){owner}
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
        let path = self.file_path(path)?;
        self.vm.classes.add_library(owner,&path,loader)
    }

    fn loaded_package(&mut self,loader:Value,name:&str,source:&str)->Result<Value>{
        let package=self.vm.heap.allocate(self.object(loader)?.owner,"java/lang/Package",Data::Text(name.to_owned()))?;
        let source=self.string(source)?;
        self.put(package,"sourceClass",source)?;
        self.put(loader,&format!("package.{name}"),package)?;
        Ok(package)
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
                if m.name.ends_with("AsStream") { self.resource(owner,&path)? } else { self.resource_url(owner,&path)? }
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
