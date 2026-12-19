use crate::java::arg;
use super::{model,flags,modifiers,potion,enchants,tool,trim,consumable,cooldown,banner};
use crate::api::profiles;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{Item,Message,message_tag};
use calcite_items::{Patch,Stored,component_id,decode_component,encode_component};
use calcite_nbt::Tag;

pub(in crate::api) const TYPES:&str="io/papermc/paper/datacomponent/DataComponentTypes";
pub(in crate::api) const TYPE:&str="io/papermc/paper/datacomponent/DataComponentType";
const VALUED:&str="io/papermc/paper/datacomponent/DataComponentType$Valued";
const FLAG:&str="io/papermc/paper/datacomponent/DataComponentType$NonValued";
pub(super) const LORE:&str="io/papermc/paper/datacomponent/item/ItemLore";
pub(super) const LORE_BUILDER:&str="io/papermc/paper/datacomponent/item/ItemLore$Builder";
const DATA_BUILDER:&str="io/papermc/paper/datacomponent/DataComponentBuilder";
const REGISTRY:&str="minecraft:data_component_type";

pub(in crate::api) fn subtype(class:&str)->bool{matches!(class,VALUED|FLAG)}

pub(super) fn native(class:&str)->bool{
    matches!(class,TYPE|TYPES|LORE|LORE_BUILDER|modifiers::ATTRIBUTES|modifiers::BUILDER|enchants::VALUE|enchants::BUILDER|tool::VALUE|tool::BUILDER|tool::RULE|trim::VALUE|trim::BUILDER|consumable::VALUE|consumable::BUILDER|consumable::EFFECT|cooldown::VALUE|cooldown::BUILDER|potion::CONTENTS_VALUE|potion::CONTENTS_BUILDER
        |profiles::RESOLVABLE|profiles::RESOLVABLE_BUILDER|banner::LAYERS|banner::LAYERS_BUILDER)||subtype(class)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    target==TYPE&&subtype(class)
        ||target==DATA_BUILDER&&matches!(class,modifiers::BUILDER|enchants::BUILDER|tool::BUILDER|trim::BUILDER|consumable::BUILDER|cooldown::BUILDER|LORE_BUILDER|potion::CONTENTS_BUILDER|profiles::RESOLVABLE_BUILDER|banner::LAYERS_BUILDER)
}

pub(in crate::api) fn class_for(key:&str)->&'static str{
    match key {
        "minecraft:glider"|"minecraft:intangible_projectile"|"minecraft:unbreakable"|"minecraft:waxed"=>FLAG,
        _=>VALUED,
    }
}

fn illegal(reason:impl Into<String>)->Fault{Fault::new("java/lang/IllegalArgumentException",reason)}

