use ristretto_classfile::attributes::Attribute;
use super::members::descriptor;
use crate::vm::{Class,Data,Execution,Fault,Member,Result,Value,type_sequence};

pub(super) const VARIABLE:&str="java/lang/reflect/TypeVariable";
pub(super) const PARAMETER:&str="java/lang/reflect/Parameter";
pub(super) const GENERIC:&str="java/lang/reflect/ParameterizedType";
pub(super) const WILDCARD:&str="java/lang/reflect/WildcardType";
pub(super) const ARRAY:&str="java/lang/reflect/GenericArrayType";
pub(super) const ANNOTATED_VARIABLE:&str="java/lang/reflect/AnnotatedTypeVariable";
pub(super) const ANNOTATED_ARRAY:&str="java/lang/reflect/AnnotatedArrayType";
pub(super) const ANNOTATED_WILDCARD:&str="java/lang/reflect/AnnotatedWildcardType";
pub(super) const ANNOTATED:&str="java/lang/reflect/AnnotatedType";
pub(super) const ANNOTATED_GENERIC:&str="java/lang/reflect/AnnotatedParameterizedType";

pub(super) fn method_attributes<'a>(class:&'a Class,name:&str,desc:&str)->&'a[Attribute]{
    class.file.methods.iter().find(|method|class.signature(method)
        .is_ok_and(|sig|sig.name==name&&sig.descriptor==desc))
        .map(|method|method.attributes.as_slice()).unwrap_or_default()
}

