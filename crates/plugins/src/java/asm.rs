use super::{arg, members};
use crate::vm::{Class, Data, Execution, Fault, Member, Result, Value};
use ristretto_classfile::attributes::Attribute;

const READER: &str = "org/objectweb/asm/ClassReader";
const VISITOR: &str = "org/objectweb/asm/ClassVisitor";
const TYPE: &str = "org/objectweb/asm/Type";

pub(super) fn native(class: &str) -> bool {
    matches!(class, READER | VISITOR | TYPE)
}

impl Execution<'_> {
    fn visit_class_header(&mut self, class: &Class, visitor: Value) -> Result<()> {
        let version = &class.file.version;
        let version = i32::from(version.major()) | i32::from(version.minor()) << 16;
        let access = i32::from(class.file.access_flags.bits());
        let name = self.string(&class.name)?;
        let signature = class.generic_signature(&class.file.attributes)
            .map(|s| self.string(s)).transpose()?.unwrap_or_default();
        let parent = class.parent.as_ref().map(|s| self.string(s)).transpose()?.unwrap_or_default();
        let interfaces = class.interfaces.iter().map(|s| self.string(s)).collect::<Result<_>>()?;
        let interfaces = self.allocate("[Ljava/lang/String;", Data::Values(interfaces))?;
        self.override_call(visitor, "visit",
            "(IILjava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;)V",
            &[Value::Int(version), Value::Int(access), name, signature, parent, interfaces])?;
        for attribute in &class.file.attributes {
            let (annotations, visible) = match attribute {
                Attribute::RuntimeVisibleAnnotations { annotations, .. } => (annotations, true),
                Attribute::RuntimeInvisibleAnnotations { annotations, .. } => (annotations, false),
                _ => continue,
            };
            for annotation in annotations {
                let descriptor = self.string(class.utf8(annotation.type_index)?)?;
                let result = self.override_call(visitor, "visitAnnotation",
                    "(Ljava/lang/String;Z)Lorg/objectweb/asm/AnnotationVisitor;", &[descriptor, visible.into()])?;
                if result.is_some_and(|v| v != Value::Null) {
                    return Err(Fault::invalid("annotation value visitors are unsupported"));
                }
            }
        }
        self.override_call(visitor, "visitEnd", "()V", &[])?;
        Ok(())
    }

    pub(super) fn asm(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (TYPE, "getDescriptor") if m.descriptor == "(Ljava/lang/Class;)Ljava/lang/String;" =>
                self.string(members::descriptor(self.text(first()?)?))?,
            (TYPE, "getObjectType") => self.named(TYPE, &self.text(first()?)?.to_owned())?,
            (TYPE, "getClassName") => self.string(self.text(this)?.replace('/', "."))?,
            (VISITOR, "<init>") if args.len() == 1 => {
                self.put(this, "api", first()?)?;
                Value::Null
            }
            (READER, "<init>") if m.descriptor == "(Ljava/io/InputStream;)V" => {
                let bytes = self.remaining_bytes(first()?)?;
                self.charge(bytes.len() / 16)?;
                let data = self.allocate("[B", Data::Bytes(bytes))?;
                self.put(this, "classBytes", data)?;
                Value::Null
            }
            (READER, "accept") if args.len() == 2 && arg(args, 1)?.int()? & 1 != 0 => {
                let bytes = self.bytes(self.field(this, "classBytes"))?;
                let class = Class::parse(usize::MAX, self.owner, "", bytes)?;
                self.visit_class_header(&class, first()?)?;
                Value::Null
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