impl Execution<'_>{
    pub(super) fn item_lore(&mut self,lines:Value)->Result<Value>{
        let values=self.iterable_items(lines)?;
        if values.len()>256||values.contains(&Value::Null){return Err(illegal("invalid item lore"));}
        let lines=self.list(values)?;
        let lore=self.new_object(LORE)?;
        self.put(lore,"lines",lines)?;
        Ok(lore)
    }

    pub(super) fn lore_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        Ok(Some(match (class,m.name){
            (LORE,"lore") if args.len()==1=>self.item_lore(args[0])?,
            (LORE,"lore")=>{
                let lines=self.list(Vec::new())?;
                let builder=self.new_object(LORE_BUILDER)?;
                self.put(builder,"lines",lines)?;
                builder
            }
            (LORE,"lines")=>self.copy_object(self.field(this,"lines"),"java/util/ArrayList")?,
            (LORE_BUILDER,"lines")=>{
                let lines=self.iterable_items(arg(args,0)?)?;
                let lines=self.list(lines)?;
                self.put(this,"lines",lines)?;
                this
            }
            (LORE_BUILDER,"addLine"|"addLines")=>{
                let added=if m.name=="addLine"{vec![arg(args,0)?]}else{self.iterable_items(arg(args,0)?)?};
                let lines=self.field(this,"lines");
                for line in added{self.vm.heap.append_element(lines,line)?;}
                this
            }
            (LORE_BUILDER,"build")=>self.item_lore(self.field(this,"lines"))?,
            _=>return Ok(None),
        }))
    }

    pub(super) fn lore_tags(&mut self,lines:Value)->Result<Vec<Tag>>{
        let mut tags=Vec::new();
        if lines!=Value::Null{
            for item in self.iterable_items(lines)?{
                let message=if item==Value::Null{Message::default()}else{self.message(item)?};
                tags.push(message_tag(&message));
            }
        }
        Ok(tags)
    }

    fn read_component(&mut self,id:u16,value:&calcite_items::Value)->Result<Value>{
        let key=calcite_items::component_name(id);
        let tag=encode_component(id,value);
        let text=||match &tag{Tag::String(s)=>Ok(s.as_str()),_=>Err(illegal(key))};
        Ok(match key{
            modifiers::KEY=>self.modifier_component_value(&tag)?,
            key if enchants::component(key)=>self.enchantments_value(&tag)?,
            tool::KEY=>self.tool_value(&tag)?,
            trim::KEY=>self.trim_component_value(&tag)?,
            consumable::KEY=>self.consumable_value(&tag)?,
            cooldown::KEY=>self.use_cooldown_value(&tag)?,
            banner::PATTERNS=>self.pattern_layers_value(&tag)?,
            "minecraft:lore"=>{
                let Tag::List(lines)=tag else{return Err(illegal(key));};
                let values=lines.iter().map(|line|self.component(Message::from_tag(line))).collect::<Result<Vec<_>>>()?;
                let list=self.list(values)?;
                self.item_lore(list)?
            }
            flags::TOOLTIP=>self.display_value(flags::DISPLAY,match &tag{Tag::Compound(v)=>v,_=>return Err(illegal(key))})?,
            potion::CONTENTS=>self.potion_contents_value(&tag)?,
            profiles::PROFILE_COMPONENT=>self.resolvable_profile_value(&tag)?,
            model::KEY=>self.model_value(model::MODEL,match &tag{Tag::Compound(v)=>Some(v),_=>return Err(illegal(key))})?,
            "minecraft:custom_name"|"minecraft:item_name"=>self.component(Message::from_tag(&tag))?,
            "minecraft:item_model"|"minecraft:tooltip_style"|"minecraft:note_block_sound"=>self.key(text()?)?,
            "minecraft:rarity"=>self.enum_value("org/bukkit/inventory/ItemRarity",&text()?.to_ascii_uppercase())?,
            "minecraft:break_sound"=>self.registry_entry("org/bukkit/Sound",text()?)?,
            _=>match value {
                calcite_items::Value::Bool(n)=>self.boxed("java/lang/Boolean",(*n).into())?,
                calcite_items::Value::Int(n)=>self.boxed("java/lang/Integer",Value::Int(*n))?,
                calcite_items::Value::Float(n)=>self.boxed("java/lang/Float",Value::Float(*n))?,
                _=>return Err(Fault::new("java/lang/UnsupportedOperationException",format!("no value adapter for {key}"))),
            }
        })
    }

    pub(in crate::api) fn write_component(&mut self,id:u16,object:Value)->Result<calcite_items::Value>{
        let key=calcite_items::component_name(id);
        let tag=match key{
            modifiers::KEY=>self.modifier_component_tag(object)?,
            key if enchants::component(key)=>self.enchantments_tag(object)?,
            tool::KEY=>self.tool_tag(object)?,
            trim::KEY=>self.trim_component_tag(object)?,
            consumable::KEY=>self.consumable_tag(object)?,
            cooldown::KEY=>self.use_cooldown_tag(object)?,
            banner::PATTERNS=>self.pattern_layers_tag(object)?,
            "minecraft:lore"=>Tag::List(self.lore_tags(self.field(object,"lines"))?),
            flags::TOOLTIP=>self.display_data(object)?,
            potion::CONTENTS=>self.potion_contents_tag(object)?,
            profiles::PROFILE_COMPONENT=>self.profile_tag(object)?,
            model::KEY=>Tag::Compound(self.model_data(object)?),
            "minecraft:custom_name"|"minecraft:item_name"=>message_tag(&self.message(object)?),
            "minecraft:item_model"|"minecraft:tooltip_style"|"minecraft:note_block_sound"=>Tag::String(self.text(object)?.into()),
            "minecraft:rarity"=>Tag::String(self.text(object)?.to_ascii_lowercase()),
            "minecraft:break_sound"=>Tag::String(self.text(self.field(object,"registryKey"))?.into()),
            _ if class_for(key)==FLAG=>Tag::Compound(Default::default()),
            _=>match self.field(object,"value"){
                Value::Int(n) if self.vm.heap.class(object)?=="java/lang/Boolean"=>Tag::Byte(i8::from(n!=0)),
                Value::Int(n)=>Tag::Int(n),
                Value::Float(n)=>Tag::Float(n),
                _=>return Err(illegal(format!("invalid value for {key}")))
            }
        };
        decode_component(&Stored,id,&tag).into_result().map_err(|_|illegal(format!("invalid value for {key}")))
    }

    pub(super) fn stack_components(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        use Value::Null;
        let fallback=if m.name=="getDataOrDefault"{arg(args,1)?}else{Null};
        let Some(mut stack)=self.item_data(this)?.stack()else{
            return match m.name {
                "getDataTypes"=>self.set(Vec::new()),
                "hasData"|"isDataOverridden"=>Ok(false.into()),
                "getData"|"getDataOrDefault"=>Ok(fallback),
                _=>Err(illegal("cannot edit components of an empty stack")),
            };
        };
        if m.name=="getDataTypes"{
            let mut values=Vec::new();
            for &key in (self.vm.environment.registry)(REGISTRY){
                if let Some(id)=component_id(key)&&stack.component_by_id(id).is_some(){
                    values.push(self.registry_entry(TYPE,key)?);
                }
            }
            return self.set(values);
        }
        if m.name=="copyDataFrom"{
            let source=self.item_data(arg(args,0)?)?.stack().ok_or_else(||illegal("empty source"))?;
            let filter=arg(args,1)?;
            let mut patch=Patch::default();
            for (id,entry) in source.patch.0{
                let ty=self.registry_entry(TYPE,calcite_items::component_name(id))?;
                if self.virtual_call(filter,"test","(Ljava/lang/Object;)Z",&[ty])?.truth(){
                    patch.0.push((id,entry));
                }
            }
            stack.apply_components(&patch);
        }else{
            let ty=arg(args,0)?;
            let id=component_id(self.text(self.field(ty,"registryKey"))?).ok_or_else(||illegal("unknown component type"))?;
            let value=stack.component_by_id(id);
            match m.name{
                "getData"|"getDataOrDefault"=>return value.map_or(Ok(fallback),|v|self.read_component(id,v)),
                "hasData"=>return Ok(value.is_some().into()),
                "isDataOverridden"=>return Ok(stack.patch.0.iter().any(|p|p.0==id).into()),
                "resetData"=>stack.patch.0.retain(|p|p.0!=id),
                "unsetData"=>stack.apply_components(&Patch(vec![(id,None)])),
                "setData"=>{
                    let data=self.write_component(id,args.get(1).copied().unwrap_or(Null))?;
                    stack.apply_components(&Patch(vec![(id,Some(data))]));
                }
                _=>return Err(Fault::missing(&m))
            }
        }
        stack.validate_strict().map_err(illegal)?;
        self.replace_item(this,Item::from_stack(&stack).ok_or_else(||illegal("invalid component data"))?)?;
        Ok(Null)
    }
}
