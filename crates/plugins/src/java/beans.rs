use std::collections::BTreeMap;

use super::{arg, members::METHOD};
use crate::vm::{Data, Execution, Member, Result, Value, array_type};

const CHANGE:&str="java/beans/PropertyChangeEvent";
const INTROSPECTOR: &str = "java/beans/Introspector";
const INFO: &str = "java/beans/BeanInfo";
pub(super) const PROPERTY: &str = "java/beans/PropertyDescriptor";
pub(super) const FEATURE: &str = "java/beans/FeatureDescriptor";

pub(super) fn native(class: &str) -> bool {
    matches!(class, CHANGE|INTROSPECTOR | INFO | PROPERTY | FEATURE)
}

fn decapitalize(name: &str) -> String {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if first.is_uppercase() && chars.clone().next().is_some_and(char::is_uppercase) {
        return name.to_owned();
    }
    first.to_lowercase().chain(chars).collect()
}

#[derive(Default)]
struct Accessors {
    getter: Option<(Value, String)>,
    setters: Vec<(Value, String)>,
}

impl Execution<'_> {
    fn bean_info(&mut self, class: Value) -> Result<Value> {
        let mut properties = BTreeMap::<String, Accessors>::new();
        for method in self.find_members(class, METHOD, true, None)? {
            if self.field(method, "modifiers").int()? & 8 != 0 {
                continue;
            }
            let name = self.text(self.field(method, "name"))?;
            let member = Member::new("", name, self.text(method)?);
            let mut arguments = member.arguments();
            let (prefix, ty) = match (arguments.next(), arguments.next(), member.result()) {
                (None, None, "Z") if name.starts_with("is") => ("is", "Z"),
                (None, None, ty) if ty != "V" => ("get", ty),
                (Some(ty), None, "V") => ("set", ty),
                _ => continue,
            };
            let Some(suffix) = name.strip_prefix(prefix).filter(|s| !s.is_empty()) else {
                continue;
            };
            let access = properties.entry(decapitalize(suffix)).or_default();
            if prefix == "set" {
                access.setters.push((method, ty.to_owned()));
            } else if prefix == "is" || access.getter.is_none() {
                access.getter = Some((method, ty.to_owned()));
            }
        }
        let mut descriptors = Vec::new();
        for (name, access) in properties {
            let Some((_, ty)) = access.getter.as_ref().or(access.setters.first()) else {
                continue;
            };
            let property = self.allocate(PROPERTY, Data::Text(name))?;
            let kind = self.class_for_descriptor(self.object(class)?.owner, ty)?;
            self.put(property, "type", kind)?;
            if let Some((method, _)) = &access.getter {
                self.put(property, "read", *method)?;
            }
            if let Some((method, _)) = access.setters.iter().find(|(_, t)| t == ty) {
                self.put(property, "write", *method)?;
            }
            descriptors.push(property);
        }
        let info = self.new_object(INFO)?;
        let entries = self.allocate(&array_type(PROPERTY), Data::Values(descriptors))?;
        self.put(info, "properties", entries)?;
        Ok(info)
    }

    pub(super) fn beans(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        Ok(Some(match (m.class, m.name) {
            (CHANGE,"<init>")=>{
                if arg(args,0)?==Value::Null{return Err(crate::vm::Fault::new("java/lang/IllegalArgumentException","null source"));}
                for (key,&value) in ["Source","PropertyName","OldValue","NewValue"].into_iter().zip(args){self.put(this,key,value)?;}
                Value::Null
            }
            (CHANGE,"setPropagationId")=>{self.put(this,"PropagationId",arg(args,0)?)?;Value::Null}
            (CHANGE,"getSource"|"getPropertyName"|"getOldValue"|"getNewValue"|"getPropagationId")=>self.field(this,&m.name[3..]),
            (INTROSPECTOR, "getBeanInfo") if args.len() == 1 => self.bean_info(arg(args, 0)?)?,
            (INTROSPECTOR, "decapitalize") => self.string(decapitalize(self.text(arg(args, 0)?)?))?,
            (INFO, "getPropertyDescriptors") => self.field(this, "properties"),
            (PROPERTY, "<init>") if args.len()==2 => {
                let info=self.bean_info(args[1])?;
                let name=self.text(args[0])?.to_owned();
                let property=self.vm.heap.values(self.field(info,"properties"))?.iter().copied()
                    .find(|&p|self.text(p).ok()==Some(&name)&&self.field(p,"read")!=Value::Null&&self.field(p,"write")!=Value::Null)
                    .ok_or_else(||crate::vm::Fault::new("java/beans/IntrospectionException",name.clone()))?;
                self.object_mut(this)?.data=Data::Text(name);
                for field in ["type","read","write"]{self.put(this,field,self.field(property,field))?;}
                Value::Null
            }
            (PROPERTY | FEATURE, "getName") => self.string(self.text(this)?.to_owned())?,
            (PROPERTY, "getReadMethod") => self.field(this, "read"),
            (PROPERTY, "getWriteMethod") => self.field(this, "write"),
            (PROPERTY, "getPropertyType") => self.field(this, "type"),
            (PROPERTY | FEATURE, "getValue" | "setValue") => {
                let key = format!("attribute:{}", self.text(arg(args, 0)?)?);
                if m.name == "getValue" {
                    self.field(this, &key)
                } else {
                    self.put(this, &key, arg(args, 1)?)?;
                    Value::Null
                }
            }
            _ => return Ok(None),
        }))
    }
}
