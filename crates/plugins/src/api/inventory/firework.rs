use super::super::color::COLOR;
use super::set_tag;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use calcite_nbt::{Compound,Tag,text::compound};

pub(in crate::api) const EFFECT:&str="org/bukkit/FireworkEffect";
pub(super) const BUILDER:&str="org/bukkit/FireworkEffect$Builder";
const TYPE:&str="org/bukkit/FireworkEffect$Type";
pub(super) const ROCKET:&str="org/bukkit/inventory/meta/FireworkMeta";
pub(super) const STAR:&str="org/bukkit/inventory/meta/FireworkEffectMeta";
const FLIGHT:&str="minecraft:fireworks";
const EXPLOSION:&str="minecraft:firework_explosion";
const SHAPE:[(&str,&str);5]=[("BALL","small_ball"),("BALL_LARGE","large_ball"),("CREEPER","creeper"),("STAR","star"),("BURST","burst")];

fn invalid()->Fault{Fault::new("java/lang/IllegalArgumentException","Invalid firework effect")}

impl Execution<'_>{
    fn effect_list(&mut self,items:Vec<Value>)->Result<Value>{
        let list=self.list(items)?;
        self.put(list,"immutable",true.into())?;
        Ok(list)
    }

    pub(super) fn firework(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (EFFECT,"builder")=>{
                let value=self.new_object(BUILDER)?;
                let ball=self.enum_value(TYPE,"BALL")?;
                self.put(value,"shape",ball)?;
                for name in ["colors","fade_colors"]{
                    let list=self.effect_list(Vec::new())?;
                    self.put(value,name,list)?;
                }
                value
            }
            (BUILDER,"with")=>{
                self.object(first()?)?;
                self.put(this,"shape",first()?)?;
                this
            }
            (BUILDER,"withTrail"|"withFlicker"|"trail"|"flicker")=>{
                let trail=matches!(m.name,"withTrail"|"trail");
                self.put(this,if trail{"has_trail"}else{"has_twinkle"},args.first().copied().unwrap_or(true.into()))?;
                this
            }
            (BUILDER,"withColor"|"withFade")=>{
                let key=if m.name=="withColor"{"colors"}else{"fade_colors"};
                let mut values=self.vm.heap.values(self.field(this,key))?.to_vec();
                let input=first()?;
                if self.vm.heap.class(input)?==COLOR{values.push(input);}
                else{values.extend(self.iterable_items(input)?);}
                if values.len()>65536||values.iter().any(|&v|self.vm.heap.class(v).ok()!=Some(COLOR)){return Err(invalid());}
                let list=self.effect_list(values)?;
                self.put(this,key,list)?;
                this
            }
            (BUILDER,"build")=>{
                if self.vm.heap.values(self.field(this,"colors"))?.is_empty(){
                    return Err(Fault::new("java/lang/IllegalStateException","Cannot build a firework without colors"));
                }
                self.copy_object(this,EFFECT)?
            }
            (EFFECT,"serialize")=>{
                let map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                for (key,field) in [("flicker","has_twinkle"),("trail","has_trail")]{
                    let flag=self.boxed("java/lang/Boolean",self.field(this,field).truth().into())?;
                    self.map_property(map,key,flag)?;
                }
                for (key,field) in [("colors","colors"),("fade-colors","fade_colors")]{
                    let values=self.vm.heap.values(self.field(this,field))?.to_vec();
                    let list=self.list(values)?;
                    self.map_property(map,key,list)?;
                }
                let shape=self.string(self.text(self.field(this,"shape"))?.to_owned())?;
                self.map_property(map,"type",shape)?;
                map
            }
            (EFFECT,"deserialize")=>self.deserialize_firework(first()?)?,
            (EFFECT,"getType")=>self.field(this,"shape"),
            (EFFECT,"getColors")=>self.field(this,"colors"),
            (EFFECT,"getFadeColors")=>self.field(this,"fade_colors"),
            (EFFECT,"hasTrail")=>self.field(this,"has_trail").truth().into(),
            (EFFECT,"hasFlicker")=>self.field(this,"has_twinkle").truth().into(),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn deserialize_firework(&mut self,map:Value)->Result<Value>{
        let effect=self.new_object(EFFECT)?;
        let shape=self.section_value(map,"type");
        let shape=self.enum_value(TYPE,&self.text(shape).map_err(|_|invalid())?.to_owned())?;
        self.put(effect,"shape",shape)?;
        for (key,field) in [("flicker","has_twinkle"),("trail","has_trail")]{
            let flag=self.section_value(map,key);
            let flag=flag!=Value::Null&&self.field(flag,"value").truth();
            self.put(effect,field,flag.into())?;
        }
        for (key,field) in [("colors","colors"),("fade-colors","fade_colors")]{
            let source=self.section_value(map,key);
            let values=if source==Value::Null{Vec::new()}else{self.iterable_items(source)?};
            if values.iter().any(|&v|self.vm.heap.class(v).ok()!=Some(COLOR)){return Err(invalid());}
            let list=self.effect_list(values)?;
            self.put(effect,field,list)?;
        }
        if self.vm.heap.values(self.field(effect,"colors"))?.is_empty(){return Err(invalid());}
        Ok(effect)
    }

    fn effect_tag(&self,value:Value)->Result<Tag>{
        let name=self.text(self.field(value,"shape"))?;
        let shape=SHAPE.iter().find(|(v,_)|*v==name).ok_or_else(invalid)?.1;
        let colors=|key|->Result<Tag>{
            let values=self.vm.heap.values(self.field(value,key))?;
            Ok(Tag::List(values.iter().map(|&v|Ok(Tag::Int(self.field(v,"value").int()?&0xffffff))).collect::<Result<_>>()?))
        };
        Ok(compound(vec![
            ("shape",Tag::String(shape.into())),("colors",colors("colors")?),("fade_colors",colors("fade_colors")?),
            ("has_trail",Tag::Byte(self.field(value,"has_trail").truth() as i8)),
            ("has_twinkle",Tag::Byte(self.field(value,"has_twinkle").truth() as i8)),
        ]))
    }

    fn effect_object(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(data)=tag else{return Err(invalid())};
        let effect=self.new_object(EFFECT)?;
        let shape=data.string("shape").unwrap_or("small_ball");
        let name=SHAPE.iter().find(|(_,v)|*v==shape).ok_or_else(invalid)?.0;
        let ty=self.enum_value(TYPE,name)?;
        self.put(effect,"shape",ty)?;
        for flag in ["has_trail","has_twinkle"]{self.put(effect,flag,data.boolean(flag).unwrap_or_default().into())?;}
        for key in ["colors","fade_colors"]{
            let mut values=Vec::new();
            match data.get(key){
                Some(Tag::IntArray(rgb))=>for &c in rgb{values.push(self.color(c|!0xffffff)?);},
                Some(Tag::List(rgb))=>for c in rgb{
                    let Tag::Int(c)=c else{return Err(invalid());};
                    values.push(self.color(c|!0xffffff)?);
                },
                None=>{}
                _=>return Err(invalid()),
            }
            let list=self.effect_list(values)?;
            self.put(effect,key,list)?;
        }
        Ok(effect)
    }

    pub(super) fn firework_meta(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        if self.vm.heap.class(this)?==STAR{
            return Ok(Some(match m.name{
                "hasEffect"=>data.contains_key(EXPLOSION).into(),
                "getEffect"=>if let Some(value)=data.get(EXPLOSION){self.effect_object(value)?}else{Null},
                "setEffect"=>{
                    let effect=first()?;
                    set_tag(data,EXPLOSION,if effect==Null{None}else{Some(self.effect_tag(effect)?)});
                    self.set_item_data(this,data)?;
                    Null
                }
                _=>return Ok(None),
            }));
        }
        let mut rocket=data.compound(FLIGHT).cloned().unwrap_or_default();
        let mut effects=rocket.list("explosions").unwrap_or_default().to_vec();
        let effect_index=||->Result<usize>{
            usize::try_from(first()?.int()?).map_err(|_|invalid())
        };
        match m.name{
            "hasPower"=>return Ok(Some(rocket.contains_key("flight_duration").into())),
            "getPower"=>return Ok(Some(Int(rocket.int("flight_duration").unwrap_or_default()))),
            "getEffectsSize"=>return Ok(Some(Int(effects.len() as i32))),
            "hasEffects"=>return Ok(Some((!effects.is_empty()).into())),
            "getEffects"=>{
                let objects=effects.iter().map(|tag|self.effect_object(tag)).collect::<Result<_>>()?;
                return self.effect_list(objects).map(Some);
            }
            "setPower"=>{
                let power=first()?.int()?;
                if !(0..=255).contains(&power){return Err(invalid());}
                rocket.insert("flight_duration".into(),Tag::Int(power));
            }
            "clearEffects"=>effects.clear(),
            "removeEffect"=>{
                let index=effect_index()?;
                if index>=effects.len(){return Err(Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()));}
                effects.remove(index);
            }
            "addEffect"=>effects.push(self.effect_tag(first()?)?),
            "addEffects"=>{
                for value in self.iterable_items(first()?)?{
                    if effects.len()>=256{return Err(invalid());}
                    effects.push(self.effect_tag(value)?);
                }
            }
            _=>return Ok(None),
        }
        if effects.len()>256{return Err(invalid());}
        rocket.insert("explosions".into(),Tag::List(effects));
        set_tag(data,FLIGHT,Some(Tag::Compound(rocket)));
        self.set_item_data(this,data)?;
        Ok(Some(Null))
    }
}
