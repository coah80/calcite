use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{Attribute,AttributeModifier,AttributeUpdate,EntityPacket};
use super::registry::game::HOLDER;
use super::packets::entity::LIVING;

mod modifiers;
pub(super) use modifiers::{group_matches,GROUP, OPERATION, NATIVE_OPERATION};

const BUKKIT:&str="org/bukkit/attribute/AttributeInstance";
const ATTRIBUTABLE:&str="org/bukkit/attribute/Attributable";
const INSTANCE:&str="net/minecraft/world/entity/ai/attributes/AttributeInstance";
const MAP:&str="net/minecraft/world/entity/ai/attributes/AttributeMap";
const ATTRIBUTE:&str="net/minecraft/world/entity/ai/attributes/Attribute";

pub(super) fn native(class:&str)->bool{
    matches!(class,ATTRIBUTABLE|BUKKIT|INSTANCE|MAP|ATTRIBUTE)||modifiers::native(class)
}

impl Execution<'_>{
    pub(super) fn attribute_holder(&mut self,key:&str)->Result<Value>{
        let value=self.named(ATTRIBUTE,key)?;
        self.named_holder("minecraft:attribute",key,value)
    }

    fn attribute_index(&self,attribute:Value)->Result<usize>{
        let key=self.field(attribute,"registryKey");
        let key=if key==Value::Null{self.field(attribute,"value")}else{key};
        let key=if key==Value::Null{attribute}else{key};
        calcite_data::attribute_id(self.text(key)?).ok_or_else(||Fault::invalid("unknown attribute"))
    }

    fn entity_attribute(&mut self,entity:Value,attribute:Value,native:bool)->Result<Value>{
        let id=self.attribute_index(attribute)?;
        let detached=self.field(entity,"networkId")!=Value::Null;
        let base=if detached{
            let kind=self.field(entity,"entityType");
            let name=if kind==Value::Null{"minecraft:player"}else{self.text(kind)?};
            calcite_data::entity_type_id(name).and_then(|kind|calcite_data::attribute_supplier(kind)[id])
        }else{
            self.server()?.attribute(self.id(entity)?,id).map(|v|v.base)
        };
        let Some(base)=base else{return Ok(Value::Null)};
        let key=if native{"attributes"}else{"attributeWrappers"};
        let mut instances=self.field(entity,key);
        if instances==Value::Null{
            instances=self.list(Vec::new())?;
            self.put(entity,key,instances)?;
        }
        if let Some(&instance)=self.vm.heap.values(instances)?.iter().find(|&&i|self.field(i,"attributeId")==Value::Int(id as i32)){
            return Ok(instance);
        }
        let instance=self.new_object(if native{INSTANCE}else{BUKKIT})?;
        self.put(instance,"attribute",attribute)?;
        self.put(instance,"attributeId",Value::Int(id as i32))?;
        self.put(instance,"source",entity)?;
        if detached{
            self.put(instance,"base",Value::Double(base))?;
            self.put(instance,"default",Value::Double(base))?;
        }
        self.add_element(instances,instance,false)?;
        Ok(instance)
    }

    fn attached_source(&self,instance:Value)->Result<Option<u128>>{
        let source=self.field(instance,"source");
        if source==Value::Null||self.field(source,"networkId")!=Value::Null{return Ok(None);}
        self.id(source).map(Some)
    }

    pub(in crate::api) fn attribute_state(&self,instance:Value)->Result<Attribute>{
        let id=self.attribute_index(self.field(instance,"attribute"))?;
        if let Some(uuid)=self.attached_source(instance)?{
            return self.server()?.attribute(uuid,id).ok_or_else(||Fault::new("java/lang/IllegalStateException","entity has no attribute"));
        }
        let definition=&calcite_data::attributes()[id];
        let default=self.field(instance,"default").double().unwrap_or(definition.default);
        let base=self.field(instance,"base").double().unwrap_or(default);
        let mut modifiers=Vec::new();
        if let Ok(values)=self.vm.heap.values(self.field(instance,"modifiers")){
            for &value in values.iter(){
                modifiers.push(self.read_modifier(value,self.field(value,"permanent").truth())?);
            }
        }
        let value=definition.apply(base,|op|modifiers.iter().filter(move |m|m.operation==op).map(|m|m.amount));
        Ok(Attribute{id,default,base,value,modifiers})
    }

    fn change_attribute(&mut self,instance:Value,update:AttributeUpdate)->Result<bool>{
        let state=self.attribute_state(instance)?;
        match &update{
            AttributeUpdate::Base(base) if !base.is_finite()=>return Err(Fault::new("java/lang/IllegalArgumentException","attribute value must be finite")),
            AttributeUpdate::Base(base) if *base==state.base=>return Ok(false),
            AttributeUpdate::Add(modifier) if state.modifiers.iter().any(|m|m.id==modifier.id)=>return Err(Fault::new("java/lang/IllegalArgumentException","modifier already applied")),
            AttributeUpdate::Add(_) if state.modifiers.len()>=1024=>return Err(Fault::invalid("too many attribute modifiers")),
            AttributeUpdate::Remove(key) if !state.modifiers.iter().any(|m|m.id==*key)=>return Ok(false),
            _=>{}
        }
        if let Some(uuid)=self.attached_source(instance)?{
            return Ok(self.server_mut()?.change_attribute(uuid,state.id,update));
        }
        let mut modifiers=state.modifiers;
        match update{
            AttributeUpdate::Base(value)=>self.put(instance,"base",Value::Double(value))?,
            AttributeUpdate::Add(modifier)=>modifiers.push(modifier),
            AttributeUpdate::Remove(key)=>modifiers.retain(|m|m.id!=key),
        }
        if !modifiers.is_empty()||self.field(instance,"modifiers")!=Value::Null{
            let list=self.modifier_list(&modifiers,true)?;
            self.put(instance,"modifiers",list)?;
        }
        let callback=self.field(instance,"consumer");
        if callback!=Value::Null{
            self.virtual_call(callback,"accept","(Ljava/lang/Object;)V",&[instance])?;
        }
        Ok(true)
    }

    fn attribute_instances(&mut self,entity:Value,syncable:bool)->Result<Value>{
        let mut entries=Vec::new();
        for definition in calcite_data::attributes(){
            if syncable&&!definition.syncable{continue;}
            let holder=self.attribute_holder(definition.name)?;
            let value=self.entity_attribute(entity,holder,true)?;
            if value!=Value::Null{entries.push(value);}
        }
        self.list(entries)
    }

    pub(super) fn attribute_packet(&mut self,id:i32,values:Value)->Result<EntityPacket>{
        let instances=self.iterable_items(values)?;
        if instances.len()>1024{return Err(Fault::invalid("too many attributes"));}
        let mut entries=Vec::with_capacity(instances.len());
        let mut count=0;
        for instance in instances{
            let state=self.attribute_state(instance)?;
            count+=state.modifiers.len();
            if count>8192{return Err(Fault::invalid("too many modifiers in packet"));}
            entries.push(state);
        }
        Ok(EntityPacket::Attributes(id,entries))
    }

    fn modifier_list(&mut self,modifiers:&[AttributeModifier],native:bool)->Result<Value>{
        let values=modifiers.iter().map(|entry|self.modifier_value(entry,native)).collect::<Result<Vec<_>>>()?;
        self.set(values)
    }

    pub(super) fn attribute_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Double, Null};
        if modifiers::native(m.class){return self.modifier_api(m,this,args);}
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (MAP,"getSyncableAttributes"|"getAllAttributes")=>self.attribute_instances(self.field(this,"entity"),m.name=="getSyncableAttributes")?,
            (MAP,"getInstance"|"hasAttribute"|"getValue"|"getBaseValue")=>{
                let instance=self.entity_attribute(self.field(this,"entity"),first()?,true)?;
                match m.name{
                    "getInstance"=>instance,
                    "hasAttribute"=>(instance!=Null).into(),
                    "getValue"=>Double(self.attribute_state(instance)?.value),
                    _=>Double(self.attribute_state(instance)?.base),
                }
            }
            (ATTRIBUTE,"getDefaultValue"|"isClientSyncable"|"sanitizeValue")=>{
                let definition=&calcite_data::attributes()[self.attribute_index(this)?];
                match m.name{
                    "getDefaultValue"=>Double(definition.default),
                    "isClientSyncable"=>definition.syncable.into(),
                    _=>Double(definition.sanitize(first()?.double()?)),
                }
            }
            (INSTANCE,"<init>")=>{
                let id=self.attribute_index(first()?)?;
                self.put(this,"attribute",first()?)?;
                self.put(this,"base",Double(calcite_data::attributes()[id].default))?;
                self.put(this,"consumer",arg(args,1)?)?;
                Null
            }
            (INSTANCE|BUKKIT,"getAttribute")=>self.field(this,"attribute"),
            (INSTANCE|BUKKIT,"getBaseValue"|"getDefaultValue"|"getValue")=>{
                let state=self.attribute_state(this)?;
                Double(match m.name{"getBaseValue"=>state.base,"getDefaultValue"=>state.default,_=>state.value})
            }
            (INSTANCE|BUKKIT,"setBaseValue")=>{
                self.change_attribute(this,AttributeUpdate::Base(first()?.double()?))?;
                Null
            }
            (INSTANCE|BUKKIT,"getModifiers")=>{
                let state=self.attribute_state(this)?;
                self.modifier_list(&state.modifiers,m.class==INSTANCE)?
            }
            (INSTANCE|BUKKIT,"addModifier"|"addTransientModifier"|"addPermanentModifier"|"addOrUpdateTransientModifier")=>{
                let modifier=self.read_modifier(first()?,matches!(m.name,"addModifier"|"addPermanentModifier"))?;
                if m.name=="addOrUpdateTransientModifier"{self.change_attribute(this,AttributeUpdate::Remove(modifier.id.clone()))?;}
                self.change_attribute(this,AttributeUpdate::Add(modifier))?;
                Null
            }
            (INSTANCE|BUKKIT,"getModifier"|"hasModifier"|"removeModifier")=>{
                let key=self.modifier_key(first()?)?;
                if m.name=="removeModifier"{
                    let changed=self.change_attribute(this,AttributeUpdate::Remove(key))?;
                    if m.descriptor.ends_with(")Z"){changed.into()}else{Null}
                }else{
                    let state=self.attribute_state(this)?;
                    let entry=state.modifiers.iter().find(|entry|entry.id==key);
                    if m.name=="hasModifier"{entry.is_some().into()}
                    else if let Some(entry)=entry{self.modifier_value(entry,m.class==INSTANCE)?}else{Null}
                }
            }
            (_,"getAttributes") if self.is_instance(this,LIVING)?=>{
                let mut map=self.field(this,"attributeMap");
                if map==Null{
                    map=self.new_object(MAP)?;
                    self.put(map,"entity",this)?;
                    self.put(this,"attributeMap",map)?;
                }
                map
            }
            (_,"getAttribute"|"getAttributeValue"|"getAttributeBaseValue") if !args.is_empty()&&
                (m.class==ATTRIBUTABLE||self.is_entity_class(m.class)||self.is_instance(this,LIVING)?)=>{
                let native=self.is_instance(first()?,HOLDER)?;
                let instance=self.entity_attribute(this,first()?,native)?;
                match m.name{
                    "getAttribute"=>instance,
                    "getAttributeValue"=>Double(self.attribute_state(instance)?.value),
                    _=>Double(self.attribute_state(instance)?.base)
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
