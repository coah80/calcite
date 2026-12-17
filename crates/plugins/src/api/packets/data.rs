use crate::MetadataValue;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const ACCESSOR: &str = "net/minecraft/network/syncher/EntityDataAccessor";
const SERIALIZER: &str = "net/minecraft/network/syncher/EntityDataSerializer";
const SERIALIZERS: &str = "net/minecraft/network/syncher/EntityDataSerializers";
pub(super) const DATA_VALUE: &str = "net/minecraft/network/syncher/SynchedEntityData$DataValue";
const ROTATIONS: &str = "net/minecraft/core/Rotations";
const ROTATION_AXES: [&str;3] = ["x","y","z"];
const ADVENTURE: &str = "io/papermc/paper/adventure/PaperAdventure";
pub(super) use crate::api::inventory::NATIVE_COMPONENT as COMPONENT;
const SERIALIZATION:&str="net/minecraft/network/chat/ComponentSerialization";
const JAVA_OPS:&str="com/mojang/serialization/JavaOps";
const NBT_OPS:&str="net/minecraft/nbt/NbtOps";
const OPS:&str="com/mojang/serialization/DynamicOps";
const CODEC:&str="com/mojang/serialization/Codec";
const ENCODER:&str="com/mojang/serialization/Encoder";
const RESULT:&str="com/mojang/serialization/DataResult";

pub(super) fn native(name:&str)->bool {
    matches!(name,ROTATIONS|SERIALIZATION|JAVA_OPS|NBT_OPS|OPS|CODEC|ENCODER|RESULT|ACCESSOR|SERIALIZER|SERIALIZERS|DATA_VALUE|ADVENTURE)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(JAVA_OPS|NBT_OPS,OPS)|(CODEC,ENCODER))
}

