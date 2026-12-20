use super::data::DATA_VALUE;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::MetadataValue;

pub(in crate::api) const SYNC:&str="net/minecraft/network/syncher/SynchedEntityData";
const ITEM:&str="net/minecraft/network/syncher/SynchedEntityData$DataItem";
const ITEMS:&str="[Lnet/minecraft/network/syncher/SynchedEntityData$DataItem;";
const BUILDER:&str="net/minecraft/network/syncher/SynchedEntityData$Builder";

pub(super) fn native(name:&str)->bool{matches!(name,SYNC|ITEM|BUILDER)}

impl Execution<'_>{
    fn initial_data(&mut self,value:MetadataValue)->Result<Value>{
        use Value::{Int,Null};
        match value{
            MetadataValue::Byte(n)=>self.boxed("java/lang/Byte",Int(i32::from(n as i8))),
            MetadataValue::Int(n)=>self.boxed("java/lang/Integer",Int(n)),
            MetadataValue::Float(n)=>self.boxed("java/lang/Float",Value::Float(n)),
            MetadataValue::Bool(b)=>self.boxed("java/lang/Boolean",b.into()),
            MetadataValue::Pose(n)=>self.enum_at("net/minecraft/world/entity/Pose",n),
            MetadataValue::Arm(n)=>self.enum_at("net/minecraft/world/entity/HumanoidArm",n),
            MetadataValue::Particles(v) if v.is_empty()=>self.list(Vec::new()),
            MetadataValue::Name(None)|MetadataValue::OptionalBlockPos(None)=>self.boxed("java/util/Optional",Null),
            MetadataValue::OptionalBlockPos(Some(pos))=>{
                let block=self.native_block_pos(calcite_data::unpack_block_position(pos))?;
                self.boxed("java/util/Optional",block)
            }
            MetadataValue::OptionalUnsignedInt(v)=>self.boxed("java/util/OptionalInt",v.map_or(Null,Int)),
            MetadataValue::Text(text)=>self.string(text),
            MetadataValue::Item(stack)=>self.native_stack(stack),
            MetadataValue::Rotation(rotation)=>self.joml(crate::java::vectors::QUATERNION,rotation.map(f64::from)),
            MetadataValue::Vector([x,y,z])=>self.joml(crate::java::vectors::VECTOR,[x,y,z,0.].map(f64::from)),
            MetadataValue::Rotations(angles)=>self.native_rotations(angles),
            _=>Err(Fault::invalid("unsupported metadata default")),
        }
    }

    pub(super) fn synced_data(&mut self,entity:Value)->Result<Value>{
        let existing=self.field(entity,"entityData");
        if existing!=Value::Null{return Ok(existing);}
        let kind=self.field(entity,"entityType");
        let key=if kind==Value::Null{"minecraft:player"}else{self.text(kind)?};
        let id=(self.vm.environment.entry_id)("minecraft:entity_type",key).ok_or_else(||Fault::invalid("unknown entity type"))?;
        let fields=(self.vm.environment.entity_layout)(id as usize);
        let mut entries=Vec::with_capacity(fields.len());
        for field in fields{
            let accessor=self.make_accessor(field.name,field.index,field.serializer)?;
            let initial=self.initial_data(field.default)?;
            let item=self.new_object(ITEM)?;
            self.put(item,"accessor",accessor)?;
            self.put(item,"initialValue",initial)?;
            self.put(item,"value",initial)?;
            entries.push(item);
        }
        let items=self.allocate(ITEMS,Data::Values(entries))?;
        let data=self.new_object(SYNC)?;
        self.put(data,"itemsById",items)?;
        if self.field(entity,"networkId")==Value::Null { self.put(data,"entity",entity)?; }
        self.put(entity,"entityData",data)?;
        Ok(data)
    }

    fn data_item(&self,data:Value,accessor:Value)->Result<Value>{
        let index=self.field(accessor,"id").int()?;
        let serializer=self.field(accessor,"serializer");
        let items=self.vm.heap.values(self.field(data,"itemsById"))?;
        for &item in items.iter(){
            let current=self.field(item,"accessor");
            if self.field(current,"id")==Value::Int(index) && self.field(current,"serializer")==serializer{
                return Ok(item);
            }
        }
        Err(Fault::invalid("mismatched entity data accessor"))
    }

    pub(super) fn synced_value(&mut self,accessor:Value,object:Value)->Result<Value>{
        let value=self.new_object(DATA_VALUE)?;
        self.put(value,"id",self.field(accessor,"id"))?;
        self.put(value,"serializer",self.field(accessor,"serializer"))?;
        self.put(value,"value",object)?;
        Ok(value)
    }

    fn write_data_item(&mut self,item:Value,value:Value,force:bool)->Result<()>{
        if force||!self.equal(value,self.field(item,"value")){
            self.put(item,"value",value)?;
            self.put(item,"dirty",true.into())?;
        }
        Ok(())
    }

    pub(super) fn set_entity_property(&mut self,entity:Value,name:&str,value:Value)->Result<()>{
        let data=self.synced_data(entity)?;
        let key=match name{
            "setCustomName"=>"DATA_CUSTOM_NAME",
            "setCustomNameVisible"=>"DATA_CUSTOM_NAME_VISIBLE",
            "setSilent"=>"DATA_SILENT",
            "setNoGravity"=>"DATA_NO_GRAVITY",
            "setPose"=>"DATA_POSE",
            _=>"DATA_SHARED_FLAGS_ID",
        };
        let object=self.vm.heap.values(self.field(data,"itemsById"))?.iter().copied().find(|item|{
            self.text(self.field(*item,"accessor")).is_ok_and(|s|s.split('.').next()==Some(key))
        }).ok_or_else(||Fault::invalid("missing entity data field"))?;
        let value=match key {
            "DATA_CUSTOM_NAME"=>self.boxed("java/util/Optional",value)?,
            "DATA_POSE"=>value,
            "DATA_SHARED_FLAGS_ID"=>{
                let mask=match name {
                    "setShiftKeyDown"=>2,"setSprinting"=>8,"setSwimming"=>16,"setInvisible"=>32,
                    "setGlowingTag"=>64,_=>return Err(Fault::invalid("unknown entity flag")),
                };
                let old=self.field(self.field(object,"value"),"value").int()?;
                let flags=if value.truth(){old|mask}else{old&!mask};
                self.boxed("java/lang/Byte",Value::Int(flags))?
            }
            _=>self.boxed("java/lang/Boolean",value)?,
        };
        self.write_data_item(object,value,false)
    }

    pub(super) fn synced_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (BUILDER,"<init>")=>{
                self.put(this,"entity",first()?)?;
                let items=self.allocate(ITEMS,Data::Values(Vec::new()))?;
                self.put(this,"itemsById",items)?;
                Value::Null
            }
            (BUILDER,"define")=>{
                let (accessor,initial)=(first()?,arg(args,1)?);
                let items=self.field(this,"itemsById");
                let index=self.field(accessor,"id");
                if self.vm.heap.values(items)?.iter().any(|&item|self.field(self.field(item,"accessor"),"id")==index){
                    return Err(Fault::new("java/lang/IllegalArgumentException",format!("Duplicate id value for {}!",index.int()?)));
                }
                let item=self.new_object(ITEM)?;
                self.put(item,"accessor",accessor)?;
                self.put(item,"initialValue",initial)?;
                self.put(item,"value",initial)?;
                self.vm.heap.values_mut(items)?.push(item);
                this
            }
            (BUILDER,"build")=>{
                let data=self.new_object(SYNC)?;
                self.put(data,"itemsById",self.field(this,"itemsById"))?;
                data
            }
            (SYNC,"markDirty")=>{
                let item=self.data_item(this,first()?)?;
                self.put(item,"dirty",true.into())?;
                Value::Null
            }
            (SYNC,"set")=>{
                let item=self.data_item(this,first()?)?;
                self.write_data_item(item,arg(args,1)?,args.get(2).is_some_and(|v|v.truth()))?;
                Value::Null
            }
            (SYNC,"get"|"getItem")=>{
                let item=self.data_item(this,first()?)?;
                let entity=self.field(this,"entity");
                if entity!=Value::Null && !self.field(item,"dirty").truth() {
                    let id=self.id(entity)?;
                    let key=self.text(self.field(item,"accessor"))?.split('.').next();
                    let live=match key {
                        Some("DATA_ITEM")=>self.server_mut()?.frame_item(id,None,false).map(MetadataValue::Item),
                        Some("DATA_SHARED_FLAGS_ID")=>self.server()?.entity_flags(id).map(MetadataValue::Byte),
                        _=>None,
                    };
                    if let Some(live)=live {
                        let value=self.initial_data(live)?;
                        self.put(item,"value",value)?;
                    }
                }
                if m.name=="get"{self.field(item,"value")}else{item}
            }
            (SYNC,"isDirty"|"getNonDefaultValues"|"packDirty")=>{
                let items=self.vm.heap.values(self.field(this,"itemsById"))?.to_vec();
                let mut values=Vec::new();
                for item in items{
                    let value=self.field(item,"value");
                    let dirty=self.field(item,"dirty").truth();
                    if m.name=="getNonDefaultValues"{
                        if self.equal(value,self.field(item,"initialValue")){continue;}
                    }else if !dirty {continue;}
                    else if m.name=="isDirty"{return Ok(Some(true.into()));}
                    else{self.put(item,"dirty",false.into())?;}
                    values.push(self.synced_value(self.field(item,"accessor"),value)?);
                }
                if m.name=="isDirty"{false.into()}else if values.is_empty(){Value::Null}else{self.list(values)?}
            }
            (ITEM,"getAccessor")=>self.field(this,"accessor"),
            (ITEM,"getValue")=>self.field(this,"value"),
            (ITEM,"isDirty")=>self.field(this,"dirty").truth().into(),
            (ITEM,"setDirty")=>{self.put(this,"dirty",first()?)?;Value::Null}
            (ITEM,"setValue")=>{self.put(this,"value",first()?)?;Value::Null}
            (ITEM,"isSetToDefault")=>self.equal(self.field(this,"value"),self.field(this,"initialValue")).into(),
            (ITEM,"value")=>self.synced_value(self.field(this,"accessor"),self.field(this,"value"))?,
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
