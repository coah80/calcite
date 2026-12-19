use super::{arg, yaml::parse_yaml};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const COMPONENT_SERIALIZER:&str="net/kyori/adventure/serializer/configurate4/ConfigurateComponentSerializer";
const REFLECTOR:&str="io/leangen/geantyref/GenericTypeReflector";
const TOKEN:&str="io/leangen/geantyref/TypeToken";
const GEYSER_YAML:&str="org/geysermc/configurate/yaml/YamlConfigurationLoader";
const GEYSER_BUILDER:&str="org/geysermc/configurate/yaml/YamlConfigurationLoader$Builder";
const ABSTRACT:&str="org/spongepowered/configurate/loader/AbstractConfigurationLoader";
const ABSTRACT_BUILDER:&str="org/spongepowered/configurate/loader/AbstractConfigurationLoader$Builder";
const YAML: &str = "org/spongepowered/configurate/yaml/YamlConfigurationLoader";
const BUILDER: &str = "org/spongepowered/configurate/yaml/YamlConfigurationLoader$Builder";
const OPTIONS: &str = "org/spongepowered/configurate/ConfigurationOptions";
const NODE: &str = "org/spongepowered/configurate/ConfigurationNode";
const SERIALIZERS: &str =
    "org/spongepowered/configurate/serialize/TypeSerializerCollection$Builder";
pub(super) const STYLE: &str = "org/spongepowered/configurate/yaml/NodeStyle";

pub(super) fn assignable(class:&str,target:&str)->bool{
    matches!((class,target),(GEYSER_YAML|YAML,ABSTRACT|"org/spongepowered/configurate/loader/ConfigurationLoader")|(GEYSER_BUILDER|BUILDER,ABSTRACT_BUILDER))
}

pub(super) fn native(class: &str) -> bool {
    matches!(class, COMPONENT_SERIALIZER | GEYSER_YAML | GEYSER_BUILDER | ABSTRACT | ABSTRACT_BUILDER | REFLECTOR | TOKEN | YAML | BUILDER | OPTIONS | NODE | SERIALIZERS | STYLE)
}

