use super::{arg, yaml::parse_yaml};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const COMPONENT_SERIALIZER:&str="net/kyori/adventure/serializer/configurate4/ConfigurateComponentSerializer";
const TYPE_MAP:&str="io/leangen/geantyref/AnnotatedTypeMap";
const REFLECTOR:&str="io/leangen/geantyref/GenericTypeReflector";
pub(super) const TOKEN:&str="io/leangen/geantyref/TypeToken";
const GEYSER_YAML:&str="org/geysermc/configurate/yaml/YamlConfigurationLoader";
const GEYSER_BUILDER:&str="org/geysermc/configurate/yaml/YamlConfigurationLoader$Builder";
const ABSTRACT:&str="org/spongepowered/configurate/loader/AbstractConfigurationLoader";
const ABSTRACT_BUILDER:&str="org/spongepowered/configurate/loader/AbstractConfigurationLoader$Builder";
const HOCON:&str="org/spongepowered/configurate/hocon/HoconConfigurationLoader";
const HOCON_BUILDER:&str="org/spongepowered/configurate/hocon/HoconConfigurationLoader$Builder";
const LOADER:&str="org/spongepowered/configurate/loader/ConfigurationLoader";
const COMMENTED:&str="org/spongepowered/configurate/CommentedConfigurationNode";
const SCOPED:&str="org/spongepowered/configurate/ScopedConfigurationNode";
const YAML: &str = "org/spongepowered/configurate/yaml/YamlConfigurationLoader";
const BUILDER: &str = "org/spongepowered/configurate/yaml/YamlConfigurationLoader$Builder";
const OPTIONS: &str = "org/spongepowered/configurate/ConfigurationOptions";
const NODE: &str = "org/spongepowered/configurate/ConfigurationNode";
const SERIALIZERS: &str =
    "org/spongepowered/configurate/serialize/TypeSerializerCollection$Builder";
pub(super) const STYLE: &str = "org/spongepowered/configurate/yaml/NodeStyle";

pub(super) fn assignable(class:&str,target:&str)->bool{
    matches!((class,target),(TYPE_MAP,"java/util/Map")|(NODE,COMMENTED|SCOPED)|(GEYSER_YAML|YAML|HOCON,ABSTRACT|LOADER)|(GEYSER_BUILDER|BUILDER|HOCON_BUILDER,ABSTRACT_BUILDER))
}

pub(super) fn native(class: &str) -> bool {
    matches!(class, HOCON|HOCON_BUILDER|COMMENTED|SCOPED|LOADER|TYPE_MAP | COMPONENT_SERIALIZER | GEYSER_YAML | GEYSER_BUILDER | ABSTRACT | ABSTRACT_BUILDER | REFLECTOR | TOKEN | YAML | BUILDER | OPTIONS | NODE | SERIALIZERS | STYLE)
}

