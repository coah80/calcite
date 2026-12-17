use calcite_java_core::uuid;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::AttributeModifier;

pub(in crate::api) const OPERATION:&str="org/bukkit/attribute/AttributeModifier$Operation";
pub(in crate::api) const NATIVE_OPERATION:&str="net/minecraft/world/entity/ai/attributes/AttributeModifier$Operation";
pub(in crate::api) const GROUP:&str="org/bukkit/inventory/EquipmentSlotGroup";
const SLOT:&str="org/bukkit/inventory/EquipmentSlot";
const MODIFIER:&str="org/bukkit/attribute/AttributeModifier";
const NATIVE:&str="net/minecraft/world/entity/ai/attributes/AttributeModifier";
const GROUPS:&[&str]=&["ANY","MAINHAND","OFFHAND","HAND","FEET","LEGS","CHEST","HEAD","ARMOR","BODY","SADDLE"];

pub(super) fn native(class:&str)->bool{matches!(class,MODIFIER|NATIVE|GROUP)}

pub(in crate::api) fn group_matches(group:&str,slot:&str)->bool{
    match group{
        "ANY"=>true,
        "HAND"=>matches!(slot,"HAND"|"OFF_HAND"),
        "ARMOR"=>matches!(slot,"FEET"|"LEGS"|"CHEST"|"HEAD"|"BODY"),
        _=>slot_name(group)==Some(slot),
    }
}

fn slot_name(group:&str)->Option<&str>{
    match group{
        "ANY"|"HAND"|"ARMOR"=>None,
        "MAINHAND"=>Some("HAND"),
        "OFFHAND"=>Some("OFF_HAND"),
        _=>Some(group),
    }
}

fn uuid_key(id:u128)->String{format!("minecraft:{}",uuid::uuid_to_string(id))}

impl Execution<'_>{
    pub(in crate::api) fn slot_group(&mut self,name:&str)->Result<Value>{
        if !GROUPS.contains(&name){return Err(Fault::new("java/lang/NoSuchFieldError",name));}
        self.named(GROUP,name)
    }

    pub(in crate::api) fn modifier_key(&self,value:Value)->Result<String>{
        let class=self.vm.heap.class(value)?;
        if class=="java/util/UUID"{return Ok(uuid_key(self.id(value)?));}
        let key=if matches!(class,MODIFIER|NATIVE){self.field(value,"key")}else{value};
        Ok(self.text(key)?.to_owned())
    }

    pub(in crate::api) fn read_modifier(&self,value:Value,permanent:bool)->Result<AttributeModifier>{
        let amount=self.field(value,"amount").double()?;
        let operation=self.field(self.field(value,"operation"),"ordinal").int()?;
        let id=self.modifier_key(value)?;
        if !amount.is_finite()||!(0..=2).contains(&operation)||id.len()>32767{
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid attribute modifier"));
        }
        Ok(AttributeModifier{id,amount,operation:operation as u8,permanent})
    }

    pub(in crate::api) fn modifier_value(&mut self,modifier:&AttributeModifier,native:bool)->Result<Value>{
        let object=self.new_object(if native{NATIVE}else{MODIFIER})?;
        let key=self.key_class(&modifier.id,if native{super::super::keys::IDENTIFIER}else{super::super::keys::KEY})?;
        let class=if native{NATIVE_OPERATION}else{OPERATION};
        let label=super::super::enums::variants(class).and_then(|v|v.get(modifier.operation as usize)).ok_or_else(||Fault::invalid("invalid operation"))?;
        let operation=self.enum_value(class,label)?;
        self.put(object,"key",key)?;
        self.put(object,"amount",Value::Double(modifier.amount))?;
        self.put(object,"operation",operation)?;
        self.put(object,"permanent",modifier.permanent.into())?;
        Ok(object)
    }

    pub(in crate::api) fn modifier_group(&mut self,value:Value)->Result<Value>{
        let group=self.field(value,"group");
        if group==Value::Null{self.slot_group("ANY")}else{Ok(group)}
    }

    pub(super) fn modifier_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (GROUP,"getByName")=>{
                let name=self.text(first()?)?.to_ascii_uppercase();
                if GROUPS.contains(&name.as_str()){self.slot_group(&name)?}else{Value::Null}
            }
            (GROUP,"toString")=>self.string(self.text(this)?.to_ascii_lowercase())?,
            (GROUP,"test")=>group_matches(self.text(this)?,self.text(first()?)?).into(),
            (GROUP,"getExample")=>{
                let name=self.text(this)?;
                let slot=slot_name(name).unwrap_or(if name=="ARMOR"{"CHEST"}else{"HAND"}).to_owned();
                self.enum_value(SLOT,&slot)?
            }
            (MODIFIER|NATIVE,"<init>")=>{
                let (key,index)=match self.vm.heap.class(first()?)?{
                    "java/util/UUID"=>(self.key(&uuid_key(self.id(first()?)?))?,2),
                    "java/lang/String"=>(self.key(&uuid_key(uuid::random_uuid().map_err(|e|Fault::invalid(e.to_string()))?))?,1),
                    _=>(first()?,1)
                };
                self.put(this,"key",key)?;
                self.put(this,"amount",arg(args,index)?)?;
                self.put(this,"operation",arg(args,index+1)?)?;
                if let Some(&group)=args.get(index+2)&&group!=Value::Null{
                    let group=if self.vm.heap.class(group)?==SLOT{
                        let name=match self.text(group)?{"HAND"=>"MAINHAND","OFF_HAND"=>"OFFHAND",v=>v}.to_owned();
                        self.slot_group(&name)?
                    }else{group};
                    self.put(this,"group",group)?;
                }
                self.read_modifier(this,false)?;
                Value::Null
            }
            (MODIFIER|NATIVE,"getOperation"|"operation")=>self.field(this,"operation"),
            (MODIFIER|NATIVE,"getKey"|"key"|"id")=>self.field(this,"key"),
            (MODIFIER|NATIVE,"getAmount"|"amount")=>self.field(this,"amount"),
            (MODIFIER,"getName")=>{
                let key=self.modifier_key(this)?;
                self.string(key.split_once(':').map_or(key.as_str(),|(_,name)|name))?
            }
            (MODIFIER,"getUniqueId")=>{
                let key=self.modifier_key(this)?;
                let id=key.strip_prefix("minecraft:").and_then(uuid::uuid_from_string).unwrap_or_else(||uuid::name_uuid_from_bytes(key.as_bytes()));
                self.uuid(id)?
            }
            (MODIFIER,"getSlotGroup")=>self.modifier_group(this)?,
            (MODIFIER,"getSlot")=>{
                let group=self.modifier_group(this)?;
                match slot_name(self.text(group)?).map(str::to_owned){
                    Some(slot)=>self.enum_value(SLOT,&slot)?,
                    None=>Value::Null
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