impl Execution<'_>{
    pub(super) fn type_variables(&mut self,declaration:Value,class:Value,method:Option<Member<'_>>)->Result<Value>{
        let owner=self.object(class)?.owner;
        let name=self.text(class)?.to_owned();
        let info=self.vm.classes.metadata(owner,&name)?;
        let signature=if let Some(info)=&info{
            let attrs=method.map_or(info.file.attributes.as_slice(),|m|method_attributes(info,m.name,m.descriptor));
            info.generic_signature(attrs).unwrap_or_default()
        }else if method.is_some(){""}else{
            match name.as_str(){
                "java/lang/Enum" => "<E:Ljava/lang/Enum<TE;>;>",
                "java/lang/Class"|"java/lang/Comparable"|"java/lang/Iterable"|"java/util/Optional"|"java/util/stream/Stream"=>"<T:Ljava/lang/Object;>",
                ty if ty.starts_with("java/util/") && matches!(super::collections::kind(ty),"Map"|"Map$Entry")=>"<K:Ljava/lang/Object;V:Ljava/lang/Object;>",
                ty if ty.starts_with("com/google/common/collect/") && (ty.ends_with("Multimap")||ty.ends_with("ImmutableMap"))=>"<K:Ljava/lang/Object;V:Ljava/lang/Object;>",
                ty if ty.starts_with("java/util/") && matches!(super::collections::kind(ty),"List"|"Set"|"Collection"|"Queue")=>"<E:Ljava/lang/Object;>",
                _=>"",
            }
        };
        let mut params=Vec::new();
        let mut rest=signature.strip_prefix('<').unwrap_or_default();
        while !rest.is_empty()&&!rest.starts_with('>'){
            self.charge(16)?;
            let (variable,tail)=rest.split_once(':').ok_or_else(||Fault::invalid("invalid generic parameter"))?;
            rest=tail;
            let ty=self.vm.heap.allocate(owner,VARIABLE,Data::Text(variable.into()))?;
            self.put(ty,"declaration",declaration)?;
            let mut bounds=Vec::new();
            loop{
                if !rest.starts_with(':'){
                    let part=type_sequence(rest).next().ok_or_else(||Fault::invalid("invalid type bound"))?;
                    bounds.push(self.generic_type(owner,part)?);
                    rest=&rest[part.len()..];
                }
                if let Some(tail)=rest.strip_prefix(':'){ rest=tail; }else{break;}
            }
            let values=self.allocate("[Ljava/lang/reflect/Type;",Data::Values(bounds))?;
            self.put(ty,"bounds",values)?;
            params.push(ty);
        }
        self.allocate("[Ljava/lang/reflect/TypeVariable;",Data::Values(params))
    }

    pub(super) fn generic_type(&mut self,owner:usize,sig:&str)->Result<Value>{
        if sig.starts_with(['+','-','*']){return self.vm.heap.allocate(owner,WILDCARD,Data::Text(sig.into()));}
        if sig.starts_with('[')&&sig.contains('<'){self.vm.heap.allocate(owner,ARRAY,Data::Text(sig.into()))}
        else if sig.contains('<'){self.vm.heap.allocate(owner,GENERIC,Data::Text(sig.into()))}
        else if sig.starts_with('T')&&sig.ends_with(';'){self.vm.heap.class_object(owner,"java/lang/Object")}
        else{self.class_for_descriptor(owner,sig)}
    }

    pub(super) fn wildcard_bounds(&mut self,ty:Value,upper:bool,annotated:bool)->Result<Value>{
        let owner=self.object(ty)?.owner;
        let sig=self.text(ty)?.to_owned();
        let bound=if upper {Some(sig.strip_prefix('+').unwrap_or("Ljava/lang/Object;"))} else {sig.strip_prefix('-')};
        let mut types=Vec::new();
        if let Some(signature)=bound{
            let value=self.generic_type(owner,signature)?;
            types.push(if annotated{self.annotated_type(value)?}else{value});
        }
        let class=if annotated{"[Ljava/lang/reflect/AnnotatedType;"}else{"[Ljava/lang/reflect/Type;"};
        self.allocate(class,Data::Values(types))
    }

    pub(super) fn generic_arguments(&mut self,ty:Value)->Result<Vec<Value>>{
        let owner=self.object(ty)?.owner;
        let text=self.text(ty)?.to_owned();
        let (_,params)=text.split_once('<').ok_or_else(||Fault::invalid("expected a parameterized type"))?;
        let declaration=self.field(ty,"declaration");
        let mut variables=Value::Null;
        type_sequence(params).map(|sig|{
            if sig.starts_with('T') && declaration!=Value::Null{
                if variables==Value::Null{variables=self.type_variables(declaration,declaration,None)?;}
                let name=sig[1..].trim_end_matches(';');
                if let Some(&v)=self.vm.heap.values(variables)?.iter().find(|&&v|self.text(v).ok()==Some(name)){return Ok(v);}
            }
            self.declared_type(owner,sig,declaration)
        }).collect()
    }

    pub(super) fn component_type(&mut self,ty:Value)->Result<Value>{
        let owner=self.object(ty)?.owner;
        let sig=self.text(ty)?[1..].to_owned();
        self.generic_type(owner,&sig)
    }

    pub(crate) fn raw_type(&mut self,ty:Value)->Result<Value>{
        let kind=self.vm.heap.class(ty)?;
        if kind==ARRAY{
            let component=self.component_type(ty)?;
            let raw=self.raw_type(component)?;
            let name=format!("[{}",descriptor(self.text(raw)?));
            return self.vm.heap.class_object(self.object(ty)?.owner,&name);
        }
        if kind!=GENERIC{return Ok(ty);}
        let owner=self.object(ty)?.owner;
        let name=self.text(ty)?.trim_start_matches('L').split_once('<').ok_or_else(||Fault::invalid("bad signature"))?.0.to_owned();
        self.vm.heap.class_object(owner,&name)
    }

    pub(super) fn annotated_type(&mut self,ty:Value)->Result<Value>{
        if ty==Value::Null{return Ok(ty);}
        let kind=match self.vm.heap.class(ty)?{
            GENERIC=>ANNOTATED_GENERIC,WILDCARD=>ANNOTATED_WILDCARD,VARIABLE=>ANNOTATED_VARIABLE,ARRAY=>ANNOTATED_ARRAY,
            "java/lang/Class" if self.text(ty)?.starts_with('[')=>ANNOTATED_ARRAY,_=>ANNOTATED,
        };
        let value=self.new_object(kind)?;
        self.put(value,"type",ty)?;
        let raw=self.raw_type(ty)?;
        self.put(value,"class",raw)?;
        Ok(value)
    }

    pub(super) fn declared_type(&mut self,owner:usize,sig:&str,declaration:Value)->Result<Value>{
        let v=self.generic_type(owner,sig)?;
        if declaration!=Value::Null&&self.vm.heap.class(v)?==GENERIC{self.put(v,"declaration",declaration)?;}
        Ok(v)
    }

    fn declared_base(&mut self,info:&Class,name:&str,generic:bool)->Result<Value>{
        if generic && let Some(signature)=info.generic_signature(&info.file.attributes)
            && let Some(start)=signature.find(&format!("L{name}<"))
            && let Some(sig)=type_sequence(&signature[start..]).next(){
            let declaration=self.vm.heap.class_object(info.owner,&info.name)?;
            return self.declared_type(info.owner,sig,declaration);
        }
        self.vm.heap.class_object(info.owner,name)
    }

    pub(super) fn interfaces(&mut self,class:Value,m:Member<'_>)->Result<Value>{
        let owner=self.object(class)?.owner;
        let name=self.text(class)?.to_owned();
        let mut values=Vec::new();
        if let Some(interface)=crate::vm::lambda_interface(&name){
            let value=self.vm.heap.class_object(owner,interface)?;
            values.push(if m.name=="getAnnotatedInterfaces"{self.annotated_type(value)?}else{value});
        }else if let Some(info)=self.vm.classes.metadata(owner,&name)?{
            for ty in &info.interfaces{
                let value=self.declared_base(&info,ty,m.name!="getInterfaces")?;
                values.push(if m.name=="getAnnotatedInterfaces"{self.annotated_type(value)?}else{value});
            }
        }else if let Some(ty)=self.vm.classes.entities.craft_interface(&name){
            let value=self.native_base(class,&ty,m.name!="getInterfaces")?;
            values.push(if m.name=="getAnnotatedInterfaces"{self.annotated_type(value)?}else{value});
        }else{
            let interfaces:&[&str]=match name.as_str(){
                "java/lang/Enum" => &["java/lang/constant/Constable", "java/lang/Comparable<TE;>", "java/io/Serializable"],
                ty if ty.starts_with('[')=>&["java/lang/Cloneable","java/io/Serializable"],
                "java/util/ArrayList"|"java/util/Vector"|"java/util/concurrent/CopyOnWriteArrayList"=>&["java/util/List<TE;>","java/util/RandomAccess","java/lang/Cloneable","java/io/Serializable"],
                "java/util/LinkedList"=>&["java/util/List<TE;>","java/util/Deque<TE;>","java/lang/Cloneable","java/io/Serializable"],
                "com/google/common/collect/ImmutableMap"=>&["java/util/Map<TK;TV;>","java/io/Serializable"],
                "java/util/HashMap"=>&["java/util/Map<TK;TV;>","java/lang/Cloneable","java/io/Serializable"],
                "java/util/LinkedHashMap"=>&["java/util/SequencedMap<TK;TV;>"],
                "java/util/AbstractMap"|"java/util/SequencedMap"|"java/util/concurrent/ConcurrentMap"=>&["java/util/Map<TK;TV;>"],
                "java/util/HashSet"=>&["java/util/Set<TE;>","java/lang/Cloneable","java/io/Serializable"],
                "java/util/LinkedHashSet"=>&["java/util/SequencedSet<TE;>"],
                "java/util/AbstractSet"=>&["java/util/Set<TE;>"],
                "java/util/Collections$UnmodifiableCollection"=>&["java/util/Collection<TE;>","java/io/Serializable"],
                "java/util/SequencedSet"=>&["java/util/Set<TE;>","java/util/SequencedCollection<TE;>"],
                "java/util/AbstractList"=>&["java/util/List<TE;>"],
                "java/util/List"=>&["java/util/SequencedCollection<TE;>"],
                "java/util/AbstractCollection"|"java/util/Set"|"java/util/SequencedCollection"|"java/util/Queue"=>&["java/util/Collection<TE;>"],
                "java/util/Collection"=>&["java/lang/Iterable<TE;>"],
                _=>crate::api::internals::interfaces(&name).unwrap_or_default(),
            };
            for &ty in interfaces{
                let value=self.native_base(class,ty,m.name!="getInterfaces")?;
                values.push(if m.name=="getAnnotatedInterfaces"{self.annotated_type(value)?}else{value});
            }
        }
        self.allocate(m.result(),Data::Values(values))
    }

    fn native_base(&mut self,class:Value,ty:&str,generic:bool)->Result<Value>{
        let owner=self.object(class)?.owner;
        if generic&&ty.contains('<'){return self.declared_type(owner,&format!("L{ty};"),class);}
        self.vm.heap.class_object(owner,ty.split('<').next().unwrap_or(ty))
    }

    pub(super) fn superclass(&mut self,class:Value,generic:bool)->Result<Value>{
        let owner=self.object(class)?.owner;
        let name=self.text(class)?.to_owned();
        if crate::vm::lambda_interface(&name).is_some(){return self.vm.heap.class_object(0,"java/lang/Object");}
        if let Some(info)=self.vm.classes.metadata(owner,&name)?{
            if info.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::INTERFACE){return Ok(Value::Null);}
            if let Some(parent)=info.parent.as_deref(){
                return self.declared_base(&info,parent,generic);
            }
        }
        if !super::enum_constants(&name).is_empty()||crate::api::enum_class(&name) {
            return self.native_base(class, &format!("java/lang/Enum<L{name};>"), generic);
        }
        if crate::api::internals::interface(&name) || self.vm.classes.entities.contains(&name) {
            return Ok(Value::Null);
        }
        if let Some(parent)=self.vm.classes.entities.craft_parent(&name){return self.vm.heap.class_object(0,parent);}
        if let Some(parent)=crate::api::internals::superclass(&name){return self.native_base(class,parent,generic);}
        let base=match name.as_str(){
            "java/lang/Object"|"void"|"int"|"long"|"byte"|"double"|"char"|"float"|"short"|"boolean"=>return Ok(Value::Null),
            "java/security/Provider"=>"java/util/Properties",
            "java/util/Properties"=>"java/util/Hashtable<Ljava/lang/Object;Ljava/lang/Object;>",
            "java/util/LinkedHashMap"=>"java/util/HashMap<TK;TV;>",
            "java/util/HashMap"|"java/util/TreeMap"|"java/util/concurrent/ConcurrentHashMap"=>"java/util/AbstractMap<TK;TV;>",
            "java/util/LinkedHashSet"=>"java/util/HashSet<TE;>",
            "java/util/HashSet"|"java/util/TreeSet"=>"java/util/AbstractSet<TE;>",
            "java/util/LinkedList"=>"java/util/AbstractSequentialList<TE;>",
            "java/util/AbstractSequentialList"|"java/util/ArrayList"|"java/util/Vector"=>"java/util/AbstractList<TE;>",
            "java/util/AbstractList"|"java/util/AbstractSet"|"java/util/AbstractQueue"=>"java/util/AbstractCollection<TE;>",
            "java/util/List"|"java/util/Collection"|"java/util/Deque"|"java/util/Set"|"java/util/Queue"|"java/util/Map"|"java/util/SequencedCollection"|"java/util/SequencedMap"|"java/util/SequencedSet"|"java/lang/Iterable"=>return Ok(Value::Null),
            "java/lang/Integer"|"java/lang/Byte"|"java/lang/Short"|"java/lang/Long"|"java/lang/Float"|"java/lang/Double"=>"java/lang/Number",
            _=>"java/lang/Object",
        };
        self.native_base(class,base,generic)
    }

    pub(super) fn parameters(&mut self,method:Value,member:Member<'_>,kind:&str)->Result<Value>{
        let class=self.field(method,"class");
        let owner=self.object(class)?.owner;
        let info=self.vm.classes.metadata(owner,member.class)?;
        let attrs=info.as_ref().map(|c|method_attributes(c,member.name,member.descriptor)).unwrap_or_default();
        let params=attrs.iter().find_map(|a|match a{
            Attribute::MethodParameters{parameters,..}=>Some(parameters.as_slice()),
            _=>None
        }).unwrap_or_default();
        let generics=info.as_ref().and_then(|c|c.generic_signature(attrs))
            .and_then(|signature|signature.split_once('('))
            .map(|(_,args)|type_sequence(args).collect::<Vec<_>>()).unwrap_or_default();
        let mut entries=Vec::new();
        let length=member.arguments().count();
        for (i,ty) in member.arguments().enumerate(){
            let signature=generics.get(i).copied().filter(|_|generics.len()==length).unwrap_or(ty);
            let generic=self.declared_type(owner,signature,class)?;
            let value=match kind{
                "getGenericParameterTypes"=>generic,
                "getAnnotatedParameterTypes"=>self.annotated_type(generic)?,
                _=>{
                    let parameter=self.allocate(PARAMETER,Data::Text(ty.into()))?;
                    let metadata=params.get(i);
                    let label=if let (Some(source),Some(p))=(&info,metadata)&&p.name_index!=0{
                        self.put(parameter,"present",true.into())?;
                        self.string(source.utf8(p.name_index)?)?
                    }else{self.string(format!("arg{i}"))?};
                    self.put(parameter,"name",label)?;
                    self.put(parameter,"class",class)?;
                    self.put(parameter,"parameterized",generic)?;
                    self.put(parameter,"executable",method)?;
                    self.put(parameter,"index",Value::Int(i as i32))?;
                    let flags=metadata.map_or(0,|p|p.access_flags.bits());
                    self.put(parameter,"modifiers",Value::Int(flags.into()))?;
                    if i+1==length&&self.field(method,"modifiers").int()?&0x80!=0{self.put(parameter,"varargs",true.into())?;}
                    if kind=="getParameterAnnotations"{
                        self.annotations_api(Member::new(PARAMETER,"getAnnotations","()[Ljava/lang/annotation/Annotation;"),parameter,&[])?
                    }else{parameter}
                }
            };
            entries.push(value);
        }
        let ty=match kind{
            "getGenericParameterTypes"=>"[Ljava/lang/reflect/Type;",
            "getAnnotatedParameterTypes"=>"[Ljava/lang/reflect/AnnotatedType;",
            "getParameterAnnotations"=>"[[Ljava/lang/annotation/Annotation;",
            _=>"[Ljava/lang/reflect/Parameter;"
        };
        self.allocate(ty,Data::Values(entries))
    }

    pub(super) fn reflective_type(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>>{
        let ty=self.field(this,"type");
        let answer=match m.name{
            "getType"=>ty,
            "getAnnotatedOwnerType"=>Value::Null,
            "getAnnotatedGenericComponentType"=>{
                let component=if self.vm.heap.class(ty)?==ARRAY{self.component_type(ty)?}
                    else{self.virtual_call(ty,"getComponentType","()Ljava/lang/Class;",&[])?};
                self.annotated_type(component)?
            }
            "getAnnotatedBounds"=>self.virtual_call(ty,"getAnnotatedBounds","()[Ljava/lang/reflect/AnnotatedType;",&[])?,
            "getAnnotatedUpperBounds"|"getAnnotatedLowerBounds"=>self.wildcard_bounds(ty,m.name=="getAnnotatedUpperBounds",true)?,
            "getAnnotatedActualTypeArguments"=>{
                let args=self.generic_arguments(ty)?;
                let types=args.into_iter().map(|v|self.annotated_type(v)).collect::<Result<_>>()?;
                self.allocate("[Ljava/lang/reflect/AnnotatedType;",Data::Values(types))?
            }
            _=>return Ok(None)
        };
        Ok(Some(answer))
    }

    pub(super) fn token_type(&mut self,this:Value,ty:Value)->Result<Value>{
        let sig=if self.vm.heap.class(ty)?==GENERIC{self.text(ty)?.to_owned()}else{descriptor(self.text(ty)?)};
        self.object_mut(this)?.data=Data::Text(sig);
        self.put(this,"type",ty)?;
        Ok(this)
    }

    pub(crate) fn captured_type(&mut self,object:Value)->Result<Value>{
        let obj=self.object(object)?;
        let class=self.vm.heap.class_object(obj.owner,&obj.class.clone())?;
        let parent=self.superclass(class,true)?;
        self.generic_arguments(parent)?.first().copied().ok_or_else(||Fault::invalid("missing type parameter"))
    }
}