impl Execution<'_> {
    fn config_node(&mut self, parent: Value, data: Value) -> Result<Value> {
        let node = self.new_object(NODE)?;
        self.put(node, "data", data)?;
        self.put(node, "options", self.field(parent, "options"))?;
        Ok(node)
    }

    fn set_node_data(&mut self,mut node:Value,mut value:Value)->Result<()>{
        loop{
            self.put(node,"data",value)?;
            let parent=self.field(node,"parent");
            if parent==Value::Null{return Ok(());}
            let key=self.field(node,"key");
            let mut data=self.field(parent,"data");
            if self.vm.heap.values(data).is_ok(){
                self.virtual_call(data,"set","(ILjava/lang/Object;)Ljava/lang/Object;",&[self.field(key,"value"),value])?;
                return Ok(());
            }
            if self.pairs(data).is_err(){data=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;}
            if value==Value::Null{self.virtual_call(data,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;}
            else{self.map_put(data,key,value)?;}
            if data==self.field(parent,"data"){return Ok(());}
            node=parent;
            value=data;
        }
    }

    fn node_value(&mut self, node: Value, ty: Value) -> Result<Value> {
        let data = self.field(node, "data");
        let options = self.field(node, "options");
        let serializers = self.field(options, "serializers");
        let ty=match self.field(ty,"type"){Value::Null=>ty,inner=>inner};
        let raw=self.raw_type(ty)?;
        let class=self.text(raw)?.to_owned();
        if data!=Value::Null&&matches!(class.as_str(),"java/util/Set"|"java/util/List")&&raw!=ty{
            let element=self.generic_arguments(ty)?.first().copied().ok_or_else(Fault::null)?;
            let set=class=="java/util/Set";
            let output=if set{self.set(Vec::new())?}else{self.list(Vec::new())?};
            let values=match &self.object(data)?.data{Data::Values(values)=>values.clone(),_=>vec![data]};
            for item in values{
                let child=self.config_node(node,item)?;
                let value=self.node_value(child,element)?;
                self.add_element(output,value,set)?;
            }
            return Ok(output);
        }
        let serializer = self.field(serializers, &class);
        if serializer != Value::Null {
            return self.virtual_call(serializer, "deserialize", "(Ljava/lang/reflect/Type;Lorg/spongepowered/configurate/ConfigurationNode;)Ljava/lang/Object;", &[ty, node]);
        }
        if self.vm.classes.find(self.owner,&class)?.is_some()&&(data==Value::Null||self.pairs(data).is_ok()){
            let json=if data==Value::Null{serde_json::json!({})}else{self.encode_data(data)?};
            let gson=self.new_object("com/google/gson/Gson")?;
            return self.decode_typed(gson,json,&format!("L{class};"),0);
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
        let class=match m.class{COMMENTED|SCOPED=>NODE,HOCON_BUILDER|GEYSER_BUILDER|ABSTRACT_BUILDER=>BUILDER,HOCON|GEYSER_YAML|LOADER|ABSTRACT=>YAML,_=>m.class};
        let result = match (class, m.name) {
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
            (TYPE_MAP,"<init>")=>{self.object_mut(this)?.data=Data::Map(Vec::new());Null}
            (TYPE_MAP,_)=>return self.collections(Member::new("java/util/Map",m.name,m.descriptor),this,args),
            (REFLECTOR,"getFieldType")=>{
                if m.result()=="Ljava/lang/reflect/AnnotatedType;"{
                    self.virtual_call(first()?,"getAnnotatedType","()Ljava/lang/reflect/AnnotatedType;",&[])?
                }else{self.virtual_call(first()?,"getGenericType","()Ljava/lang/reflect/Type;",&[])?}
            }
            (REFLECTOR,"isSuperType")=>{
                let base=self.raw_type(first()?)?;
                let derived=self.raw_type(arg(args,1)?)?;
                self.virtual_call(base,"isAssignableFrom","(Ljava/lang/Class;)Z",&[derived])?
            }
            (REFLECTOR,"updateAnnotations")=>{
                let ty=first()?;
                let class=self.vm.heap.class(ty)?.to_owned();
                let copy=self.copy_object(ty,&class)?;
                self.put(copy,"typeAnnotations",arg(args,1)?)?;
                copy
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
            (TOKEN,"equals")=>{
                let other=first()?;
                (other!=Null&&self.is_instance(other,TOKEN)?&&self.java_equals(self.field(this,"type"),self.field(other,"type"))?).into()
            }
            (TOKEN,"hashCode")=>Int(self.component_hash(self.field(this,"type"),"Ljava/lang/Object;")?),
            (TOKEN,"getType")=>self.field(this,"type"),
            (TOKEN,"getRawType")=>self.raw_type(self.field(this,"type"))?,
            (YAML,"builder")=>self.new_object(match m.class{HOCON=>HOCON_BUILDER,GEYSER_YAML=>GEYSER_BUILDER,_=>BUILDER})?,
            (BUILDER,"file"|"path")=>{
                self.put(this,"source",Null)?;
                self.put(this,"sink",Null)?;
                self.put(this,"path",first()?)?;
                this
            }
            (BUILDER, "source" | "sink" | "prettyPrinting" | "emitComments" | "indent" | "nodeStyle") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (BUILDER, "defaultOptions") => {
                let mut options=self.field(this,"options");
                if options==Null{options=self.new_object(OPTIONS)?;}
                if args.is_empty(){return Ok(Some(options));}
                let options=if self.vm.heap.class(first()?)?==OPTIONS{first()?}else{self.apply_fn(first()?,options)?};
                self.put(this, "options", options)?;
                this
            }
            (OPTIONS,"header"|"implicitInitialization")=>{
                if args.is_empty(){return Ok(Some(self.field(this,m.name)));}
                let copy=self.copy_object(this,OPTIONS)?;
                self.put(copy,m.name,first()?)?;
                copy
            }
            (OPTIONS,"defaults")=>self.new_object(OPTIONS)?,
            (OPTIONS,"shouldCopyDefaults") if args.is_empty()=>self.field(this,"copyDefaults").truth().into(),
            (OPTIONS,"shouldCopyDefaults")=>{
                let copy=self.copy_object(this,OPTIONS)?;
                self.put(copy,"copyDefaults",first()?)?;
                copy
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
            (BUILDER,"build")=>self.copy_object(this,match self.vm.heap.class(this)?{HOCON_BUILDER=>HOCON,GEYSER_BUILDER=>GEYSER_YAML,_=>YAML})?,
            (YAML,"save")=>{
                let node=first()?;
                let mut json=self.encode_data(self.field(node,"data"))?;
                if json.is_null(){json=serde_json::json!({});}
                let mut output=String::new();
                let header=self.field(self.field(node,"options"),"header");
                if header!=Null && self.field(this,"emitComments")!=Int(0){
                    for line in self.text(header)?.lines(){output.push_str("# ");output.push_str(line);output.push('\n');}
                }
                if self.field(this,"prettyPrinting")==Int(0){output.push_str(&json.to_string());}
                else{output.push_str(&format!("{json:#}"));}
                output.push('\n');
                let sink=self.field(this,"sink");
                if sink==Null{
                    let path=self.private_path(self.principal,&self.file_path(self.field(this,"path"))?)?;
                    self.write_file(&path,output.as_bytes())?;
                }else{
                    let writer=self.virtual_call(sink,"call","()Ljava/lang/Object;",&[])?;
                    let text=self.string(output)?;
                    let written=self.virtual_call(writer,"write","(Ljava/lang/String;)V",&[text]);
                    self.virtual_call(writer,"close","()V",&[])?;
                    written?;
                }
                Null
            }
            (YAML, "load") => {
                let source=self.field(this,"source");
                let bytes=if source==Null{
                    let path=self.file_path(self.field(this,"path"))?;
                    if path.try_exists()?{Some(self.read_file(&path)?)}else{None}
                }else{
                    let reader=self.virtual_call(source,"call","()Ljava/lang/Object;",&[])?;
                    let bytes=self.remaining_bytes(reader);
                    self.virtual_call(reader,"close","()V",&[])?;
                    Some(bytes?)
                };
                let data=if let Some(bytes)=bytes{
                    self.charge(bytes.len())?;
                    let json = if self.vm.heap.class(this)?==HOCON{super::hocon::parse(&bytes)}else{parse_yaml(&bytes)}.map_err(|e| {
                        Fault::new("org/spongepowered/configurate/loader/ParsingException", e)
                    })?;
                    self.decode_data(json, "java/util/LinkedHashMap")?
                } else {
                    Null
                };
                self.config_node(this, data)?
            }
            (NODE,"set"|"raw") if !args.is_empty()=>{
                self.set_node_data(this,*args.last().ok_or_else(Fault::null)?)?;
                this
            }
            (NODE,"raw")=>data,
            (NODE,"key"|"parent"|"options")=>self.field(this,m.name),
            (NODE,"childrenMap")=>{
                let entries=self.pairs(data).unwrap_or_default().to_vec();
                let mut children=Vec::with_capacity(entries.len());
                for (key,value) in entries{
                    let node=self.config_node(this,value)?;
                    self.put(node,"key",key)?;
                    self.put(node,"parent",this)?;
                    children.push((key,node));
                }
                self.allocate("java/util/LinkedHashMap",Data::Map(children))?
            }
            (NODE, "node") => {
                let keys = self.vm.heap.values(first()?)?.into_owned();
                let mut parent=this;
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
                    let node=self.config_node(parent,value)?;
                    self.put(node,"parent",parent)?;
                    self.put(node,"key",key)?;
                    parent=node;
                }
                parent
            }
            (NODE,"isMap")=>self.pairs(data).is_ok().into(),
            (NODE,"isList")=>self.vm.heap.values(data).is_ok().into(),
            (NODE, "virtual") => (data == Null).into(),
            (NODE,"get")=>{
                let value=self.node_value(this,first()?)?;
                if value==Null&&args.len()==2{
                    let default=arg(args,1)?;
                    if self.field(self.field(this,"options"),"copyDefaults").truth(){self.set_node_data(this,default)?;}
                    default
                }else{value}
            }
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
