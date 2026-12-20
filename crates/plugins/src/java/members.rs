pub(super) mod catalog;

use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};
use super::{arg,types};

pub(super) const RECORD_COMPONENT:&str="java/lang/reflect/RecordComponent";
pub(super) const FIELD: &str = "java/lang/reflect/Field";
pub(super) const METHOD: &str = "java/lang/reflect/Method";
pub(super) const CONSTRUCTOR: &str = "java/lang/reflect/Constructor";

pub(crate) const PRIMITIVES: &[(&str,&str,&str)]=&[
    ("void","V","java/lang/Void"),
    ("byte","B","java/lang/Byte"),
    ("long","J","java/lang/Long"),
    ("short","S","java/lang/Short"),
    ("float","F","java/lang/Float"),
    ("double","D","java/lang/Double"),
    ("boolean","Z","java/lang/Boolean"),
    ("int","I","java/lang/Integer"),
    ("char","C","java/lang/Character"),
];

pub(super) fn descriptor(name: &str) -> String {
    if let Some((_,d,_))=PRIMITIVES.iter().find(|(n,_,_)| name==*n){
        return (*d).into();
    }
    if name.starts_with('['){ name.into() }else{ format!("L{name};") }
}

fn api_method(class: &str, name: &str) -> Option<(&'static str, u16)> {
    use crate::api::{MINECRAFT_SERVER,CRAFT_SERVER};
    let server=matches!(class,CRAFT_SERVER|"org/bukkit/Server"|"org/bukkit/Bukkit");
    let desc = match (class, name) {
        ("com/velocitypowered/proxy/network/ConnectionManager","getServerChannelInitializer")=>return Some(("()Lcom/velocitypowered/proxy/network/ServerChannelInitializerHolder;",1)),
        ("com/velocitypowered/proxy/network/ConnectionManager","getBackendChannelInitializer")=>return Some(("()Lcom/velocitypowered/proxy/network/BackendChannelInitializerHolder;",1)),
        ("io/netty/channel/ChannelInitializer","initChannel")=>return Some(("(Lio/netty/channel/Channel;)V",1028)),
        ("com/velocitypowered/proxy/network/ServerChannelInitializerHolder"|"com/velocitypowered/proxy/network/BackendChannelInitializerHolder","get")=>"()Lio/netty/channel/ChannelInitializer;",
        ("com/velocitypowered/proxy/network/ServerChannelInitializerHolder"|"com/velocitypowered/proxy/network/BackendChannelInitializerHolder","set")=>"(Lio/netty/channel/ChannelInitializer;)V",
        (crate::api::settings::GLOBAL,"get")=>return Some(("()Lio/papermc/paper/configuration/GlobalConfiguration;",9)),
        ("net/minecraft/server/network/ServerLoginPacketListenerImpl","disconnect")=>"(Ljava/lang/String;)V",
        ("net/minecraft/server/network/ServerLoginPacketListenerImpl","callPlayerPreLoginEvents")=>
            "(Lcom/mojang/authlib/GameProfile;)Lcom/mojang/authlib/GameProfile;",
        ("net/minecraft/network/syncher/SynchedEntityData","markDirty")=>return Some(("(Lnet/minecraft/network/syncher/EntityDataAccessor;)V",1)),
        (crate::api::worldedit::ADAPTER,"<init>")=>return Some(("()V",1)),
        ("net/minecraft/world/entity/Entity","getBukkitEntity")=>return Some(("()Lorg/bukkit/craftbukkit/entity/CraftEntity;",1)),
        ("net/minecraft/server/level/ServerPlayer","getBukkitEntity")=>return Some(("()Lorg/bukkit/craftbukkit/entity/CraftPlayer;",1)),
        (crate::api::brigadier::selectors::ENTITY,"parse")=>return Some(("(Lcom/mojang/brigadier/StringReader;ZZ)Lnet/minecraft/commands/arguments/selector/EntitySelector;",1)),
        ("net/minecraft/world/entity/Entity","getEncodeId")=>return Some(("()Ljava/lang/String;",1)),
        (MINECRAFT_SERVER,"tickRateManager")=>return Some(("()Lnet/minecraft/server/ServerTickRateManager;",1)),
        (crate::java::tick_data::MANAGER,"nanosecondsPerTick")=>return Some(("()J",1)),
        (MINECRAFT_SERVER | CRAFT_SERVER, "getServer") => "()Lnet/minecraft/server/MinecraftServer;",
        (CRAFT_SERVER,"syncCommands")=>return Some(("()V",1)),
        ("org/bukkit/entity/Player","updateCommands")=>return Some(("()V",1)),
        ("org/bukkit/Bukkit","getServer")=>"()Lorg/bukkit/Server;",
        (_,"isStopping") if server=>"()Z",
        (MINECRAFT_SERVER,"isRunning")=>return Some(("()Z",1)),
        (_,"getTPS") if server=>"()[D",
        (_,"getAverageTickTime") if server=>"()D",
        (_,"getTickTimes") if server=>"()[J",
        ("java/lang/invoke/MethodHandles","lookup"|"publicLookup")=>return Some(("()Ljava/lang/invoke/MethodHandles$Lookup;",9)),
        ("java/lang/invoke/MethodHandles","privateLookupIn")=>return Some(("(Ljava/lang/Class;Ljava/lang/invoke/MethodHandles$Lookup;)Ljava/lang/invoke/MethodHandles$Lookup;",9)),
        ("java/lang/invoke/MethodHandles$Lookup","defineHiddenClass")=>return Some((
            "([BZ[Ljava/lang/invoke/MethodHandles$Lookup$ClassOption;)Ljava/lang/invoke/MethodHandles$Lookup;",0x81)),
        ("java/lang/invoke/MethodHandles$Lookup","defineClass")=>return Some(("([B)Ljava/lang/Class;",1)),
        ("java/lang/invoke/MethodHandles$Lookup","lookupClass")=>return Some(("()Ljava/lang/Class;",1)),
        ("com/google/common/reflect/TypeToken","isSupertypeOf"|"isSubtypeOf")=>return Some(("(Lcom/google/common/reflect/TypeToken;)Z",17)),
        (_, "getCommandMap") if server => "()Lorg/bukkit/command/CommandMap;",
        (_, "getMinecraftVersion" | "getBukkitVersion" | "getVersion" | "getName") if server =>
            "()Ljava/lang/String;",
        (_, "getCurrentTick") if server => "()I",
        (_, "getOnlinePlayers") if server => "()Ljava/util/Collection;",
        ("org/bukkit/entity/Player", "getPing") => "()I",
        ("org/bukkit/entity/Player", "hasPlayedBefore" | "isOnline" | "isOp") => "()Z",
        ("org/bukkit/entity/Player" | "org/bukkit/command/CommandSender", "getName") => "()Ljava/lang/String;",
        ("org/bukkit/entity/Player" | "org/bukkit/command/CommandSender", "sendMessage") => "(Ljava/lang/String;)V",
        ("org/bukkit/plugin/java/JavaPlugin", "getPluginMeta") => "()Lio/papermc/paper/plugin/configuration/PluginMeta;",
        ("org/bukkit/plugin/java/JavaPlugin", "getLogger") => "()Ljava/util/logging/Logger;",
        _ => return None,
    };
    Some((desc, if matches!(class,"org/bukkit/Bukkit"|MINECRAFT_SERVER) { 9 } else { 1 }))
}

