use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::DamageOrigin;
use calcite_data::{DamageScaling,DamageTypeData,DeathMessageType};

pub(super) const EFFECT:&str="org/bukkit/damage/DamageEffect";
pub(super) const SOURCE:&str="org/bukkit/damage/DamageSource";
const BUILDER:&str="org/bukkit/damage/DamageSource$Builder";
const TYPE:&str="org/bukkit/damage/DamageType";
const SCALING:&str="org/bukkit/damage/DamageScaling";
const DEATH_MESSAGE:&str="org/bukkit/damage/DeathMessageType";

pub(super) fn native(class:&str)->bool{
    matches!(class,SOURCE|BUILDER|EFFECT|TYPE)
}

impl Execution<'_>{
    fn damage_type(&self,value:Value)->Result<&'static DamageTypeData>{
        let name=self.text(self.field(value,"registryKey"))?;
        calcite_data::damage_type_by_name(name).ok_or_else(||Fault::new("java/lang/IllegalArgumentException",format!("unknown damage type {name}")))
    }

    pub(super) fn damage_source(&mut self,source:DamageOrigin)->Result<Value>{
        let value=self.new_object(SOURCE)?;
        let ty=self.registry_entry(TYPE,source.kind)?;
        self.put(value,"type",ty)?;
        for (key,id) in [("causing",source.causing),("direct",source.direct)]{
            if let Some(id)=id{
                let entity=self.entity_value(id)?;
                self.put(value,key,entity)?;
            }
        }
        if let Some(location)=source.location{
            let location=self.location_object(location,None)?;
            self.put(value,"location",location)?;
        }
        Ok(value)
    }

    pub(super) fn read_damage_source(&mut self,source:Value)->Result<DamageOrigin>{
        let kind=self.damage_type(self.field(source,"type"))?.name;
        let location=self.field(source,"location");
        let location=if location==Value::Null{None}else{Some(self.location(location)?)};
        Ok(DamageOrigin{kind,causing:self.id(self.field(source,"causing")).ok(),
            direct:self.id(self.field(source,"direct")).ok(),location,block:None})
    }

    fn damage_effect_sound(&mut self,effect:Value)->Result<Value>{
        let name=self.text(effect)?.to_ascii_lowercase();
        let sound=calcite_data::damage_effect_sound(&name)
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException","unknown damage effect"))?;
        self.registry_entry(super::registry::SOUND,sound)
    }

    pub(super) fn damage_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (EFFECT,"getSound")=>self.damage_effect_sound(this)?,
            (TYPE,"getTranslationKey"|"translationKey"|"getDamageScaling"|"getDamageEffect"|"getDeathMessageType"|"getExhaustion")=>{
                let data=self.damage_type(this)?;
                match m.name{
                    "getTranslationKey"|"translationKey"=>self.string(format!("death.attack.{}",data.message_id))?,
                    "getDamageScaling"=>self.enum_value(SCALING,match data.scaling{
                        DamageScaling::Never=>"NEVER",
                        DamageScaling::WhenCausedByLivingNonPlayer=>"WHEN_CAUSED_BY_LIVING_NON_PLAYER",
                        DamageScaling::Always=>"ALWAYS",
                    })?,
                    "getDamageEffect"=>self.named(EFFECT,&data.effect.to_ascii_uppercase())?,
                    "getDeathMessageType"=>self.enum_value(DEATH_MESSAGE,match data.death_message{
                        DeathMessageType::Default=>"DEFAULT",
                        DeathMessageType::FallVariants=>"FALL_VARIANTS",
                        DeathMessageType::IntentionalGameDesign=>"INTENTIONAL_GAME_DESIGN",
                    })?,
                    _=>Value::Float(data.exhaustion),
                }
            }
            (SOURCE,"builder")=>{
                if first()?==Null{return Err(Fault::null());}
                let builder=self.new_object(BUILDER)?;
                self.put(builder,"type",first()?)?;
                builder
            }
            (BUILDER,"withCausingEntity"|"withDirectEntity"|"withDamageLocation"|"withDamageContext")=>{
                let field=match m.name{
                    "withCausingEntity"=>"causing","withDirectEntity"=>"direct",
                    "withDamageLocation"=>"location",_=>"context",
                };
                let value=if field=="location"&&first()?!=Null{
                    let loc=self.location(first()?)?;
                    self.location_object(loc,None)?
                }else{first()?};
                self.put(this,field,value)?;
                this
            }
            (BUILDER,"build")=>self.copy_object(this,SOURCE)?,
            (SOURCE,"getDamageType")=>self.field(this,"type"),
            (SOURCE,"getDirectEntity")=>self.field(this,"direct"),
            (SOURCE,"getCausingEntity")=>self.field(this,"causing"),
            (SOURCE,"getDamageLocation"|"getSourceLocation")=>{
                let loc=self.field(this,"location");
                let causing=self.field(this,"causing");
                let location=if loc!=Null{Some(self.location(loc)?)}
                    else if m.name=="getSourceLocation"&&causing!=Null{self.server()?.location(self.id(causing)?)}else{None};
                if let Some(location)=location{self.location_object(location,None)?}else{Null}
            }
            (SOURCE,"isIndirect")=>(self.field(this,"direct")!=self.field(this,"causing")).into(),
            (SOURCE,"getFoodExhaustion")=>Value::Float(self.damage_type(self.field(this,"type"))?.exhaustion),
            (SOURCE,"scalesWithDifficulty")=>{
                let causing=self.field(this,"causing");
                match self.damage_type(self.field(this,"type"))?.scaling{
                    DamageScaling::Never=>false,
                    DamageScaling::Always=>true,
                    DamageScaling::WhenCausedByLivingNonPlayer=>causing!=Null&&self.server()?.entity(self.id(causing)?)
                        .is_some_and(|entity|entity.living&&entity.kind!="minecraft:player"),
                }.into()
            }
            (SOURCE,"getDamageContext")=>{
                let context=self.field(this,"context");
                if context!=Null{context}else{self.empty_pointers()?}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
