use super::{PLAYER,inventory::material_id};
use crate::{PlayerUpdate,PotionEffect,java::arg,vm::{Execution,Fault,Member,Result,Value}};

pub(super) const TYPE:&str="org/bukkit/potion/PotionEffectType";
pub(super) const EFFECT:&str="org/bukkit/potion/PotionEffect";
pub(super) const MOB_EFFECT:&str="net/minecraft/world/effect/MobEffect";
pub(super) const EFFECTS:&str="net/minecraft/world/effect/MobEffects";
pub(super) const INSTANCE:&str="net/minecraft/world/effect/MobEffectInstance";
pub(super) const REGISTRY:&str="minecraft:mob_effect";
pub(super) const POTION:&str="org/bukkit/potion/PotionType";
pub(super) const BREWER:&str="org/bukkit/potion/PotionBrewer";
const POTIONS:&str="minecraft:potion";

fn effect_category(key:&str)->Option<&'static str>{
    static CATEGORIES:std::sync::OnceLock<std::collections::HashMap<String,String>>=std::sync::OnceLock::new();
    let categories=CATEGORIES.get_or_init(||super::statics::paired_statics(EFFECTS,"net/minecraft/world/effect/MobEffectIds","net/minecraft/world/effect/MobEffectCategory"));
    categories.get(&key.strip_prefix("minecraft:")?.to_ascii_uppercase()).map(String::as_str)
}

pub(super) fn legacy(name:&str)->&str{
    match name{
        "SLOW"=>"SLOWNESS","FAST_DIGGING"=>"HASTE","SLOW_DIGGING"=>"MINING_FATIGUE",
        "INCREASE_DAMAGE"=>"STRENGTH","HEAL"=>"INSTANT_HEALTH","HARM"=>"INSTANT_DAMAGE",
        "JUMP"=>"JUMP_BOOST","CONFUSION"=>"NAUSEA","DAMAGE_RESISTANCE"=>"RESISTANCE",
        _=>name,
    }
}

