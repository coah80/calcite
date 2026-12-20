use ristretto_classfile::attributes::Attribute;

use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use super::arg;
use super::members::{CONSTRUCTOR, METHOD, FIELD};

fn native_members(class:&str)->&'static [&'static str]{
    match class{
        "net/minecraft/network/codec/IdDispatchCodec"=>&[
            "net/minecraft/network/codec/IdDispatchCodec$Entry",
            "net/minecraft/network/codec/IdDispatchCodec$Builder",
        ],
        _=>crate::api::internals::nested(class),
    }
}

impl Execution<'_> {
    pub(super) fn named_module(&mut self,module:&str)->Result<Value>{
        let value=self.named("java/lang/Module",module)?;
        let name=self.vm.heap.intern(module)?;
        self.put(value,"name",name)?;
        Ok(value)
    }

    pub(super) fn class_value(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.name=="<init>"{self.object_mut(this)?.data=Data::Map(Vec::new());return Ok(Some(Value::Null));}
        let ty=arg(args,0)?;
        if ty==Value::Null{return Err(Fault::null());}
        let entry=self.pairs(this)?.iter().position(|&(key,_)|key==ty);
        let result=match m.name{
            "get"=>{
                if let Some(index)=entry{return Ok(Some(self.pairs(this)?[index].1));}
                let computed=self.virtual_call(this,"computeValue","(Ljava/lang/Class;)Ljava/lang/Object;",&[ty])?;
                if let Some(&(_,value))=self.pairs(this)?.iter().find(|&&(key,_)|key==ty){value}else{
                    self.map_put(this,ty,computed)?;
                    computed
                }
            }
            "remove"=>{
                if let Some(index)=entry{self.pairs_mut(this)?.remove(index);}
                Value::Null
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn module_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let name=self.field(this,"name");
        Ok(Some(match m.name{
            "getLayer"=>if name==Value::Null{Value::Null}else{self.named("java/lang/ModuleLayer","boot")?},
            "getName"=>name,
            "isNamed"=>(name!=Value::Null).into(),
            "isExported"=>{
                let package=self.text(arg(args,0)?)?;
                (name==Value::Null||args.get(1)==Some(&this)||package.starts_with("java.")||package.starts_with("javax.")).into()
            }
            "getClassLoader"=>self.field(this,"loader"),
            "addOpens"=>this,
            "addReads"|"canRead"=>{
                let target=arg(args,0)?;
                if target==Value::Null{return Err(Fault::null());}
                let reads=self.field(this,"reads");
                let known=target==this||name==Value::Null||self.text(self.field(target,"name")).ok()==Some("java.base")
                    ||reads!=Value::Null&&self.vm.heap.values(reads)?.contains(&target);
                if m.name=="canRead"{return Ok(Some(known.into()));}
                if !known{
                    if reads==Value::Null{
                        let list=self.list(vec![target])?;
                        self.put(this,"reads",list)?;
                    }else{self.add_element(reads,target,false)?;}
                }
                this
            }
            "getResourceAsStream"=>{
                if name!=Value::Null{return Ok(Some(Value::Null));}
                let path=self.text(arg(args,0)?)?.trim_start_matches('/').to_owned();
                let loader=self.field(this,"loader");
                let path=self.string(path)?;
                self.virtual_call(loader,"getResourceAsStream","(Ljava/lang/String;)Ljava/io/InputStream;",&[path])?
            }
            _=>return Ok(None),
        }))
    }

    pub(super) fn reflection(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        if m.name == "forName" {
            let name = self.text(arg(args, 0)?)?.replace('.', "/");
            let owner=args.get(2).and_then(|&loader|self.object(loader).ok()).map_or(self.owner,|o|o.owner);
            let initialize=args.get(1).is_none_or(|v|v.truth());
            if let Some(&loader)=args.get(2)&&loader!=Value::Null&&!name.starts_with('['){
                let class=self.virtual_call(loader,"loadClass","(Ljava/lang/String;)Ljava/lang/Class;",&[arg(args,0)?])?;
                if class==Value::Null{return Err(Fault::new("java/lang/ClassNotFoundException",name));}
                if initialize&&let Some(info)=self.vm.classes.find(self.object(class)?.owner,&name)?{self.initialize(&info)?;}
                return Ok(Some(class));
            }
            return self.resolve_class(owner,&name,initialize,true).map(Some);
        }
        let owner = self.object(this)?.owner;
        let class = self.text(this)?.to_owned();
        let value = match m.name {
            "getName" | "getTypeName" if class.starts_with("<hidden>/")=>{
                let (_,rest)=class.split_once('/').ok_or_else(Fault::null)?;
                let (suffix,name)=rest.split_once('/').ok_or_else(Fault::null)?;
                self.string(format!("{}/0x{suffix}",name.replace('/',".")))?
            }
            "getCanonicalName" if class.starts_with("<hidden>/")||crate::vm::lambda_interface(&class).is_some()=>Value::Null,
            "getSimpleName" if crate::vm::lambda_interface(&class).is_some()=>self.string(class.rsplit('/').next().unwrap_or_default())?,
            "getNestHost"|"getNestMembers"=>{
                let host=self.nest_host(this)?;
                if m.name=="getNestHost"{host}else{
                    let owner=self.object(host)?.owner;
                    let name=self.text(host)?.to_owned();
                    let mut members=vec![host];
                    if let Some(info)=self.vm.classes.metadata(owner,&name)?{
                        for attribute in &info.file.attributes{
                            if let Attribute::NestMembers{class_indexes,..}=attribute{
                                self.charge(class_indexes.len())?;
                                for &index in class_indexes{
                                    let member=self.vm.heap.class_object(info.owner,info.class_name(index)?)?;
                                    if self.nest_host(member)?==host{members.push(member);}
                                }
                            }
                        }
                    }else{
                        for &member in native_members(&name){
                            members.push(self.vm.heap.class_object(owner,member)?);
                        }
                    }
                    self.allocate("[Ljava/lang/Class;",Data::Values(members))?
                }
            }
            "getName" | "getTypeName" => self.string(class.replace('/', "."))?,
            "getSimpleName" => self.string(class.rsplit(['/', '$']).next().unwrap_or_default())?,
            "getCanonicalName" => self.string(class.replace(['/', '$'], "."))?,
            "getPackage" => {
                let name = class.rsplit_once('/').map_or("", |p| p.0).replace('/', ".");
                let package=self.vm.heap.allocate(owner, "java/lang/Package", Data::Text(name))?;
                self.put(package,"sourceClass",this)?;
                package
            }
            "getPackageName" => {
                let leaf=class.trim_start_matches('[');
                let ty=leaf.strip_prefix('L').and_then(|s|s.strip_suffix(';')).unwrap_or(leaf);
                if super::PRIMITIVES.iter().any(|p|p.0==ty||leaf!=class&&p.1==ty){
                    self.vm.heap.intern("java.lang")?
                }else{self.string(ty.rsplit_once('/').map_or("",|p|p.0).replace('/',"."))?}
            }
            "desiredAssertionStatus" => false.into(),
            "getModule"=>{
                let leaf=class.trim_start_matches('[');
                let ty=leaf.strip_prefix('L').and_then(|s|s.strip_suffix(';')).unwrap_or(leaf);
                if ty.starts_with("java/")||ty.starts_with("javax/")||ty.len()==1&&class.starts_with('[')||super::PRIMITIVES.iter().any(|p|p.0==ty){
                    let module=match ty{
                        s if s.starts_with("java/sql/")||s.starts_with("javax/sql/")=>"java.sql",
                        s if s.starts_with("java/util/logging/")=>"java.logging",
                        s if s.starts_with("java/awt/")||s.starts_with("javax/imageio/")=>"java.desktop",
                        s if s.starts_with("javax/xml/")=>"java.xml",
                        _=>"java.base",
                    };
                    self.named_module(module)?
                }else{
                    let loader=self.virtual_call(this,"getClassLoader","()Ljava/lang/ClassLoader;",&[])?;
                    self.unnamed_module(loader)?
                }
            }
            "getRecordComponents"=>{
                let mut components=Vec::new();
                if let Some(info)=self.vm.classes.metadata(owner,&class)?
                    &&info.parent.as_deref()==Some("java/lang/Record")
                    &&let Some(records)=info.file.attributes.iter().find_map(|a|if let Attribute::Record{records,..}=a{Some(records)}else{None}){
                    for record in records{
                        components.push(self.reflected(this,super::members::RECORD_COMPONENT,info.utf8(record.name_index)?,info.utf8(record.descriptor_index)?,1)?);
                    }
                }else if class=="net/minecraft/network/codec/IdDispatchCodec$Entry"{
                    for (name,desc,_) in super::members::catalog::methods(&class){
                        components.push(self.reflected(this,super::members::RECORD_COMPONENT,name,&desc[2..],1)?);
                    }
                }else{return Ok(Some(Value::Null));}
                self.allocate("[Ljava/lang/reflect/RecordComponent;",Data::Values(components))?
            }
            "isRecord" if class=="net/minecraft/network/codec/IdDispatchCodec$Entry"=>true.into(),
            "isRecord" => self.vm.classes.metadata(owner,&class)?.is_some_and(|info|
                info.parent.as_deref()==Some("java/lang/Record") && info.file.attributes.iter().any(|attribute|matches!(attribute,Attribute::Record{..}))
            ).into(),
            "isHidden"=>(class.starts_with("<hidden>/")||crate::vm::lambda_interface(&class).is_some()).into(),
            "isArray" => class.starts_with('[').into(),
            "isPrimitive" => super::members::PRIMITIVES.iter().any(|(n,_,_)|class==*n).into(),
            "getClassLoader" if class.starts_with("java/")||class.trim_start_matches('[').starts_with("Ljava/")
                ||class.starts_with('[')&&class.trim_start_matches('[').len()==1||super::PRIMITIVES.iter().any(|p|p.0==class)=>Value::Null,
            "getClassLoader" => {
                if self.field(this,"loader")!=Value::Null{return Ok(Some(self.field(this,"loader")));}
                let (_, loader) = self.vm.classes.loaders[owner].definition(&class);
                if loader == Value::Null { self.loader_object(owner)? } else { loader }
            }
            "getProtectionDomain" => {
                let (archive,_) = self.vm.classes.loaders[owner].definition(&class);
                let path=archive.path.clone();
                let url=self.archive_url(owner,&path)?;
                let code = self.allocate("java/security/CodeSource",Data::Empty)?;
                self.put(code,"location",url)?;
                let domain = self.allocate("java/security/ProtectionDomain",Data::Empty)?;
                self.put(domain,"code",code)?;
                domain
            }
            "getTypeParameters"=>self.type_variables(this,this,None)?,
            "getInterfaces"|"getGenericInterfaces"|"getAnnotatedInterfaces"=>self.interfaces(this,m)?,
            "getSuperclass"|"getGenericSuperclass"|"getAnnotatedSuperclass"=>{
                let parent=self.superclass(this,m.name!="getSuperclass")?;
                if m.name=="getAnnotatedSuperclass"{self.annotated_type(parent)?}else{parent}
            }
            "isInstance" => self.is_instance(arg(args, 0)?, &class)?.into(),
            "asSubclass" => {
                let base = self.text(arg(args,0)?)?.to_owned();
                if !self.vm.classes.is_a(owner,&class,&base)? {
                    return Err(Fault::new("java/lang/ClassCastException",format!("{class} is not a {base}")));
                }
                this
            }
            "isAssignableFrom" => {
                let owner=self.object(arg(args,0)?)?.owner;
                let other = self.text(arg(args, 0)?)?.to_owned();
                self.vm.classes.is_a(owner, &other, &class)?.into()
            }
            "cast" => {
                let value = arg(args, 0)?;
                if value != Value::Null && !self.is_instance(value, &class)? {
                    return Err(Fault::new("java/lang/ClassCastException", class));
                }
                value
            }
            "newInstance" => self.in_loader(owner,|exec| -> Result<Value> {
                let object=exec.new_object(&class)?;
                exec.invoke(Member::new(&class,"<init>","()V"),Some(object),&[],true)?;
                Ok(object)
            })?,
            "getDeclaredMethod" | "getMethod" | "getConstructor" | "getDeclaredConstructor" => {
                let ctor = m.name.ends_with("Constructor");
                let name = if ctor { "<init>" } else { self.text(arg(args, 0)?)? }.to_owned();
                let types = arg(args, usize::from(!ctor))?;
                let params = if types == Value::Null { "()".into() } else { self.method_params(&self.vm.heap.values(types)?)? };
                self.lookup_member(this, if ctor { CONSTRUCTOR } else { METHOD }, &name, &params, m.name.contains("Declared"))?
            }
            "getDeclaredField" | "getField" => {
                let name = self.text(arg(args, 0)?)?.to_owned();
                self.lookup_member(this, FIELD, &name, "", m.name.contains("Declared"))?
            }
            "getDeclaredConstructors" | "getDeclaredMethods" | "getDeclaredFields" | "getConstructors" | "getMethods" | "getFields" => {
                let kind = if m.name.ends_with("Fields") { FIELD } else if m.name.ends_with("Methods") { METHOD } else { CONSTRUCTOR };
                self.declared_members(this, kind, !m.name.contains("Declared"))?
            }
            "getDeclaredClasses"|"getClasses"=>self.member_classes(owner,&class,m.name=="getClasses")?,
            "descriptorString"=>self.string(super::members::descriptor(&class))?,
            "arrayType"=>{
                if class=="void"||class.bytes().take_while(|&c|c==b'[').count()>=255{
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid array component type"));
                }
                self.vm.heap.class_object(owner,&format!("[{}",super::members::descriptor(&class)))?
            }
            "getComponentType"|"componentType" => if let Some(desc) = class.strip_prefix('[') {
                self.class_for_descriptor(owner, desc)?
            } else { Value::Null },
            "isAnonymousClass" | "isLocalClass" | "isMemberClass" | "getDeclaringClass" | "getEnclosingClass" | "getEnclosingMethod" | "getEnclosingConstructor" => {
                let info = self.vm.classes.metadata(owner, &class)?;
                let inner = info.as_ref().and_then(|ty| ty.file.attributes.iter().find_map(|attribute| match attribute {
                    Attribute::InnerClasses { classes, .. } => classes.iter().find(|c| c.class_info_index == ty.file.this_class),
                    _ => None,
                }));
                let enclosing = info.as_ref().and_then(|ty| ty.file.attributes.iter().find_map(|attribute| match attribute {
                    Attribute::EnclosingMethod { class_index,method_index,.. } => Some((*class_index,*method_index)),
                    _ => None,
                }));
                let outer = inner.filter(|c| c.outer_class_info_index != 0).map(|c| c.outer_class_info_index);
                let native_outer=if info.is_none()&&crate::vm::lambda_interface(&class).is_none(){class.rsplit_once('$').map(|(name,_)|name)}else{None};
                let anonymous = inner.is_some_and(|c| c.name_index == 0);
                match m.name {
                    "isAnonymousClass" => anonymous.into(),
                    "isLocalClass" => (enclosing.is_some() && !anonymous).into(),
                    "isMemberClass" => (outer.is_some()||native_outer.is_some()).into(),
                    "getEnclosingMethod"|"getEnclosingConstructor"=>{
                        if let (Some(info),Some((outer,index)))=(info,enclosing)&&index!=0{
                            let ty=info.class_name(outer)?;
                            let member=info.named(ty,index)?;
                            let kind=if m.name=="getEnclosingMethod"{METHOD}else{CONSTRUCTOR};
                            if (kind==CONSTRUCTOR)==(member.name=="<init>")&&let Some(class)=self.vm.classes.metadata(owner,ty)?
                                && let Some(i)=class.method(member.name,member.descriptor){
                                let target=self.vm.heap.class_object(class.owner,ty)?;
                                self.reflected(target,kind,member.name,member.descriptor,class.file.methods[i].access_flags.bits())?
                            }else{Value::Null}
                        }else{Value::Null}
                    }
                    _ => {
                        let enclosing = if m.name == "getEnclosingClass" { enclosing.map(|v|v.0).or(outer) } else { outer };
                        if let Some(index) = enclosing && let Some(ty) = info {
                            self.vm.heap.class_object(owner,ty.class_name(index)?)?
                        } else if let Some(native)=native_outer{self.vm.heap.class_object(owner,native)?}
                        else { Value::Null }
                    }
                }
            }
            "isEnum" | "isInterface" | "isAnnotation" | "isSynthetic" | "getModifiers" => {
                let flags=if let Some(info)=self.vm.classes.metadata(owner,&class)?{
                    let inner=info.file.attributes.iter().find_map(|attr|match attr{
                        Attribute::InnerClasses{classes,..}=>classes.iter().find(|c|c.class_info_index==info.file.this_class)
                            .map(|c|c.access_flags.bits()),
                        _=>None,
                    });
                    i32::from(inner.unwrap_or(info.file.access_flags.bits()) & !0x20)
                }else if crate::vm::lambda_interface(&class).is_some(){0x1010}
                else if class.starts_with('[')||super::members::PRIMITIVES.iter().any(|(name,_,_)|class==*name){0x411}
                else if class==super::unicode_blocks::SCRIPT||!super::enum_constants(&class).is_empty()||crate::api::enum_class(&class){0x4011}
                else if super::annotations::native(&class){0x2601}
                else if crate::api::internals::interface(&class)||self.vm.classes.entities.contains(&class)||class.starts_with("java/util/function/")||matches!(class.as_str(),
                    "java/lang/annotation/Annotation"|"java/lang/CharSequence"|"java/lang/Iterable"|"java/lang/Comparable"|"java/lang/AutoCloseable"|"java/lang/Cloneable"|
                    "java/lang/Runnable"|"java/lang/reflect/Type"|"java/lang/reflect/Member"|"java/lang/reflect/GenericDeclaration"|
                    "java/lang/reflect/AnnotatedElement"|"java/io/Serializable"|"java/io/Closeable"|"java/util/List"|"java/util/Map"|
                    "java/util/SequencedCollection"|"java/util/SequencedSet"|"java/util/SequencedMap"|"java/util/Deque"|"java/util/Queue"|
                    "java/util/Map$Entry"|"java/util/Set"|"java/util/Iterator"|"java/util/Collection"|"java/util/Comparator"|
                    "org/bukkit/event/Listener"|"org/bukkit/entity/Entity"|"org/bukkit/entity/Player"|"org/bukkit/Server"|"org/bukkit/plugin/Plugin"|
                    "org/bukkit/World"|"org/bukkit/command/CommandSender"|"org/bukkit/permissions/Permissible"){0x601}
                else if matches!(class.as_str(),"java/lang/String"|"java/lang/Class"|"java/lang/StringBuilder"|"java/lang/StringBuffer")
                    ||super::members::PRIMITIVES.iter().any(|(_,_,name)|class==*name){17}
                else{1};
                match m.name {
                    "isEnum" => (flags & 0x4000 != 0).into(),
                    "isInterface" => (flags & 0x200 != 0).into(),
                    "isAnnotation" => (flags & 0x2000 != 0).into(),
                    "isSynthetic" => (flags & 0x1000 != 0).into(),
                    _ => Value::Int(flags),
                }
            }
            "getEnumConstants" => {
                let desc = format!("()[L{class};");
                let method = Member::new(&class, "values", &desc);
                match self.in_loader(owner,|exec|exec.invoke(method, None, &[], false)) {
                    Ok(items) => items,
                    Err(e) if e.class == "java/lang/NoSuchMethodError" && e.trace.is_empty() && e.message == method.to_string() => Value::Null,
                    Err(e) => return Err(e),
                }
            }
            "getResource" | "getResourceAsStream" => {
                let resource = self.text(arg(args, 0)?)?;
                let path = match resource.strip_prefix('/') {
                    Some(path) => path.to_owned(),
                    None => class.rsplit_once('/').map_or_else(|| resource.to_owned(),
                        |(parent, _)| format!("{parent}/{resource}")),
                };
                let (owner,path)=self.loader_resource(owner,&path,false)?;
                if m.name == "getResource" { self.resource_url(owner, &path)? } else { self.resource(owner, &path)? }
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn nest_host(&mut self,class:Value)->Result<Value>{
        let hidden=self.field(class,"nestHost");
        if hidden!=Value::Null{return Ok(hidden);}
        let owner=self.object(class)?.owner;
        let name=self.text(class)?.to_owned();
        if let Some(info)=self.vm.classes.metadata(owner,&name)?{
            for attribute in &info.file.attributes{
                if let Attribute::NestHost{host_class_index,..}=attribute{
                    let host=info.class_name(*host_class_index)?;
                    if host.rsplit_once('/').map(|s|s.0)==name.rsplit_once('/').map(|s|s.0){
                        return self.vm.heap.class_object(info.owner,host);
                    }
                }
            }
        }else if let Some((host,_))=name.split_once('$')&&native_members(host).contains(&name.as_str()){
            return self.vm.heap.class_object(owner,host);
        }
        Ok(class)
    }

    fn member_classes(&mut self,owner:usize,class:&str,public:bool)->Result<Value>{
        let mut values=Vec::new();
        let mut seen=std::collections::HashSet::new();
        let mut current=Some(class.to_owned());
        let mut owner=owner;
        while let Some(name)=current.take(){
            if !seen.insert(name.clone()){return Err(Fault::invalid("cyclic class hierarchy"));}
            if let Some(info)=self.vm.classes.metadata(owner,&name)?{
                owner=info.owner;
                for attribute in &info.file.attributes{
                    let Attribute::InnerClasses{classes,..}=attribute else{continue};
                    for child in classes {
                        if child.outer_class_info_index!=info.file.this_class||child.name_index==0||public&&child.access_flags.bits()&1==0{continue;}
                        let inner=info.class_name(child.class_info_index)?;
                        values.push(self.vm.heap.class_object(owner,inner)?);
                    }
                }
                if public{current=info.parent.clone();}
            }else{
                for &inner in native_members(&name){
                    values.push(self.vm.heap.class_object(owner,inner)?);
                }
                if public{current=crate::api::internals::superclass(&name).map(str::to_owned);}
            }
            self.charge(1+values.len())?;
        }
        self.allocate("[Ljava/lang/Class;",Data::Values(values))
    }

    pub(crate) fn resource_url(&mut self, owner: usize, path: &str) -> Result<Value> {
        let Some(jar) = self.vm.classes.loaders[owner].archives().find(|jar| jar.contains_resource(path)) else {
            return Ok(Value::Null);
        };
        let url = if jar.is_directory() { super::uri::file_url(&jar.path.join(path))? }
            else { format!("jar:{}!/{path}", super::uri::file_url(&jar.path)?) };
        let object = self.vm.heap.allocate(owner, "java/net/URL", Data::Text(url))?;
        let path = self.string(path)?;
        self.put(object, "resource", path)?;
        Ok(object)
    }

    pub(crate) fn resource(&mut self, owner: usize, path: &str) -> Result<Value> {
        let bytes = self.vm.classes.loaders[owner].read(path)?;
        match bytes {
            Some(bytes) => self.allocate("java/io/ByteArrayInputStream", Data::Bytes(bytes)),
            None => Ok(Value::Null),
        }
    }
}
