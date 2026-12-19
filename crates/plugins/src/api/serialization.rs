use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::color::COLOR;
use super::inventory::{STACK,CRAFT_STACK,FIREWORK};
mod items;
use super::location::{LOCATION,VECTOR};
use super::config::config_error;

pub(super) const REGISTRY:&str="org/bukkit/configuration/serialization/ConfigurationSerialization";
pub(super) const SERIALIZABLE:&str="org/bukkit/configuration/serialization/ConfigurationSerializable";
const ALIAS:&str="org/bukkit/configuration/serialization/SerializableAs";
const MAP:&str="java/util/LinkedHashMap";

impl Execution<'_>{
    fn alias(&mut self,class:Value)->Result<String>{
        let owner=self.object(class)?.owner;
        let name=self.text(class)?.to_owned();
        if self.vm.classes.find(owner,&name)?.is_some() {
            let ty=self.vm.heap.class_object(owner,ALIAS)?;
            let value=self.virtual_call(class,"getAnnotation","(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;",&[ty])?;
            if value!=Value::Null {return Ok(self.text(self.field(value,"value"))?.to_owned());}
        }
        if name==CRAFT_STACK{return Ok(STACK.replace('/',"."));}
        if name==COLOR{return Ok("Color".into());}
        if name==FIREWORK{return Ok("Firework".into());}
        Ok(name.replace('/',"."))
    }

    fn config_class(&self,name:&str)->Option<(usize,String)>{
        match name {
            "Color"|"org.bukkit.Color"=>Some((self.owner,COLOR.into())),
            "Firework"|"org.bukkit.FireworkEffect"=>Some((self.owner,FIREWORK.into())),
            "ItemMeta"=>Some((self.owner,super::inventory::CRAFT_META.into())),
            "org.bukkit.inventory.ItemStack"=>Some((self.owner,STACK.into())),
            "org.bukkit.Location"=>Some((self.owner,LOCATION.into())),
            "org.bukkit.util.Vector"|"Vector"=>Some((self.owner,VECTOR.into())),
            _=>self.vm.bindings.serializers.get(name).cloned()
        }
    }

    pub(super) fn map_property(&mut self,map:Value,name:&str,value:Value)->Result<()>{
        let key=self.vm.heap.intern(name)?;
        self.map_put(map,key,value)?;
        Ok(())
    }

    fn serialize_position(&mut self,value:Value)->Result<Value>{
        let map=self.allocate(MAP,Data::Map(Vec::new()))?;
        let location=self.vm.heap.class(value)?==LOCATION;
        if location && self.field(value,"world")!=Value::Null{
            let index=self.level_index(self.field(value,"world"))?;
            let world=self.server()?.world(index).ok_or_else(||config_error("world unloaded"))?;
            let name=self.string(world.name)?;
            self.map_property(map,"world",name)?;
        }
        for field in ["x","y","z","pitch","yaw"] {
            let value=self.field(value,field);
            if value==Value::Null {continue;}
            let ty=if matches!(value,Value::Float(_)){"java/lang/Float"}else{"java/lang/Double"};
            let number=self.boxed(ty,value)?;
            self.map_property(map,field,number)?;
        }
        Ok(map)
    }

    pub(crate) fn serialize_config(&mut self,value:Value)->Result<Option<Value>>{
        let object=self.object(value)?;
        let (class,owner)=(object.class.clone(),object.owner);
        if !matches!(class.as_ref(),LOCATION|VECTOR|COLOR|STACK|CRAFT_STACK|FIREWORK) && !self.vm.bindings.serializers.values().any(|(id,name)|*id==owner&&name==class.as_ref()) {
            return Ok(None);
        }
        let ty=self.vm.heap.class_object(owner,&class)?;
        let alias=self.alias(ty)?;
        let key=self.vm.heap.intern("==")?;
        let name=self.string(alias)?;
        let serialized=self.virtual_call(value,"serialize","()Ljava/util/Map;",&[])?;
        let mut pairs=vec![(key,name)];
        pairs.extend_from_slice(self.pairs(serialized)?);
        self.allocate(MAP,Data::Map(pairs)).map(Some)
    }

    fn deserialize_position(&mut self,ty:&str,map:Value)->Result<Value>{
        let object=self.new_object(ty)?;
        if ty==LOCATION {
            let name=self.section_value(map,"world");
            if name!=Value::Null{
                let world=self.find_world(name)?;
                if world==Value::Null{return Err(config_error("unknown world in saved location"));}
                self.put(object,"world",world)?;
            }
        }
        for field in ["x","y","z","pitch","yaw"]{
            let rotation=matches!(field,"pitch"|"yaw");
            if rotation&&ty==VECTOR {continue;}
            let input=self.section_value(map,field);
            let n=if input==Value::Null {0.0}else{self.field(input,"value").number().map_err(|_|config_error("expected numeric coordinate"))?};
            let val=if rotation{Value::Float(n as f32)}else{Value::Double(n)};
            self.put(object,field,val)?;
        }
        Ok(object)
    }

    pub(crate) fn deserialize_config(&mut self,map:Value,class:Option<Value>)->Result<Value>{
        let (owner,ty)=if let Some(class)=class{
            (self.object(class)?.owner,self.text(class)?.to_owned())
        }else{
            let tag=self.section_value(map,"==");
            let alias=self.text(tag).map_err(|_|config_error("missing type identifier"))?;
            self.config_class(alias).ok_or_else(||config_error(format!("unregistered configuration type {alias}")))?
        };
        if matches!(ty.as_str(),STACK|CRAFT_STACK){return self.stack_from_map(map);}
        if ty==super::inventory::CRAFT_META{return self.legacy_meta(map);}
        if ty==COLOR{return self.deserialize_color(map);}
        if ty==FIREWORK{return self.deserialize_firework(map);}
        if matches!(ty.as_str(),LOCATION|VECTOR) {return self.deserialize_position(&ty,map);}
        let class=self.vm.classes.required(owner,&ty)?;
        self.initialize(&class)?;
        let desc=format!("(Ljava/util/Map;)L{ty};");
        for method in ["deserialize","valueOf"]{
            if let Some(index)=class.method(method,&desc){
                return self.execute(&class,index,Value::Null,&[map]);
            }
        }
        let index=class.method("<init>","(Ljava/util/Map;)V").ok_or_else(||config_error(format!("{ty} cannot deserialize a map")))?;
        let value=self.vm.heap.allocate(owner,&ty,Data::Empty)?;
        self.execute(&class,index,value,&[map])?;
        Ok(value)
    }

    pub(super) fn serialization_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match m.name{
            "registerClass"=>{
                let class=first()?;
                let owner=self.object(class)?.owner;
                let key=self.text(class)?.to_owned();
                if let Some(&name)=args.get(1){
                    let name=self.text(name)?.to_owned();
                    self.vm.bindings.serializers.insert(name,(owner,key));
                }else{
                    let name=self.alias(class)?;
                    self.vm.bindings.serializers.insert(name,(owner,key.clone()));
                    self.vm.bindings.serializers.insert(key.replace('/',"."),(owner,key));
                }
                Null
            }
            "unregisterClass"=>{
                let v=first()?;
                let name=self.text(v)?.to_owned();
                if self.vm.heap.class(v)?=="java/lang/Class" {
                    let owner=self.object(v)?.owner;
                    self.vm.bindings.serializers.retain(|_,(id,ty)|*id!=owner||*ty!=name);
                }else{self.vm.bindings.serializers.remove(&name);}
                Null
            }
            "getAlias"=>{let name=self.alias(first()?)?;self.string(name)?}
            "getClassByAlias"=>match self.config_class(self.text(first()?)?){
                Some((owner,ty))=>self.vm.heap.class_object(owner,&ty)?,
                None=>Null
            }
            "serialize" if matches!(self.vm.heap.class(this)?,STACK|CRAFT_STACK)=>self.stack_map(this)?,
            "deserialize" if matches!(m.class,STACK|CRAFT_STACK)=>self.stack_from_map(first()?)?,
            "serialize" if matches!(self.vm.heap.class(this)?,LOCATION|VECTOR)=>self.serialize_position(this)?,
            "deserialize" if matches!(m.class,LOCATION|VECTOR)=>self.deserialize_position(m.class,first()?)?,
            "deserializeObject"=>self.deserialize_config(first()?,args.get(1).copied())?,
            _=>return Err(Fault::missing(&m)),
        };
        Ok(Some(result))
    }
}