impl Execution<'_>{
    pub(super) fn potion_id(&self,ty:Value)->Result<usize>{
        let held=self.field(ty,"value");
        if held!=Value::Null&&self.vm.heap.class(held).ok()==Some(MOB_EFFECT){
            return (self.vm.environment.entry_id)(REGISTRY,self.text(held)?).map(|n|n as usize).ok_or_else(||Fault::invalid("unknown effect"));
        }
        let name=self.text(ty)?;
        (self.vm.environment.entry_id)(REGISTRY,&material_id(legacy(name))).map(|n|n as usize)
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException",format!("Unknown effect {name}")))
    }

    pub(super) fn potion_fields(&mut self,value:Value,e:PotionEffect)->Result<Value>{
        let name=(self.vm.environment.registry)(REGISTRY).get(e.id).ok_or_else(||Fault::invalid("invalid effect id"))?;
        let ty=if self.vm.heap.class(value)?==INSTANCE{self.effect_holder(name)?}else{self.registry_entry(TYPE,name)?};
        self.put(value,"effect",ty)?;
        self.put(value,"duration",Value::Int(e.duration))?;
        self.put(value,"amplifier",Value::Int(e.amplifier))?;
        self.put(value,"ambient",e.ambient.into())?;
        self.put(value,"particles",e.particles.into())?;
        self.put(value,"icon",e.icon.into())?;
        Ok(value)
    }

    pub(super) fn potion_data(&self,value:Value)->Result<PotionEffect>{
        Ok(PotionEffect{
            id:self.potion_id(self.field(value,"effect"))?,
            duration:self.field(value,"duration").int()?,
            amplifier:self.field(value,"amplifier").int()?,
            ambient:self.field(value,"ambient").truth(),
            particles:self.field(value,"particles").truth(),
            icon:self.field(value,"icon").truth(),
        })
    }

    pub(super) fn effect_holder(&mut self,key:&str)->Result<Value>{
        let effect=self.named(MOB_EFFECT,key)?;
        self.named_holder(REGISTRY,key,effect)
    }

    pub(super) fn potions(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        let native_player=class==super::inventory::NMS_PLAYER;
        let class=if !native_player&&matches!(m.name,"hasPotionEffect"|"getPotionEffect"|"getActivePotionEffects")&&self.is_entity_class(class){PLAYER}else{class};
        let first=||arg(args,0);
        let result=match(class,m.name){
            (POTION,"getByEffect")=>{
                let wanted=if first()?==Value::Null{None}else{Some(self.potion_id(first()?)?)};
                let potions=(self.vm.environment.registry)(POTIONS);
                let found=potions.iter().enumerate()
                    .find(|(index,_)|calcite_data::potion_effects(*index as u32).first().map(|effect|effect.effect)==wanted)
                    .map(|(_,key)|*key);
                match found{Some(key)=>self.registry_entry(POTION,key)?,None=>Value::Null}
            }
            (POTION,"getEffectType"|"getPotionEffects"|"isInstant")=>{
                let key=self.text(self.field(this,"registryKey"))?.to_owned();
                let index=(self.vm.environment.entry_id)(POTIONS,&key).ok_or_else(||Fault::invalid("unknown potion"))?;
                let effects=calcite_data::potion_effects(index);
                let mob_effects=(self.vm.environment.registry)(REGISTRY);
                match m.name{
                    "getEffectType"=>match effects.first().and_then(|effect|mob_effects.get(effect.effect)){
                        Some(id)=>self.registry_entry(TYPE,id)?,
                        None=>Value::Null,
                    },
                    "isInstant"=>effects.first().and_then(|effect|calcite_data::mob_effects().get(effect.effect)).is_some_and(|effect|effect.instantaneous).into(),
                    _=>{
                        let mut values=Vec::with_capacity(effects.len());
                        for effect in effects{
                            let value=self.new_object(EFFECT)?;
                            values.push(self.potion_fields(value,PotionEffect{
                                id:effect.effect,duration:effect.duration,amplifier:effect.amplifier,
                                ambient:effect.ambient,particles:effect.visible,icon:effect.show_icon,
                            })?);
                        }
                        self.list(values)?
                    }
                }
            }
            (TYPE,"getEffectCategory"|"getCategory")=>{
                let category=effect_category(&material_id(self.text(this)?)).ok_or_else(||Fault::missing(&m))?;
                let class=if m.name=="getCategory"{"org/bukkit/potion/PotionEffectTypeCategory"}else{"org/bukkit/potion/PotionEffectType$Category"};
                self.enum_value(class,category)?
            }
            (TYPE,"getName")=>self.string(self.text(this)?.to_owned())?,
            (TYPE,"getId")=>Value::Int(self.potion_id(this)? as i32+1),
            (TYPE,"getById")=>{
                let index=first()?.int()?-1;
                let effects=(self.vm.environment.registry)(REGISTRY);
                match usize::try_from(index).ok().and_then(|index|effects.get(index)){
                    Some(key)=>self.registry_entry(TYPE,key)?,
                    None=>Value::Null,
                }
            }
            (_,"getPotionBrewer")=>self.named(BREWER,"server")?,
            (BREWER,"createEffect")=>return self.potions(Member::new(TYPE,"createEffect",m.descriptor),first()?,&args[1..]),
            (BREWER,"getEffects")=>return self.potions(Member::new(POTION,"getPotionEffects","()Ljava/util/Collection;"),first()?,&[]),
            (TYPE,"getColor")=>{
                let rgb=calcite_data::mob_effects().get(self.potion_id(this)?).map(|effect|effect.plain_color&0xffffff).ok_or_else(||Fault::missing(&m))?;
                self.color(rgb)?
            }
            (TYPE,"isInstant")=>calcite_data::mob_effects().get(self.potion_id(this)?).is_some_and(|effect|effect.instantaneous).into(),
            (TYPE,"getByName")=>{
                let key=material_id(legacy(&self.text(first()?)?.to_ascii_uppercase()));
                if (self.vm.environment.entry_id)(REGISTRY,&key).is_some(){self.registry_entry(TYPE,&key)?}else{Value::Null}
            }
            (TYPE,"createEffect")|(EFFECT|INSTANCE,"<init>")=>{
                let construct=class!=TYPE;
                let args=if construct{args.get(1..).ok_or_else(Fault::null)?}else{args};
                let id=self.potion_id(if construct{first()?}else{this})?;
                let particles=args.get(3).is_none_or(|v|v.truth());
                let data=PotionEffect{id,duration:args.first().copied().unwrap_or(Value::Int(0)).int()?,amplifier:args.get(1).copied().unwrap_or(Value::Int(0)).int()?,
                    ambient:args.get(2).map_or(class!=INSTANCE,|v|v.truth()),particles,icon:args.get(4).map_or(particles,|v|v.truth())};
                let value=if construct{this}else{self.new_object(EFFECT)?};
                self.potion_fields(value,data)?;
                if construct{Value::Null}else{value}
            }
            (EFFECT,"getType")|(INSTANCE,"getEffect")=>self.field(this,"effect"),
            (EFFECT|INSTANCE,"getDuration")=>self.field(this,"duration"),
            (EFFECT|INSTANCE,"getAmplifier")=>self.field(this,"amplifier"),
            (EFFECT|INSTANCE,"isAmbient")=>self.field(this,"ambient"),
            (EFFECT,"hasIcon")|(INSTANCE,"showIcon")=>self.field(this,"icon"),
            (EFFECT,"hasParticles")|(INSTANCE,"isVisible")=>self.field(this,"particles"),
            (EFFECT|INSTANCE,"isInfinite")=>(self.field(this,"duration")==Value::Int(-1)).into(),
            (EFFECT,"withType"|"withDuration"|"withAmplifier"|"withAmbient"|"withParticles"|"withIcon")=>{
                let field=match m.name{
                    "withType"=>"effect",
                    "withDuration"=>"duration",
                    "withAmplifier"=>"amplifier",
                    "withAmbient"=>"ambient",
                    "withParticles"=>"particles",
                    _=>"icon",
                };
                let value=first()?;
                if field=="effect"&&value==Value::Null{return Err(Fault::null());}
                let copy=self.copy_object(this,EFFECT)?;
                self.put(copy,field,value)?;
                copy
            }
            (EFFECT,"apply")|(PLAYER,"addPotionEffect")|(super::inventory::NMS_PLAYER,"addEffect")=>{
                let (target,effect)=if class==EFFECT{(first()?,this)}else{(this,first()?)};
                let id=self.id(target)?;
                let effect=self.potion_data(effect)?;
                self.server_mut()?.update_player(id,PlayerUpdate::AddEffect(effect)).into()
            }
            (PLAYER,"addPotionEffects")=>{
                let id=self.id(this)?;
                let mut added=true;
                for v in self.iterable_items(first()?)?{
                    let effect=self.potion_data(v)?;
                    added&=self.server_mut()?.update_player(id,PlayerUpdate::AddEffect(effect));
                }
                added.into()
            }
            (PLAYER,"removePotionEffect"|"clearActivePotionEffects")|(super::inventory::NMS_PLAYER,"removeEffect"|"removeAllEffects")=>{
                let id=self.id(this)?;
                let update=if matches!(m.name,"removePotionEffect"|"removeEffect"){PlayerUpdate::RemoveEffect(self.potion_id(first()?)?)}else{PlayerUpdate::ClearEffects};
                let changed=self.server_mut()?.update_player(id,update);
                if m.result()=="V"{Value::Null}else{changed.into()}
            }
            (PLAYER,"hasPotionEffect"|"getPotionEffect"|"getActivePotionEffects")|(super::inventory::NMS_PLAYER,"hasEffect"|"getEffect"|"getActiveEffects"|"getActiveEffectsMap")=>{
                let effects=self.server()?.active_effects(self.id(this)?);
                let class=if native_player{INSTANCE}else{EFFECT};
                if matches!(m.name,"getActivePotionEffects"|"getActiveEffects"|"getActiveEffectsMap"){
                    let mut values=Vec::with_capacity(effects.len());
                    for e in effects{
                        let value=self.new_object(class)?;
                        values.push(self.potion_fields(value,e)?);
                    }
                    if m.name=="getActiveEffectsMap"{
                        let pairs=values.into_iter().map(|value|(self.field(value,"effect"),value)).collect();
                        self.allocate("java/util/HashMap",crate::vm::Data::Map(pairs))?
                    }else{self.list(values)?}
                }else{
                    let id=self.potion_id(first()?)?;
                    let effect=effects.into_iter().find(|e|e.id==id);
                    if matches!(m.name,"hasPotionEffect"|"hasEffect"){effect.is_some().into()}else if let Some(e)=effect{
                        let value=self.new_object(class)?;
                        self.potion_fields(value,e)?
                    }else{Value::Null}
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
