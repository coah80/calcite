use calcite_nbt::{Compound,Tag};
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const KEY:&str="minecraft:consumable";
pub(super) const VALUE:&str="io/papermc/paper/datacomponent/item/Consumable";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/Consumable$Builder";
pub(super) const EFFECT:&str="io/papermc/paper/datacomponent/item/consumable/ConsumeEffect";
const ANIMATION:&str="io/papermc/paper/datacomponent/item/consumable/ItemUseAnimation";
const SECONDS:&str="consumeSeconds";
const PARTICLES:&str="hasConsumeParticles";

impl Execution<'_>{
    fn consumable_object(&mut self,class:&str,fields:&Compound)->Result<Value>{
        let mut effects=Vec::new();
        for effect in fields.list("on_consume_effects").unwrap_or_default(){
            effects.push(self.allocate(EFFECT,Data::Text(effect.to_string()))?);
        }
        let consumable=self.allocate(class,Data::Values(effects))?;
        self.put(consumable,SECONDS,Value::Float(fields.float("consume_seconds").unwrap_or(1.6)))?;
        let animation=fields.string("animation").unwrap_or("eat").to_ascii_uppercase();
        let animation=self.enum_value(ANIMATION,&animation)?;
        self.put(consumable,"animation",animation)?;
        let sound=match fields.get("sound"){
            Some(Tag::String(id))=>id.to_string(),
            Some(Tag::Compound(sound))=>sound.string("sound_id").ok_or_else(||illegal("invalid consume sound"))?.to_owned(),
            _=>"minecraft:entity.generic.eat".to_owned(),
        };
        let sound=self.key(&sound)?;
        self.put(consumable,"sound",sound)?;
        self.put(consumable,PARTICLES,fields.boolean("has_consume_particles").unwrap_or(true).into())?;
        Ok(consumable)
    }

    pub(super) fn consumable_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(fields)=tag else{return Err(illegal("invalid consumable"))};
        self.consumable_object(VALUE,fields)
    }

    pub(super) fn consumable_tag(&mut self,consumable:Value)->Result<Tag>{
        let mut effects=Vec::new();
        for effect in self.vm.heap.values(consumable)?.into_owned(){
            let text=self.text(effect)?.to_owned();
            effects.push(calcite_snbt::parse_snbt(&text).map_err(illegal)?);
        }
        let mut fields=Compound::new();
        fields.insert("consume_seconds".into(),Tag::Float(self.field(consumable,SECONDS).float()?));
        let animation=self.text(self.field(self.field(consumable,"animation"),"name"))?.to_ascii_lowercase();
        fields.insert("animation".into(),Tag::String(animation.into()));
        let sound=self.virtual_call(self.field(consumable,"sound"),"asString","()Ljava/lang/String;",&[])?;
        let sound=self.text(sound)?.to_owned();
        let sound=if (self.vm.environment.entry_id)("minecraft:sound_event",&sound).is_some(){Tag::String(sound.into())}else{
            let mut inline=Compound::new();
            inline.insert("sound_id".into(),Tag::String(sound.into()));
            Tag::Compound(inline)
        };
        fields.insert("sound".into(),sound);
        fields.insert("has_consume_particles".into(),Tag::Byte(i8::from(self.field(consumable,PARTICLES).truth())));
        fields.insert("on_consume_effects".into(),Tag::List(effects));
        Ok(Tag::Compound(fields))
    }

    pub(super) fn consumable_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let present=|value:Value|if value==Value::Null{Err(Fault::null())}else{Ok(value)};
        Ok(Some(match m.name{
            "consumable"=>self.consumable_object(BUILDER,&Compound::new())?,
            SECONDS|"animation"|"sound"|PARTICLES if args.is_empty()=>self.field(this,m.name),
            "consumeEffects"=>{
                let effects=self.vm.heap.values(this)?.into_owned();
                self.list(effects)?
            }
            SECONDS=>{
                let seconds=first()?.float()?;
                if seconds<0.0{return Err(illegal("consume seconds must be non-negative"));}
                self.put(this,SECONDS,Value::Float(seconds))?;
                this
            }
            "animation"|"sound"=>{self.put(this,m.name,present(first()?)?)?;this}
            PARTICLES=>{self.put(this,PARTICLES,first()?.truth().into())?;this}
            "addEffect"=>{
                let effect=present(first()?)?;
                if self.vm.heap.class(effect)?!=EFFECT{return Ok(None);}
                self.vm.heap.values_mut(this)?.push(effect);
                this
            }
            "addEffects"=>{
                let effects=self.iterable_items(first()?)?;
                for effect in &effects{
                    if self.vm.heap.class(*effect)?!=EFFECT{return Ok(None);}
                }
                self.vm.heap.values_mut(this)?.extend(effects);
                this
            }
            "build"=>self.copy_object(this,VALUE)?,
            _=>return Ok(None),
        }))
    }
}
