use calcite_nbt::{Compound,Tag};
use crate::api::potions::{EFFECT,REGISTRY};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use super::set_tag;

const CONTENTS:&str="minecraft:potion_contents";
const BASE:&str="org/bukkit/potion/PotionType";
const EFFECTS:&str="custom_effects";

fn effect_type(tag:&Tag)->Option<&str>{
    if let Tag::Compound(tag)=tag{tag.string("id")}else{None}
}

impl Execution<'_>{
    fn potion_effect_tag(&self,value:Value)->Result<Tag>{
        let effect=self.potion_data(value)?;
        let id=(self.vm.environment.registry)(REGISTRY).get(effect.id).ok_or_else(||Fault::invalid("unknown potion effect"))?;
        let mut tag=Compound::new();
        tag.insert("id".into(),Tag::String((*id).into()));
        tag.insert("duration".into(),Tag::Int(effect.duration));
        tag.insert("amplifier".into(),Tag::Int(effect.amplifier.clamp(0,255)));
        tag.insert("ambient".into(),Tag::Byte(i8::from(effect.ambient)));
        tag.insert("show_particles".into(),Tag::Byte(i8::from(effect.particles)));
        tag.insert("show_icon".into(),Tag::Byte(i8::from(effect.icon)));
        Ok(Tag::Compound(tag))
    }

    pub(super) fn potion_meta(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Option<Value>>{
        use Value::Null;
        let mut potion=data.compound(CONTENTS).cloned().unwrap_or_default();
        if let Some(key)=data.string(CONTENTS){potion.insert("potion".into(),Tag::String(key.into()));}
        let mut effects=potion.list(EFFECTS).unwrap_or_default().to_vec();
        let first=||arg(args,0);
        let result=match m.name{
            "hasBasePotionType"=>return Ok(Some(potion.contains_key("potion").into())),
            "getBasePotionType"=>{
                return Ok(Some(if let Some(name)=potion.string("potion"){self.registry_entry(BASE,name)?}else{Null}));
            }
            "setBasePotionType"=>{
                let ty=first()?;
                let tag=if ty==Null{None}else{Some(Tag::String(self.text(self.field(ty,"registryKey"))?.into()))};
                set_tag(&mut potion,"potion",tag);
                Null
            }
            "hasColor"=>return Ok(Some(potion.contains_key("custom_color").into())),
            "getColor"=>return Ok(Some(if let Some(color)=potion.int("custom_color"){self.color(color|!0xffffff)?}else{Null})),
            "setColor"=>{
                let tag=if first()?==Null{None}else{Some(Tag::Int(self.field(first()?,"value").int()?&0xffffff))};
                set_tag(&mut potion,"custom_color",tag);
                Null
            }
            "hasCustomPotionName"=>return Ok(Some(potion.contains_key("custom_name").into())),
            "getCustomPotionName"=>return Ok(Some(if let Some(name)=potion.string("custom_name"){self.string(name)?}else{Null})),
            "setCustomPotionName"=>{
                let tag=if first()?==Null{None}else{Some(Tag::String(self.text(first()?)?.into()))};
                set_tag(&mut potion,"custom_name",tag);
                Null
            }
            "computeEffectiveColor"|"getAllEffects"|"getCustomEffects"=>{
                let (color,all)=self.server()?.potion_contents(self.item_data(this)?);
                if m.name=="computeEffectiveColor"{return self.color(color).map(Some);}
                let start=if m.name=="getCustomEffects"{all.len().saturating_sub(effects.len())}else{0};
                let mut result=Vec::new();
                for e in all.into_iter().skip(start){
                    let value=self.new_object(EFFECT)?;
                    result.push(self.potion_fields(value,e)?);
                }
                return self.list(result).map(Some);
            }
            "hasCustomEffects"=>return Ok(Some((!effects.is_empty()).into())),
            "clearCustomEffects"=>{
                if effects.is_empty(){return Ok(Some(false.into()));}
                effects.clear();
                true.into()
            }
            "addCustomEffect"=>{
                let effect=self.potion_effect_tag(first()?)?;
                if let Some(slot)=effects.iter_mut().find(|e|effect_type(e)==effect_type(&effect)){
                    if !arg(args,1)?.truth()||*slot==effect{return Ok(Some(false.into()));}
                    *slot=effect;
                }else{effects.push(effect);}
                true.into()
            }
            "hasCustomEffect"|"removeCustomEffect"|"setMainEffect"=>{
                let id=self.potion_id(first()?)?;
                let name=(self.vm.environment.registry)(REGISTRY).get(id).copied();
                let Some(index)=effects.iter().position(|e|effect_type(e)==name)else{return Ok(Some(false.into()))};
                if m.name=="hasCustomEffect"{return Ok(Some(true.into()));}
                if m.name=="removeCustomEffect"{effects.remove(index);}
                else if index==0{return Ok(Some(false.into()));}else{effects.swap(0,index);}
                true.into()
            }
            _=>return Ok(None),
        };
        set_tag(&mut potion,EFFECTS,(!effects.is_empty()).then_some(Tag::List(effects)));
        set_tag(data,CONTENTS,(!potion.is_empty()).then_some(Tag::Compound(potion)));
        self.set_item_data(this,data)?;
        Ok(Some(result))
    }
}