impl Execution<'_> {
    pub(super) fn class_for_descriptor(&mut self, owner: usize, desc: &str) -> Result<Value> {
        let class = PRIMITIVES.iter().find(|(_,d,_)|desc==*d).map_or_else(
            ||reference_type(desc).unwrap_or(desc),|(name,_,_)|*name);
        self.vm.heap.class_object(owner, class)
    }

    pub(super) fn method_params(&self, values: &[Value]) -> Result<String> {
        let mut params = "(".to_owned();
        for &value in values { params.push_str(&descriptor(self.text(value)?)); }
        params.push(')');
        Ok(params)
    }

    pub(super) fn reflected(&mut self, class: Value, kind: &str, name: &str, desc: &str, flags: u16) -> Result<Value> {
        let obj = self.allocate(kind, Data::Text(desc.to_owned()))?;
        let name = self.string(name)?;
        self.put(obj, "class", class)?;
        self.put(obj, "name", name)?;
        self.put(obj, "modifiers", Value::Int(flags.into()))?;
        Ok(obj)
    }

    pub(super) fn find_members(&mut self,class:Value,kind:&str,public:bool,search:Option<(&str,&str)>)->Result<Vec<Value>>{
        let mut pending=vec![class];
        let mut seen=std::collections::HashSet::new();
        let mut methods=std::collections::HashSet::new();
        let mut members=Vec::new();
        while let Some(target)=pending.pop(){
            let ty=self.text(target)?.to_owned();
            let owner=self.object(target)?.owner;
            if !seen.insert((owner,ty.clone())){continue;}
            let info=self.vm.classes.metadata(owner,&ty)?;
            let interface=info.as_ref().is_some_and(|info|info.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::INTERFACE));
            let mut include=|exec:&mut Self,name:&str,desc:&str,flags:u16|->Result<bool>{
                if (public&&flags&1==0)||(name=="<init>")!=(kind==CONSTRUCTOR)||name=="<clinit>"
                    || (interface&&target!=class&&kind==METHOD&&flags&8!=0){return Ok(false);}
                if let Some((wanted,params))=search&& (wanted!=name||!desc.starts_with(params)){return Ok(false);}
                if public&&kind==METHOD&&!methods.insert((name.to_owned(),desc.to_owned())){return Ok(false);}
                members.push(exec.reflected(target,kind,name,desc,flags)?);
                Ok(search.is_some())
            };
            if kind==FIELD{
                for &(name,desc,flags) in catalog::fields(&ty){
                    if !crate::api::internals::fields(&ty).iter().any(|entry|entry.0==name)
                        &&!info.as_ref().is_some_and(|info|info.file.fields.iter().any(|field|info.utf8(field.name_index).ok()==Some(name)))
                        &&include(self,name,desc,flags)?{return Ok(members);}
                }
            }else if info.is_none()||search.is_some(){
                for (name,desc,flags) in catalog::methods(&ty){
                    if include(self,name,&desc,flags)?{return Ok(members);}
                }
            }
            if let Some(info)=info{
                if kind==FIELD{
                    for field in &info.file.fields{
                        let name=info.utf8(field.name_index)?;
                        let desc=info.utf8(field.descriptor_index)?;
                        let flags=crate::api::internals::fields(&ty).iter()
                            .chain(catalog::fields(&ty))
                            .find(|&&(key,descriptor,_)|key==name&&descriptor==desc)
                            .map_or(field.access_flags.bits(),|&(_,_,flags)|flags);
                        if include(self,name,desc,flags)?{return Ok(members);}
                    }
                }else{
                    for method in &info.file.methods{
                        let sig=info.signature(method)?;
                        if include(self,sig.name,sig.descriptor,method.access_flags.bits())?{return Ok(members);}
                    }
                }
                if ty.starts_with("net/minecraft/"){
                    if kind==FIELD{
                        for &(name,desc,flags) in crate::api::internals::fields(&ty){
                            if !info.file.fields.iter().any(|field|info.utf8(field.name_index).ok()==Some(name))
                                &&include(self,name,desc,flags)?{return Ok(members);}
                        }
                    }else{
                        for (name,desc,flags) in catalog::methods(&ty){
                            if !info.file.methods.iter().any(|method|info.signature(method).is_ok_and(|sig|sig.name==name&&sig.descriptor==desc))
                                &&include(self,name,&desc,flags)?{return Ok(members);}
                        }
                        if let Some((name,_))=search&&let Some((desc,flags))=api_method(&ty,name)
                            &&include(self,name,desc,flags)?{return Ok(members);}
                    }
                }
                if public&&kind!=CONSTRUCTOR{
                    for name in info.interfaces.iter().rev(){
                        pending.push(self.vm.heap.class_object(info.owner,name)?);
                    }
                    if !interface&&let Some(parent)=&info.parent{
                        pending.push(self.vm.heap.class_object(info.owner,parent)?);
                    }
                }
            }else if kind==FIELD{
                if ty==super::loaders::PAPER&&include(self,"libraryLoader","Ljava/net/URLClassLoader;",18)?{return Ok(members);}
                if crate::api::enum_class(&ty){
                    let desc=format!("L{ty};");
                    if let Some((name,_))=search{
                        if self.static_field(Member::new(&ty,name,&desc),None).is_ok() &&include(self,name,&desc,0x4019)?{return Ok(members);}
                    }else{
                        let constants=self.virtual_call(target,"getEnumConstants","()[Ljava/lang/Object;",&[])?;
                        for constant in self.vm.heap.values(constants)?.to_vec(){
                            let name=self.virtual_call(constant,"name","()Ljava/lang/String;",&[])?;
                            include(self,&self.text(name)?.to_owned(),&desc,0x4019)?;
                        }
                    }
                } else if let Some(&(_, registry, _)) = crate::api::registry::TYPES.iter().find(|t| t.2 == ty) {
                    let desc = format!("L{ty};");
                    for key in (self.vm.environment.registry)(registry) {
                        if include(self, &crate::api::registry::symbol(key), &desc, 25)? {
                            return Ok(members);
                        }
                    }
                }
                if ty==crate::api::registry::REGISTRY{
                    for &(name,_,_) in crate::api::registry::TYPES{
                        if include(self,name,"Lorg/bukkit/Registry;",25)?{return Ok(members);}
                    }
                }
                for (name,_,_) in self.data_accessors(&ty) {
                    if include(self,name,"Lnet/minecraft/network/syncher/EntityDataAccessor;",26)? {return Ok(members);}
                }
                for &(name,desc,flags) in crate::api::internals::fields(&ty){
                    if include(self,name,desc,flags)?{return Ok(members);}
                }
                if public&&let Some(parent)=crate::api::internals::superclass(&ty){
                    pending.push(self.vm.heap.class_object(owner,parent)?);
                }
            }else{
                if let Some((name,_))=search&&let Some((desc,flags))=api_method(&ty,name)
                    &&include(self,name,desc,flags)?{return Ok(members);}
                if kind==METHOD{
                    let is_enum=ty==super::unicode_blocks::SCRIPT||crate::api::enum_class(&ty)||!super::enum_constants(&ty).is_empty();
                    if is_enum{
                        if search.is_none_or(|(name,_)|name=="valueOf")
                            &&include(self,"valueOf",&format!("(Ljava/lang/String;)L{ty};"),9)?{return Ok(members);}
                        if search.is_none_or(|(name,_)|name=="values")
                            &&include(self,"values",&format!("()[L{ty};"),9)?{return Ok(members);}
                    }
                    if public{
                        let parent=if is_enum{Some("java/lang/Enum")}else{crate::api::internals::superclass(&ty)};
                        if let Some(parent)=parent{pending.push(self.vm.heap.class_object(owner,parent)?);}
                    }
                }
            }
        }
        Ok(members)
    }

    pub(super) fn lookup_member(&mut self,class:Value,kind:&str,name:&str,params:&str,declared:bool)->Result<Value>{
        if let Some(member)=self.find_members(class,kind,!declared,Some((name,params)))?.pop(){return Ok(member);}
        let ty=if kind==FIELD{"java/lang/NoSuchFieldException"}else{"java/lang/NoSuchMethodException"};
        Err(Fault::new(ty,format!("{}.{name}{params}",self.text(class)?)))
    }

    pub(super) fn declared_members(&mut self,class:Value,kind:&str,public:bool)->Result<Value>{
        let members=self.find_members(class,kind,public,None)?;
        self.allocate(&crate::vm::array_type(kind),Data::Values(members))
    }

    pub(super) fn reflect_arguments(&mut self,member:Member<'_>,arguments:Value)->Result<Vec<Value>>{
        let inputs = if arguments == Value::Null { Vec::new() } else { self.vm.heap.values(arguments)?.to_vec() };
                if inputs.len() != member.arguments().count() {
                    return Err(Fault::new("java/lang/IllegalArgumentException", "wrong number of arguments"));
                }
                inputs.iter().zip(member.arguments()).map(|(&v, desc)| self.adapt(v, desc)).collect()
    }

    pub(super) fn reflected_call(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if matches!(m.class,super::proxy::PROXY|"java/lang/reflect/InvocationHandler"){
            return self.proxy_api(m,args);
        }
        if matches!(self.vm.heap.class(this).ok(),Some(types::ANNOTATED|types::ANNOTATED_GENERIC|types::ANNOTATED_WILDCARD|types::ANNOTATED_ARRAY|types::ANNOTATED_VARIABLE)){
            return self.reflective_type(m,this);
        }
        if self.vm.heap.class(this).ok()==Some(types::VARIABLE){
            return Ok(Some(match m.name{
                "getTypeName"|"getName"=>self.string(self.text(this)?.to_owned())?,
                "getBounds"=>self.copy_object(self.field(this,"bounds"),"[Ljava/lang/reflect/Type;")?,
                "getGenericDeclaration"=>self.field(this,"declaration"),
                "getAnnotatedBounds"=>{
                    let types=self.vm.heap.values(self.field(this,"bounds"))?.to_vec();
                    let annotated=types.into_iter().map(|v|self.annotated_type(v)).collect::<Result<_>>()?;
                    self.allocate("[Ljava/lang/reflect/AnnotatedType;",Data::Values(annotated))?
                }
                _=>return Ok(None),
            }));
        }
        if self.vm.heap.class(this).ok()==Some(types::WILDCARD){
            return Ok(Some(match m.name{
                "getUpperBounds"|"getLowerBounds"=>self.wildcard_bounds(this,m.name=="getUpperBounds",false)?,
                "getTypeName"|"toString"=>{
                    let sig=self.text(this)?;
                    if sig=="*"{self.string("?")?}else{
                        let prefix=if sig.starts_with('+'){"extends"}else{"super"};
                        let name=sig[1..].trim_start_matches('L').trim_end_matches(';').replace('/',".");
                        self.string(format!("? {prefix} {name}"))?
                    }
                }
                _=>return Ok(None),
            }));
        }
        if self.vm.heap.class(this).ok()==Some(types::ARRAY){
            return Ok(Some(match m.name{
                "getGenericComponentType"=>self.component_type(this)?,
                "getTypeName"|"toString"=>{
                    let component=self.component_type(this)?;
                    let name=self.virtual_call(component,"getTypeName","()Ljava/lang/String;",&[])?;
                    let name=format!("{}[]",self.text(name)?);
                    self.string(name)?
                }
                _=>return Ok(None)
            }));
        }
        if self.vm.heap.class(this).ok()==Some(types::GENERIC){
            return Ok(Some(match m.name{
                "getRawType"=>self.raw_type(this)?,
                "getTypeName"=>self.string(self.text(this)?.replace('/',"."))?,
                "getOwnerType"=>{
                    let raw=self.raw_type(this)?;
                    self.virtual_call(raw,"getDeclaringClass","()Ljava/lang/Class;",&[])?
                }
                "getActualTypeArguments"=>{
                    let args=self.generic_arguments(this)?;
                    self.allocate("[Ljava/lang/reflect/Type;",Data::Values(args))?
                }
                _=>return Ok(None)
            }));
        }
        if m.class == "java/lang/reflect/Modifier" {
            let flags = first()?.int()?;
            if m.name=="toString"{
                let names=[(1,"public"),(4,"protected"),(2,"private"),(1024,"abstract"),(8,"static"),(16,"final"),
                    (128,"transient"),(64,"volatile"),(32,"synchronized"),(256,"native"),(2048,"strictfp"),(512,"interface")];
                let names=names.iter().filter_map(|&(mask,name)|(flags&mask!=0).then_some(name)).collect::<Vec<_>>();
                return self.string(names.join(" ")).map(Some);
            }
            let mask = match m.name {
                "isPublic" => 1, "isPrivate" => 2, "isProtected" => 4, "isStatic" => 8, "isFinal" => 16,
                "isSynchronized" => 32, "isVolatile" => 64, "isTransient" => 128, "isNative" => 256,
                "isInterface" => 512, "isAbstract" => 1024, "isStrict" => 2048,
                _ => return Ok(None),
            };
            return Ok(Some((flags & mask != 0).into()));
        }
        if m.class == "java/lang/reflect/Array" {
            return Ok(Some(match m.name {
                "newInstance" => {
                    let desc = descriptor(self.text(first()?)?);
                    let sizes = if args.get(1).is_some_and(|v| matches!(v, Int(_))) { args[1..].to_vec() }
                        else { self.vm.heap.values(arg(args, 1)?)?.into_owned() };
                    if sizes.is_empty() || sizes.len() > 64 { return Err(Fault::invalid("invalid array dimensions")); }
                    self.array(&format!("{}{desc}", "[".repeat(sizes.len())), &sizes)?
                }
                "getLength"=>Int(self.object(first()?)?.data.array_len()? as i32),
                "get"|"getBoolean"|"getByte"|"getShort"|"getChar"|"getInt"|"getLong"|"getFloat"|"getDouble"=>{
                    let i=arg(args,1)?.int()? as usize;
                    let value=self.object(first()?)?.data.array_get(i)?;
                    let component=self.vm.heap.class(first()?)?.strip_prefix('[').unwrap_or_default().to_owned();
                    self.adapt_result(value,&component,m.result())?
                }
                "set"|"setBoolean"|"setByte"|"setShort"|"setChar"|"setInt"|"setLong"|"setFloat"|"setDouble"=>{
                    let i=arg(args,1)?.int()? as usize;
                    let component=self.vm.heap.class(first()?)?.strip_prefix('[').unwrap_or_default().to_owned();
                    let value=self.adapt(arg(args,2)?,&component)?;
                    self.object_mut(first()?)?.data.array_set(i,value)?;
                    Null
                }
                _ => return Ok(None),
            }));
        }
        if m.class=="java/lang/reflect/AccessibleObject"&&m.name=="setAccessible"&&this==Null{
            let members=self.vm.heap.values(first()?)?.to_vec();
            let setting=arg(args,1)?;
            for &value in &members{
                if !matches!(self.vm.heap.class(value)?,METHOD|FIELD|CONSTRUCTOR){return Err(Fault::invalid("expected an AccessibleObject"));}
            }
            for value in members{self.put(value,"accessible",setting)?;}
            return Ok(Some(Null));
        }
        if !matches!(m.class, RECORD_COMPONENT | types::PARAMETER | FIELD | METHOD | CONSTRUCTOR | "java/lang/reflect/AccessibleObject"
            | "java/lang/reflect/Member" | "java/lang/reflect/Executable") { return Ok(None); }
        let class = self.field(this, "class");
        let ty = self.text(class)?.to_owned();
        let name = self.text(self.field(this, "name"))?.to_owned();
        let desc = self.text(this)?.to_owned();
        let owner=if crate::vm::Classes::platform(&ty){self.owner}else{self.object(class)?.owner};
        let member = Member::new(&ty, &name, &desc);
        let flags = self.field(this, "modifiers").int()?;
        let is_static = flags & 8 != 0;
        let result = match m.name {
            "getDeclaringRecord" if m.class==RECORD_COMPONENT=>class,
            "getAccessor" if m.class==RECORD_COMPONENT=>self.lookup_member(class,METHOD,&name,"()",true)?,
            "getDeclaringClass" => class,
            "getTypeParameters"=>self.type_variables(this,class,Some(member))?,
            "getName" => self.field(this, "name"),
            "getModifiers" => Int(flags),
            "isEnumConstant" => (flags & 0x4000 != 0).into(),
            "isDefault"=>(flags&0x409==1&&self.virtual_call(class,"isInterface","()Z",&[])?.truth()).into(),
            "isBridge" => (flags & 0x40 != 0).into(),
            "isSynthetic" => (flags & 0x1000 != 0).into(),
            "isVarArgs" if m.class==types::PARAMETER=>self.field(this,"varargs").truth().into(),
            "isVarArgs" => (flags & 0x80 != 0).into(),
            "getParameters"|"getParameterAnnotations"|"getGenericParameterTypes"|"getAnnotatedParameterTypes"=>self.parameters(this,member,m.name)?,
            "getDeclaringExecutable"=>self.field(this,"executable"),
            "getParameterizedType"=>self.field(this,"parameterized"),
            "getAnnotatedType" if m.class==types::PARAMETER=>self.annotated_type(self.field(this,"parameterized"))?,
            "isNamePresent"=>self.field(this,"present").truth().into(),
            "isImplicit"=>(flags&0x8000!=0).into(),
            "setAccessible" => { self.put(this, "accessible", first()?)?; Null }
            "trySetAccessible" => { self.put(this, "accessible", true.into())?; true.into() }
            "isAccessible" => self.field(this, "accessible").truth().into(),
            "canAccess" => (flags & 1 != 0 || self.field(this, "accessible").truth()).into(),
            "getGenericType" | "getGenericReturnType" | "getAnnotatedType" | "getAnnotatedReturnType" => {
                let info = self.vm.classes.metadata(owner,&ty)?;
                let signature = info.as_ref().and_then(|class| {
                    if matches!(m.name,"getGenericType"|"getAnnotatedType") {
                        let field = class.file.fields.iter().find(|f| class.utf8(f.name_index).ok() == Some(&name))?;
                        class.generic_signature(&field.attributes)
                    } else {
                        let (_,result)=class.generic_signature(types::method_attributes(class,&name,&desc))?.split_once(')')?;
                        crate::vm::type_sequence(result).next()
                    }
                });
                let native;
                let signature=if let Some(sig)=signature{sig}
                    else if matches!(ty.as_str(),crate::api::registry::REGISTRY|"io/papermc/paper/registry/RegistryKey")
                        &&is_static&&let Some(&(_,_,element))=crate::api::registry::TYPES.iter().find(|entry|entry.0==name){
                        native=format!("L{ty}<L{element};>;");
                        &native
                    }else{member.result()};
                let value=self.declared_type(owner,signature,class)?;
                if m.name.starts_with("getAnnotated"){self.annotated_type(value)?}else{value}
            }
            "getType" | "getReturnType" => self.class_for_descriptor(owner, member.result())?,
            "getParameterCount" => Int(member.arguments().count() as i32),
            "getExceptionTypes"|"getGenericExceptionTypes"=>{
                let mut types=Vec::new();
                if let Some(info)=self.vm.classes.metadata(owner,&ty)?{
                    for attribute in types::method_attributes(&info,&name,&desc){
                        if let ristretto_classfile::attributes::Attribute::Exceptions {exception_indexes,..}=attribute{
                            for &entry in exception_indexes{
                                types.push(self.class_for_descriptor(owner,&format!("L{};",info.class_name(entry)?))?);
                            }
                        }
                    }
                }
                let kind=if m.name=="getExceptionTypes"{"[Ljava/lang/Class;"}else{"[Ljava/lang/reflect/Type;"};
                self.allocate(kind,Data::Values(types))?
            }
            "getParameterTypes" => {
                let params = member.arguments().map(|desc| self.class_for_descriptor(owner, desc)).collect::<Result<_>>()?;
                self.allocate("[Ljava/lang/Class;", Data::Values(params))?
            }
            "get" | "getInt" | "getByte" | "getShort" | "getChar" | "getFloat" | "getLong" | "getBoolean" | "getDouble" | "set" | "setInt" | "setByte" | "setShort" | "setChar" | "setFloat" | "setLong" | "setDouble" | "setBoolean" => {
                let write = if m.name.starts_with("set") { Some(self.adapt(arg(args, 1)?, &desc)?) } else { None };
                let value = if is_static { self.static_field(member, write)? }
                    else if let Some(value)=self.catalog_field(member,first()?,write)?{value}
                    else { self.instance_field(member, first()?, write)? };
                self.adapt_result(value,&desc,m.result())?
            }
            "invoke" | "newInstance" => {
                let constructor = m.name == "newInstance";
                let instance = if constructor { Some(self.in_loader(owner,|exec|exec.new_object(&ty))?) } else if is_static { None } else { Some(first()?) };
                let arguments = arg(args, usize::from(!constructor))?;
                let values=self.reflect_arguments(member,arguments)?;
                let value=self.in_loader(owner,|exec|exec.invoke(member,instance,&values,constructor))?;
                if constructor { instance.unwrap_or_default() } else { self.adapt_result(value,member.result(),m.result())? }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
