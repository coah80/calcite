use std::sync::Arc;

use ristretto_classfile::ReferenceKind;

use super::{Class, Data, Execution, Fault, Handle, Member, Object, Result, Value};

const CALL_SITE: &str = "java/lang/invoke/CallSite";
const HANDLE: &str = "java/lang/invoke/MethodHandle";
const LAMBDA: &str = "$$Lambda";

pub(crate) fn reference_type(descriptor: &str) -> Option<&str> {
    descriptor.strip_prefix('L')?.strip_suffix(';')
}

pub(crate) fn lambda_interface(name: &str) -> Option<&str> {
    name.strip_suffix(LAMBDA)
}

pub(super) fn lambda_class(object: &Object) -> Option<String> {
    (matches!(object.data, Data::Lambda(..)) && &*object.class != HANDLE).then(|| format!("{}{LAMBDA}", object.class))
}

impl Execution<'_> {
    pub(super) fn dynamic(
        &mut self, class: &Class, index: u16, site: Member<'_>, args: &[Value], instruction: (usize, usize),
    ) -> Result<Value> {
        let bootstrap = class.bootstrap(index)?;
        let method = class.handle(bootstrap.bootstrap_method_ref)?;
        let constants = &bootstrap.arguments;
        match (method.class.as_str(), method.name.as_str()) {
            ("java/lang/invoke/LambdaMetafactory", "metafactory" | "altMetafactory") => {
                let target = constants.get(1).ok_or_else(|| Fault::invalid("missing lambda target"))?;
                let interface = reference_type(site.result()).ok_or_else(|| Fault::invalid("invalid lambda"))?;
                let mut handle = class.handle(*target)?;
                let ristretto_classfile::Constant::MethodType(index)=class.file.constant_pool.try_get(constants[0])? else{
                    return Err(Fault::invalid("missing lambda method type"));
                };
                handle.method=Some((site.name.into(),class.utf8(*index)?.into()));
                let lambda = self.allocate(interface, Data::Lambda(Arc::new(handle), args.to_vec()))?;
                if method.name == "altMetafactory"
                    && let Some(&flag_idx) = constants.get(3)
                    && let &ristretto_classfile::Constant::Integer(flags) = class.file.constant_pool.try_get(flag_idx)?
                {
                    let mut extras = Vec::new();
                    if (flags & 1) != 0 {
                        extras.push(self.vm.heap.class_object(class.owner, "java/io/Serializable")?);
                    }
                    if (flags & 2) != 0
                        && let Some(&count_idx) = constants.get(4)
                        && let &ristretto_classfile::Constant::Integer(count) = class.file.constant_pool.try_get(count_idx)?
                    {
                        let end = 5usize.saturating_add(count.max(0) as usize);
                        if let Some(slice) = constants.get(5..end) {
                            for &idx in slice {
                                let name = class.class_name(idx)?.to_owned();
                                extras.push(self.vm.heap.class_object(class.owner, &name)?);
                            }
                        }
                    }
                    if !extras.is_empty() {
                        let array = self.allocate("[Ljava/lang/Class;", Data::Values(extras))?;
                        self.put(lambda, "interfaces", array)?;
                    }
                }
                Ok(lambda)
            }
            ("java/lang/runtime/ObjectMethods","bootstrap")=>self.record_method(class,site,constants,args),
            ("java/lang/runtime/SwitchBootstraps","typeSwitch"|"enumSwitch")=>self.type_switch(class,constants,args,method.name=="enumSwitch"),
            ("java/lang/invoke/StringConcatFactory", "makeConcat" | "makeConcatWithConstants") => {
                let template = if let Some(&idx) = constants.first() {
                    class.file.constant_pool.try_get_string(idx)?.to_rust_string()
                } else {
                    "\u{1}".repeat(args.len())
                };
                let mut values = args.iter().zip(site.arguments());
                let mut literals = constants.iter().skip(1);
                let mut result = String::new();
                for ch in template.chars() {
                    match ch {
                        '\u{1}' => {
                            let (&value, desc) = values.next()
                                .ok_or_else(|| Fault::invalid("invalid concatenation argument"))?;
                            result.push_str(&self.describe(value, desc)?);
                        }
                        '\u{2}' => {
                            let &idx = literals.next()
                                .ok_or_else(|| Fault::invalid("invalid concatenation constant"))?;
                            let value = self.constant(class, idx)?;
                            result.push_str(&self.describe(value, "")?);
                        }
                        other => result.push(other),
                    }
                    if result.len() > 4 << 20 {
                        return Err(Fault::invalid("string concatenation exceeds 4 MiB"));
                    }
                }
                self.string(result)
            }
            _ => {
                let key = format!("invokedynamic/{}/{}", instruction.0, instruction.1);
                let linked = match self.vm.classes.runtime[class.slot].statics.get(&key) {
                    Some(&linked) => linked,
                    None => {
                        let linked = self.call_site(class, &method, constants, site)?;
                        self.vm.classes.runtime[class.slot].statics.insert(key, linked);
                        linked
                    }
                };
                let target = self.invoke(Member::new(CALL_SITE, "getTarget", "()Ljava/lang/invoke/MethodHandle;"),
                    Some(linked), &[], false)?;
                let boxed = args.iter().zip(site.arguments())
                    .map(|(&value, desc)| self.adapt_result(value, desc, "Ljava/lang/Object;"))
                    .collect::<Result<Vec<_>>>()?;
                let array = self.allocate("[Ljava/lang/Object;", Data::Values(boxed))?;
                let value = self.invoke(Member::new(HANDLE, "invokeWithArguments", "([Ljava/lang/Object;)Ljava/lang/Object;"),
                    Some(target), &[array], false)?;
                self.adapt(value, site.result())
            }
        }
    }

    fn call_site(&mut self, class: &Class, bootstrap: &Handle, constants: &[u16], site: Member<'_>) -> Result<Value> {
        let mirror = self.vm.heap.class_object(class.owner, &class.name)?;
        let lookup = self.allocate("java/lang/invoke/MethodHandles$Lookup", Data::Empty)?;
        self.put(lookup, "class", mirror)?;
        let name = self.string(site.name)?;
        let ty = self.allocate("java/lang/invoke/MethodType", Data::Text(site.descriptor.into()))?;
        let mut values = vec![lookup, name, ty];
        for &index in constants {
            values.push(self.constant(class, index)?);
        }
        let member = bootstrap.member();
        let count = member.arguments().count();
        if let Some(last) = member.arguments().last().filter(|last| last.starts_with('['))
            && (values.len() != count || values.last().is_some_and(|&value| !self.is_array_value(value)))
            && values.len() + 1 >= count
        {
            let rest = values.split_off(count - 1);
            let rest = rest.iter().map(|&value| self.adapt(value, &last[1..])).collect::<Result<Vec<_>>>()?;
            values.push(self.allocate(last, Data::Values(rest))?);
        }
        let linked = self.call_handle(bootstrap, &values, "Ljava/lang/invoke/CallSite;")?;
        if linked == Value::Null {
            return Err(Fault::new("java/lang/BootstrapMethodError", "bootstrap method returned null"));
        }
        Ok(linked)
    }

    fn is_array_value(&self, value: Value) -> bool {
        self.vm.heap.class(value).is_ok_and(|class| class.starts_with('['))
    }

    pub fn call_handle(&mut self, handle: &Handle, args: &[Value], result: &str) -> Result<Value> {
        let member = handle.member();
        let (receiver, args) = match handle.kind {
            ReferenceKind::InvokeStatic => (None, args),
            ReferenceKind::NewInvokeSpecial => (Some(self.new_object(member.class)?), args),
            ReferenceKind::InvokeInterface | ReferenceKind::InvokeSpecial | ReferenceKind::InvokeVirtual => {
                let (&receiver, rest) = args.split_first().ok_or_else(|| Fault::invalid("unbound method"))?;
                (Some(receiver), rest)
            }
            ReferenceKind::GetField | ReferenceKind::PutField | ReferenceKind::GetStatic | ReferenceKind::PutStatic => {
                let put = matches!(handle.kind, ReferenceKind::PutField | ReferenceKind::PutStatic);
                let write = if put { Some(*args.last().ok_or_else(Fault::null)?) } else { None };
                let value = if matches!(handle.kind, ReferenceKind::GetStatic | ReferenceKind::PutStatic) {
                    self.static_field(member, write)?
                } else {
                    self.instance_field(member, *args.first().ok_or_else(Fault::null)?, write)?
                };
                return self.adapt_result(value,member.descriptor,result);
            }
        };
        let exact = matches!(handle.kind, ReferenceKind::InvokeSpecial | ReferenceKind::NewInvokeSpecial);
        let adapted = args.iter().zip(member.arguments())
            .map(|(&v, desc)| self.adapt(v, desc))
            .collect::<Result<Vec<_>>>()?;
        let value = self.invoke(member, receiver, &adapted, exact)?;
        if handle.kind == ReferenceKind::NewInvokeSpecial {
            Ok(receiver.unwrap_or_default())
        } else {
            self.adapt_result(value,member.result(),result)
        }
    }

    pub(crate) fn adapt_result(&mut self,value:Value,source:&str,result:&str)->Result<Value>{
        if matches!(value,Value::Int(_)) && reference_type(result).is_some()
            &&let Some((_,_,ty))=crate::java::PRIMITIVES.iter().find(|(_,desc,_)|source==*desc){
            return self.boxed(ty,value);
        }
        self.adapt(value,result)
    }

    pub fn adapt(&mut self, value: Value, descriptor: &str) -> Result<Value> {
        if descriptor == "V" {
            return Ok(Value::Null);
        }
        if let Some(ty) = reference_type(descriptor) {
            if let Value::Ref(_) | Value::Null = value {
                return Ok(value);
            }
            let class = match (value, ty) {
                (Value::Int(_), "java/lang/Boolean" | "java/lang/Character" | "java/lang/Byte" | "java/lang/Short") => ty,
                (Value::Int(_), _) => "java/lang/Integer",
                (Value::Long(_), _) => "java/lang/Long",
                (Value::Float(_), _) => "java/lang/Float",
                _ => "java/lang/Double",
            };
            return self.boxed(class, value);
        }
        let value=if matches!(value, Value::Ref(_)) && !descriptor.starts_with('[') {
            self.object(value)?.get("value").ok_or_else(|| Fault::invalid("not a boxed number"))?
        }else{value};
        Ok(match (descriptor,value){
            ("J",Value::Int(i))=>Value::Long(i.into()),
            ("F",Value::Int(i))=>Value::Float(i as f32),
            ("F",Value::Long(i))=>Value::Float(i as f32),
            ("D",Value::Int(_)|Value::Long(_)|Value::Float(_))=>Value::Double(value.number()?),
            _=>value,
        })
    }

    pub fn boxed(&mut self, class: &str, value: Value) -> Result<Value> {
        let key=match (class,value){
            ("java/lang/Boolean",Value::Int(n @ 0..=1))=>Some((b'Z',n as i8)),
            ("java/lang/Character",Value::Int(n @ 0..=127))=>Some((b'C',n as i8)),
            ("java/lang/Byte",Value::Int(n @ -128..=127))=>Some((b'B',n as i8)),
            ("java/lang/Short",Value::Int(n @ -128..=127))=>Some((b'S',n as i8)),
            ("java/lang/Integer",Value::Int(n @ -128..=127))=>Some((b'I',n as i8)),
            ("java/lang/Long",Value::Long(n @ -128..=127))=>Some((b'J',n as i8)),
            _=>None
        };
        if let Some(key)=key&&let Some(&existing)=self.vm.heap.boxed.get(&key){return Ok(existing);}
        let object = self.allocate(class, Data::Empty)?;
        self.put(object, "value", value)?;
        if let Some(key)=key{self.vm.heap.boxed.insert(key,object);}
        Ok(object)
    }
}
