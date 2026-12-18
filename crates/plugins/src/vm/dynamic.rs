use std::sync::Arc;

use ristretto_classfile::ReferenceKind;

use super::{Class, Data, Execution, Fault, Handle, Member, Result, Value};

pub(crate) fn reference_type(descriptor: &str) -> Option<&str> {
    descriptor.strip_prefix('L')?.strip_suffix(';')
}

impl Execution<'_> {
    pub(super) fn dynamic(
        &mut self, class: &Class, index: u16, site: Member<'_>, args: &[Value],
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
            _ => Err(Fault::new("java/lang/BootstrapMethodError", method.member().to_string())),
        }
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