impl Execution<'_> {
    pub(crate) fn data_accessors(&self,class:&str)->Vec<(&'static str,u8,&'static str)> {
        if !class.starts_with("net/minecraft/world/entity/") {return Vec::new();}
        let owner=class.rsplit(['/','$']).next().unwrap_or_default();
        (self.vm.environment.entity_fields)(owner)
    }

    pub(super) fn accessor_field(&mut self,m:Member<'_>)->Result<Option<Value>> {
        match(m.class,m.name) {
            (SERIALIZATION,"CODEC")=>return self.named(CODEC,COMPONENT).map(Some),
            (JAVA_OPS|NBT_OPS,"INSTANCE")=>return self.named(m.class,"INSTANCE").map(Some),
            _=>{}
        }
        if m.class==SERIALIZERS && m.descriptor=="Lnet/minecraft/network/syncher/EntityDataSerializer;" {
            return self.named(SERIALIZER,m.name).map(Some);
        }
        if m.descriptor!="Lnet/minecraft/network/syncher/EntityDataAccessor;" {return Ok(None);}
        let mut class=m.class;
        loop {
            if let Some((field,index,serializer))=self.data_accessors(class).into_iter().find(|(key,_,_)|*key==m.name){
                return self.make_accessor(field,index,serializer).map(Some);
            }
            let Some(parent)=crate::api::internals::superclass(class) else{return Ok(None)};
            class=parent;
        }
    }

    pub(super) fn make_accessor(&mut self,field:&str,index:u8,serializer:&str)->Result<Value>{
        let accessor=self.named(ACCESSOR,&format!("{field}.{index}.{serializer}"))?;
        let serializer=self.named(SERIALIZER,serializer)?;
        self.put(accessor,"id",Value::Int(i32::from(index)))?;
        self.put(accessor,"serializer",serializer)?;
        Ok(accessor)
    }

    pub(super) fn native_rotations(&mut self,angles:[f32;3])->Result<Value>{
        let object=self.new_object(ROTATIONS)?;
        for (axis,angle) in ROTATION_AXES.into_iter().zip(angles){self.put(object,axis,Value::Float(angle))?;}
        Ok(object)
    }

    pub(super) fn entity_data_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        let first=||arg(args,0);
        let value=match (m.class,m.name) {
            (ROTATIONS,"<init>")=>{
                for (i,axis) in ROTATION_AXES.into_iter().enumerate(){self.put(this,axis,Value::Float(arg(args,i)?.float()?))?;}
                Value::Null
            }
            (ROTATIONS,"x"|"y"|"z"|"getX"|"getY"|"getZ"|"getWrappedX"|"getWrappedY"|"getWrappedZ")=>{
                let axis=m.name.trim_start_matches("getWrapped").trim_start_matches("get").to_ascii_lowercase();
                let value=self.field(this,&axis).float()?;
                Value::Float(if m.name.starts_with("getWrapped"){(value+180.).rem_euclid(360.)-180.}else{value})
            }
            (ROTATIONS,"equals")=>{
                let other=first()?;
                (self.vm.heap.class(other).ok()==Some(ROTATIONS)&&ROTATION_AXES.iter().all(|axis|self.field(this,axis)==self.field(other,axis))).into()
            }
            (CODEC|ENCODER,"encodeStart") if self.text(this).ok()==Some(COMPONENT)=>{
                let ops=self.vm.heap.class(first()?)?;
                if !matches!(ops,JAVA_OPS|NBT_OPS){return Ok(None);}
                let java=ops==JAVA_OPS;
                let tag=crate::message_tag(&self.message(arg(args,1)?)?);
                let value=self.tag_object(&tag,java)?;
                self.boxed(RESULT,value)?
            }
            (RESULT,"isSuccess")=>Value::Int(1),
            (RESULT,"getOrThrow"|"getPartialOrThrow")=>self.field(this,"value"),
            (RESULT,"error"|"result"|"resultOrPartial")=>{
                let value=if m.name=="error"{Value::Null}else{self.field(this,"value")};
                self.boxed("java/util/Optional",value)?
            }
            (ADVENTURE,"asVanilla") if m.result()=="Lnet/minecraft/world/scores/TeamColor;"=>{
                let color=self.text(first()?)?.to_ascii_lowercase();
                self.named(super::team::COLOR,&color)?
            }
            (ADVENTURE,"asVanilla"|"asAdventure")=>{
                if first()?==Value::Null {return Ok(Some(Value::Null));}
                let text=self.message(first()?)?;
                if m.name=="asVanilla" {self.allocate(COMPONENT,Data::Rich(Box::new(text)))?}else{self.component(text)?}
            }
            (DATA_VALUE,"create")=>self.synced_value(first()?,arg(args,1)?)?,
            (ACCESSOR|DATA_VALUE,"<init>")=>{
                self.put(this,"id",first()?)?;
                self.put(this,"serializer",arg(args,1)?)?;
                if m.class==DATA_VALUE { self.put(this,"value",arg(args,2)?)?; }
                Value::Null
            }
            (SERIALIZER,"createAccessor")=>{
                let accessor=self.new_object(ACCESSOR)?;
                self.put(accessor,"serializer",this)?;
                self.put(accessor,"id",first()?)?;
                accessor
            }
            (DATA_VALUE|ACCESSOR,"id"|"serializer"|"value")=>self.field(this,m.name),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn metadata_values(&mut self,list:Value)->Result<Vec<(u8, MetadataValue)>> {
        let entries=self.iterable_items(list)?;
        if entries.len()>255{return Err(Fault::invalid("too many metadata fields"));}
        let mut results=Vec::with_capacity(entries.len());
        for entry in entries {
            let index=self.field(entry,"id").int()?;
            if !(0..255).contains(&index){return Err(Fault::invalid("bad entity field index"));}
            let kind=self.text(self.field(entry,"serializer"))?.to_owned();
            let object=self.field(entry,"value");
            let primitive=if matches!(object,Value::Ref(_)){self.field(object,"value")}else{object};
            let data=match kind.as_str(){
                "BYTE"=>MetadataValue::Byte(primitive.int()? as u8),
                "INT"=>MetadataValue::Int(primitive.int()?),
                "FLOAT"=>MetadataValue::Float(primitive.float()?),
                "BOOLEAN"=>MetadataValue::Bool(primitive.int()?!=0),
                "STRING"=>MetadataValue::Text(self.packet_text(object)?.to_owned()),
                "COMPONENT"=>MetadataValue::Component(self.message(object)?),
                "OPTIONAL_COMPONENT"=>MetadataValue::Name(if primitive==Value::Null{None}else{Some(self.message(primitive)?)}),
                "VECTOR3"=>MetadataValue::Vector(self.coordinates(object)?.map(|n|n as f32)),
                "ROTATIONS"=>{
                    let mut angles=[0.;3];
                    for (angle,axis) in angles.iter_mut().zip(ROTATION_AXES){*angle=self.field(object,axis).float()?;}
                    MetadataValue::Rotations(angles)
                }
                "QUATERNION"=>{
                    let [x,y,z]=self.coordinates(object)?.map(|n|n as f32);
                    MetadataValue::Rotation([x,y,z,self.field(object,"w").float()?])
                }
                "ITEM_STACK"=>MetadataValue::Item(self.item_data(object)?.clone()),
                "HUMANOID_ARM"=>MetadataValue::Arm(self.field(object,"ordinal").int()?),
                "PARTICLES" if self.iterable_items(object)?.is_empty()=>MetadataValue::Particles(Vec::new()),
                "OPTIONAL_BLOCK_POS"=>MetadataValue::OptionalBlockPos(if primitive==Value::Null{None}else{
                    let [x,y,z]=self.position_from(&[primitive])?;
                    Some(calcite_data::pack_block_position(x,y,z))
                }),
                "OPTIONAL_UNSIGNED_INT"=>MetadataValue::OptionalUnsignedInt(if primitive==Value::Null{None}else{Some(primitive.int()?)}),
                "POSE"=>MetadataValue::Pose(self.field(object,"ordinal").int()?),
                _=>return Err(Fault::invalid(format!("unsupported entity metadata serializer {kind}"))),
            };
            results.push((index as u8,data));
        }
        Ok(results)
    }
}
