use std::sync::Arc;

use ristretto_classfile::attributes::{Annotation, AnnotationElement, Attribute};

use super::{arg,members::FIELD,types};
use crate::vm::{Class, Data, Execution, Fault, Member, Result, Value, reference_type};

const DEFAULT_ARRAY: &str = "[Ljava/lang/annotation/Annotation;";

pub(super) fn native(name:&str)->bool{
    matches!(name,"java/lang/annotation/Retention"|"java/lang/annotation/Target"|"java/lang/annotation/Repeatable"
        |"java/lang/annotation/Inherited"|"java/lang/annotation/Documented"|"java/lang/Deprecated"|"java/lang/Override"
        |"java/lang/FunctionalInterface"|"java/lang/SuppressWarnings"|"java/lang/SafeVarargs"|"java/lang/annotation/Native"
        |"org/bukkit/event/EventHandler"|"org/apiguardian/api/API")
}

fn default_element(attrs: &[Attribute]) -> Option<&AnnotationElement> {
    attrs.iter().find_map(|a| match a {
        Attribute::AnnotationDefault { element, .. } => Some(element),
        _ => None,
    })
}

impl Execution<'_> {
    fn annotation_element(&mut self, class: &Class, element: &AnnotationElement, desc: &str, depth: usize) -> Result<Value> {
        use AnnotationElement::*;
        if depth > 32 { return Err(Fault::invalid("annotation nesting exceeds 32")); }
        self.charge(1)?;
        match element {
            Byte { const_value_index } | Char { const_value_index } | Double { const_value_index }
            | Float { const_value_index } | Int { const_value_index } | Long { const_value_index }
            | Short { const_value_index } | Boolean { const_value_index } => self.constant(class, *const_value_index),
            String { const_value_index } => self.string(class.utf8(*const_value_index)?),
            Enum { type_name_index, const_name_index } => {
                let descriptor = class.utf8(*type_name_index)?;
                let name = class.utf8(*const_name_index)?;
                let ty = reference_type(descriptor).ok_or_else(|| Fault::invalid("invalid enum type"))?;
                self.static_field(Member::new(ty, name, descriptor), None)
            }
            Class { class_info_index } => self.class_for_descriptor(class.owner, class.utf8(*class_info_index)?),
            Annotation { annotation } => self.annotation_proxy(class, annotation, depth + 1),
            Array { values } => {
                let element = desc.strip_prefix('[').unwrap_or("Ljava/lang/Object;");
                let items = values.iter().map(|v| self.annotation_element(class, v, element, depth+1)).collect::<Result<Vec<_>>>()?;
                if element == "B" {
                    let bytes = items.iter().map(|v| v.int().map(|n| n as u8)).collect::<Result<_>>()?;
                    self.allocate("[B",Data::Bytes(bytes))
                } else {
                    self.allocate(&format!("[{element}"), Data::Values(items))
                }
            }
        }
    }

    fn annotation_proxy(&mut self, source: &Class, annotation: &Annotation, depth: usize) -> Result<Value> {
        let descriptor = source.utf8(annotation.type_index)?;
        let name = reference_type(descriptor).ok_or_else(|| Fault::invalid("invalid annotation type"))?;
        let class = self.vm.classes.metadata(source.owner, name)?;
        let owner = class.as_ref().map_or(source.owner, |ty| ty.owner);
        let proxy = self.vm.heap.allocate(owner, name, Data::Empty)?;
        let ty = self.vm.heap.class_object(owner, name)?;
        self.put(proxy, "annotationType", ty)?;
        for pair in &annotation.elements {
            let key = source.utf8(pair.name_index)?;
            let desc = class.as_ref().and_then(|ty| ty.file.methods.iter()
                .filter_map(|method| ty.signature(method).ok()).find(|sig| sig.name == key).map(Member::result))
                .unwrap_or_default();
            let value = self.annotation_element(source,&pair.value,desc,depth)?;
            self.put(proxy,key,value)?;
        }
        if let Some(class) = class {
            for method in &class.file.methods {
                let sig = class.signature(method)?;
                if self.object(proxy)?.get(sig.name).is_none()
                    && let Some(element) = default_element(&method.attributes)
                {
                    let value = self.annotation_element(&class,element,sig.result(),depth)?;
                    self.put(proxy,sig.name,value)?;
                }
            }
        }
        Ok(proxy)
    }

    pub(super) fn annotation_contract(&mut self, annotation: Value, other: Option<Value>) -> Result<Value> {
        let class = self.object(annotation)?.class.clone();
        if let Some(value) = other {
            if annotation == value { return Ok(true.into()); }
            if value == Value::Null || !self.is_instance(value, &class)? { return Ok(false.into()); }
        }
        let info = self.annotated_class(self.field(annotation, "annotationType"))?;
        let mut hash = 0i32;
        for (key, value) in self.object(annotation)?.fields.clone() {
            if key.as_str() == "annotationType" { continue; }
            let sig = info.as_ref().and_then(|ty| ty.file.methods.iter()
                .filter_map(|method| ty.signature(method).ok()).find(|m| m.name == key.as_str()));
            let array = self.vm.heap.class(value).is_ok_and(|ty| ty.starts_with('['));
            if let Some(other) = other {
                let rhs = if self.field(other, "annotationType") != Value::Null {
                    self.field(other, &key)
                } else if let Some(method) = sig {
                    self.virtual_call(other, &key, method.descriptor, &[])?
                } else { return Ok(false.into()); };
                let same = if array { self.arrays_equal(value, rhs, false, 0)? }
                    else { self.java_equals(value, rhs)? };
                if !same { return Ok(false.into()); }
            } else {
                let part = if array { self.array_hash(value, false, 0)? }
                    else { self.component_hash(value, sig.map(Member::result).unwrap_or_default())? };
                hash = hash.wrapping_add(calcite_java_core::string_hash(&key).wrapping_mul(127) ^ part);
            }
        }
        Ok(if other.is_some() { true.into() } else { Value::Int(hash) })
    }

    fn annotated_class(&mut self, this: Value) -> Result<Option<Arc<Class>>> {
        let class = if self.vm.heap.class(this)? == "java/lang/Class" { this } else { self.field(this, "class") };
        if class==Value::Null{return Ok(None);}
        let owner = self.object(class)?.owner;
        let name = self.text(class)?.to_owned();
        self.vm.classes.metadata(owner, &name)
    }

    pub(super) fn annotations_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Value> {
        if m.name=="isAnnotationPresent" && let Some(annotation)=self.override_call(this,"getAnnotation","(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;",args)?{
            return Ok((annotation!=Value::Null).into());
        }
        let mut results = Vec::new();
        let filter = args.first().map(|_| self.text(arg(args,0)?).map(str::to_owned)).transpose()?;
        let overrides=self.field(this,"typeAnnotations");
        if overrides!=Value::Null{
            for item in self.vm.heap.values(overrides)?.iter().copied(){
                if filter.as_deref().is_none_or(|name|self.vm.heap.class(item).ok()==Some(name)){results.push(item);}
            }
        }
        let class = self.annotated_class(this)?;
        if let Some(class) = class {
            let method=match self.vm.heap.class(this)?{
                types::PARAMETER=>self.field(this,"executable"),
                _=>this
            };
            let attrs = match self.vm.heap.class(this)? {
                types::ANNOTATED|types::ANNOTATED_GENERIC|types::ANNOTATED_WILDCARD|types::ANNOTATED_ARRAY|types::ANNOTATED_VARIABLE=>&[],
                "java/lang/Class" => class.file.attributes.as_slice(),
                super::members::RECORD_COMPONENT=>{
                    let name=self.text(self.field(this,"name"))?;
                    class.file.attributes.iter().find_map(|a|{
                        let Attribute::Record{records,..}=a else{return None};
                        records.iter().find(|r|class.utf8(r.name_index).ok()==Some(name)).map(|r|r.attributes.as_slice())
                    }).unwrap_or_default()
                }
                FIELD => {
                    let name = self.text(self.field(this, "name"))?;
                    class.file.fields.iter().find(|f| class.utf8(f.name_index).ok() == Some(name))
                        .map(|f| f.attributes.as_slice()).unwrap_or_default()
                }
                _ => {
                    types::method_attributes(&class,self.text(self.field(method,"name"))?,self.text(method)?)
                }
            };
            if m.name == "getDefaultValue" {
                let Some(element) = default_element(attrs) else { return Ok(Value::Null) };
                let desc = self.text(this)?.split_once(')').map(|s| s.1).unwrap_or_default().to_owned();
                let value = self.annotation_element(&class, element, &desc, 0)?;
                return self.adapt(value,"Ljava/lang/Object;");
            }
            let annotations=if method!=this{
                let index=self.field(this,"index").int()? as usize;
                attrs.iter().find_map(|attr|match attr{
                    Attribute::RuntimeVisibleParameterAnnotations{parameter_annotations,..}=>parameter_annotations.get(index).map(|p|p.annotations.as_slice()),
                    _=>None
                }).unwrap_or_default()
            }else{class.annotations(attrs)};
            let original=&class;
            let mut source=class.clone();
            let mut annotations=annotations;
            let mut seen=std::collections::HashSet::new();
            let inherit=self.vm.heap.class(this)?=="java/lang/Class"&&!m.name.contains("Declared");
            let mut parents=std::collections::HashSet::new();
            loop {
                let class=&source;
                for annotation in annotations {
                    let Some(kind)=reference_type(class.utf8(annotation.type_index)?) else{continue};
                    if filter.as_deref().is_some_and(|wanted|wanted!=kind)||!seen.insert(kind.to_owned()){continue;}
                    if !Arc::ptr_eq(class,original){
                        let Some(meta)=self.vm.classes.metadata(class.owner,kind)? else{continue};
                        if !meta.annotations(&meta.file.attributes).iter().any(|a|meta.utf8(a.type_index).ok()==Some("Ljava/lang/annotation/Inherited;")){continue;}
                    }
                    if m.name == "isAnnotationPresent" { return Ok(true.into()); }
                    let declaring = self.vm.heap.class_object(class.owner, &class.name)?;
                    let descriptor = class.utf8(annotation.type_index)?;
                    let key = if self.vm.heap.class(this)? == "java/lang/Class" {
                        format!("annotation:{descriptor}")
                    } else {
                        let name = self.text(self.field(method, "name"))?;
                        let signature = self.text(method)?;
                        let parameter = if method == this { -1 } else { self.field(this, "index").int()? };
                        format!("annotation:{name}:{signature}:{parameter}:{descriptor}")
                    };
                    let mut proxy = self.field(declaring, &key);
                    if proxy == Value::Null {
                        proxy = self.annotation_proxy(class, annotation, 0)?;
                        self.put(declaring, &key, proxy)?;
                    }
                    results.push(proxy);
                }
                if !inherit||filter.is_some()&&!results.is_empty(){break;}
                let Some(parent)=source.parent.as_deref() else{break};
                if !parents.insert((source.owner,parent.to_owned())){return Err(Fault::invalid("cyclic annotation hierarchy"));}
                self.charge(1)?;
                let Some(next)=self.vm.classes.metadata(source.owner,parent)? else{break};
                source=next;
                annotations=source.annotations(&source.file.attributes);
            }
        }
        if m.name == "isAnnotationPresent" { return Ok((!results.is_empty()).into()); }
        if !m.result().starts_with('[') { return Ok(results.into_iter().next().unwrap_or_default()); }
        let desc = filter.map(|name| format!("[L{name};")).unwrap_or_else(|| DEFAULT_ARRAY.into());
        self.allocate(&desc,Data::Values(results))
    }
}