impl Execution<'_> {
    fn config_node(&mut self, parent: Value, data: Value) -> Result<Value> {
        let node = self.new_object(NODE)?;
        self.put(node, "data", data)?;
        self.put(node, "options", self.field(parent, "options"))?;
        Ok(node)
    }

    fn node_value(&mut self, node: Value, ty: Value) -> Result<Value> {
        let data = self.field(node, "data");
        let options = self.field(node, "options");
        let serializers = self.field(options, "serializers");
        let class = self.text(ty)?.to_owned();
        let serializer = self.field(serializers, &class);
        if serializer != Value::Null {
            return self.virtual_call(serializer, "deserialize", "(Ljava/lang/reflect/Type;Lorg/spongepowered/configurate/ConfigurationNode;)Ljava/lang/Object;", &[ty, node]);
        }
        if data == Value::Null || self.is_instance(data, &class)? {
            return Ok(data);
        }
        if class == "java/lang/String" {
            let text = self.describe(data, "")?;
            return self.string(text);
        }
        Err(Fault::new(
            "org/spongepowered/configurate/serialize/SerializationException",
            format!("cannot deserialize {class}"),
        ))
    }

    pub(super) fn configurate(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let first = || arg(args, 0);
        let data = self.field(this, "data");
        let fallback = || {
            args.first()
                .copied()
                .unwrap_or_else(|| Value::zero(m.result()))
        };
        let result = match (m.class, m.name) {
            (COMPONENT_SERIALIZER,"configurate")=>self.named(COMPONENT_SERIALIZER,"configurate")?,
            (COMPONENT_SERIALIZER,"serializers")=>{
                let collection=self.new_object("org/spongepowered/configurate/serialize/TypeSerializerCollection")?;
                self.put(collection,"net/kyori/adventure/text/Component",this)?;
                collection
            }
            (COMPONENT_SERIALIZER,"deserialize")=>{
                let data=self.field(arg(args,1)?,"data");
                if data==Null{return Ok(Some(Null));}
                let json=self.encode_data(data)?;
                let input=self.string(json.to_string())?;
                let ty="net/kyori/adventure/text/serializer/gson/GsonComponentSerializer";
                let serializer=self.invoke(Member::new(ty,"gson","()Lnet/kyori/adventure/text/serializer/gson/GsonComponentSerializer;"),None,&[],false)?;
                self.virtual_call(serializer,"deserialize","(Ljava/lang/String;)Lnet/kyori/adventure/text/Component;",&[input])?
            }
            (REFLECTOR,"annotate")=>self.annotated_type(first()?)?,
            (REFLECTOR,"toCanonicalBoxed")=>{
                let annotated=first()?;
                let ty=self.field(annotated,"type");
                if ty==Null{return Err(Fault::null());}
                if self.vm.heap.class(ty)?=="java/lang/Class"&&let Some(&(_,_,wrapper))=super::PRIMITIVES.iter().find(|p|self.text(ty).ok()==Some(p.0)){
                    let boxed=self.vm.heap.class_object(0,wrapper)?;
                    self.annotated_type(boxed)?
                }else{annotated}
            }
            (REFLECTOR,"isMissingTypeParameters")=>{
                let ty=first()?;
                if self.vm.heap.class(ty)?=="java/lang/Class"{
                    let params=self.type_variables(ty,ty,None)?;
                    (!self.vm.heap.values(params)?.is_empty()).into()
                }else{false.into()}
            }
            (REFLECTOR,"box")=>return self.guava(Member::new("com/google/common/primitives/Primitives","wrap","(Ljava/lang/Class;)Ljava/lang/Class;"),this,args),
            (REFLECTOR,"erase")=>self.raw_type(first()?)?,
            (TOKEN,"get")=>{
                let token=self.new_object(TOKEN)?;
                self.token_type(token,arg(args,0)?)?
            }
            (TOKEN,"<init>")=>{
                let ty=self.captured_type(this)?;
                self.token_type(this,ty)?;
                Value::Null
            }
            (TOKEN,"getAnnotatedType")=>self.annotated_type(self.field(this,"type"))?,
            (TOKEN,"getType")=>self.field(this,"type"),
            (TOKEN,"getRawType")=>self.raw_type(self.field(this,"type"))?,
            (YAML|GEYSER_YAML, "builder") => self.new_object(if m.class==YAML{BUILDER}else{GEYSER_BUILDER})?,
            (BUILDER|GEYSER_BUILDER|ABSTRACT_BUILDER, "path" | "indent" | "nodeStyle") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (BUILDER|GEYSER_BUILDER|ABSTRACT_BUILDER, "defaultOptions") => {
                let options = self.new_object(OPTIONS)?;
                let options = self.apply_fn(first()?, options)?;
                self.put(this, "options", options)?;
                this
            }
            (OPTIONS, "serializers") => {
                let builder = self.new_object(SERIALIZERS)?;
                self.virtual_call(first()?, "accept", "(Ljava/lang/Object;)V", &[builder])?;
                self.put(this, "serializers", builder)?;
                this
            }
            (SERIALIZERS,"registerAll")=>{
                let entries=self.object(first()?)?.fields.clone();
                for (name,value) in entries{self.put(this,&name,value)?;}
                this
            }
            (SERIALIZERS, "register") => {
                let name = self.text(first()?)?.to_owned();
                self.put(this, &name, arg(args, 1)?)?;
                this
            }
            (BUILDER|GEYSER_BUILDER|ABSTRACT_BUILDER, "build") => self.copy_object(this, if self.vm.heap.class(this)?==GEYSER_BUILDER{GEYSER_YAML}else{YAML})?,
            (YAML|GEYSER_YAML|ABSTRACT, "load") => {
                let path = self.file_path(self.field(this, "path"))?;
                let data = if path.try_exists()? {
                    let bytes = self.read_file(&path)?;
                    self.charge(bytes.len())?;
                    let json = parse_yaml(&bytes).map_err(|e| {
                        Fault::new("org/spongepowered/configurate/loader/ParsingException", e)
                    })?;
                    self.decode_data(json, "java/util/LinkedHashMap")?
                } else {
                    Null
                };
                self.config_node(this, data)?
            }
            (NODE, "node") => {
                let keys = self.vm.heap.values(first()?)?.into_owned();
                let mut value = data;
                for key in keys {
                    value = match self.object(value).map(|obj| &obj.data) {
                        Ok(Data::Map(pairs)) => pairs
                            .iter()
                            .find(|(k, _)| self.equal(*k, key))
                            .map(|(_, v)| *v),
                        Ok(Data::Values(items)) => self
                            .field(key, "value")
                            .int()
                            .ok()
                            .and_then(|index| items.get(index as usize))
                            .copied(),
                        _ => None,
                    }
                    .unwrap_or_default();
                    if value == Null {
                        break;
                    }
                }
                self.config_node(this, value)?
            }
            (NODE, "virtual") => (data == Null).into(),
            (NODE, "get") => self.node_value(this, first()?)?,
            (NODE, "getList") => {
                if data == Null {
                    return Ok(Some(Null));
                }
                let mut values = Vec::new();
                let items = match &self.object(data)?.data {
                    Data::Values(items) => items.clone(),
                    _ => vec![data],
                };
                for item in items {
                    let child = self.config_node(this, item)?;
                    values.push(self.node_value(child, first()?)?);
                }
                self.list(values)?
            }
            (NODE, "getString" | "getBoolean" | "getLong" | "getInt") if data == Null => fallback(),
            (NODE, "getString") => {
                let text = self.describe(data, "")?;
                self.string(text)?
            }
            (NODE, "getBoolean") => match self.field(data, "value") {
                Int(value) => (value != 0).into(),
                _ => match self.text(data)?.to_ascii_lowercase().as_str() {
                    "true" | "yes" | "1" | "on" => true.into(),
                    "false" | "no" | "0" | "off" => false.into(),
                    _ => fallback(),
                },
            },
            (NODE, "getLong" | "getInt") => {
                let number = match self.field(data, "value") {
                    Int(i) => Some(i64::from(i)),
                    Long(i) => Some(i),
                    _ => self.text(data).ok().and_then(|s| s.parse().ok()),
                };
                if m.name == "getLong" {
                    number.map(Long)
                } else {
                    number.and_then(|i| i32::try_from(i).ok()).map(Int)
                }
                .unwrap_or_else(fallback)
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
