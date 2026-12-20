use calcite_nbt::{Compound,Tag};
use crate::api::potions::{EFFECT,REGISTRY};
use crate::java::arg;
use crate::PotionEffect;
use crate::vm::{Execution,Fault,Member,Result,Value};
use super::set_tag;

pub(super) const CONTENTS:&str="minecraft:potion_contents";
pub(super) const CONTENTS_VALUE:&str="io/papermc/paper/datacomponent/item/PotionContents";
pub(super) const CONTENTS_BUILDER:&str="io/papermc/paper/datacomponent/item/PotionContents$Builder";
const CONTENTS_FIELDS:[&str;3]=["potion","customColor","customName"];
const BASE:&str="org/bukkit/potion/PotionType";
pub(super) const DATA:&str="org/bukkit/potion/PotionData";
const POTIONS:&str="minecraft:potion";
const VARIANTS:[(&str,&str);2]=[("extended","long_"),("upgraded","strong_")];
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
        let stew=self.vm.heap.class(this)?==super::meta_extra::STEW;
        let mut effects=if stew{data.list(super::meta_extra::EFFECTS)}else{potion.list(EFFECTS)}.unwrap_or_default().to_vec();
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
            "getBasePotionData"=>{
                let Some(key)=potion.string("potion")else{return Ok(Some(Null))};
                let (namespace,path)=key.split_once(':').unwrap_or(("minecraft",key));
                let base=VARIANTS.iter().find_map(|(_,prefix)|path.strip_prefix(prefix)).unwrap_or(path);
                let flags=VARIANTS.map(|(flag,prefix)|(flag,path.starts_with(prefix)));
                let ty=self.registry_entry(BASE,&format!("{namespace}:{base}"))?;
                let value=self.new_object(DATA)?;
                self.put(value,"type",ty)?;
                for (flag,set) in flags{self.put(value,flag,set.into())?;}
                return Ok(Some(value));
            }
            "setBasePotionData"=>{
                let value=first()?;
                let tag=if value==Null{None}else{Some(Tag::String(self.legacy_potion_key(value)?))};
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
            "getCustomEffects" if stew=>{
                let mut values=Vec::new();
                for tag in &effects {
                    if let Some(mut effect)=self.stored_effect(tag) {
                        if let Tag::Compound(data)=tag{effect.duration=data.int("duration").unwrap_or(160);}
                        let value=self.new_object(EFFECT)?;
                        values.push(self.potion_fields(value,effect)?);
                    }
                }
                return self.list(values).map(Some);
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
                let mut effect=self.potion_effect_tag(first()?)?;
                if stew && let Tag::Compound(tag)=&mut effect {
                    for key in ["amplifier","ambient","show_particles","show_icon"]{tag.remove(key);}
                }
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
        let effects=(!effects.is_empty()).then_some(Tag::List(effects));
        if stew {set_tag(data,super::meta_extra::EFFECTS,effects);}
        else {
            set_tag(&mut potion,EFFECTS,effects);
            set_tag(data,CONTENTS,(!potion.is_empty()).then_some(Tag::Compound(potion)));
        }
        self.set_item_data(this,data)?;
        Ok(Some(result))
    }

    fn legacy_potion_key(&self,value:Value)->Result<String>{
        let key=self.text(self.field(self.field(value,"type"),"registryKey"))?;
        let (namespace,path)=key.split_once(':').unwrap_or(("minecraft",key));
        for (flag,prefix) in VARIANTS{
            let variant=format!("{namespace}:{prefix}{path}");
            if self.field(value,flag).truth()&&(self.vm.environment.entry_id)(POTIONS,&variant).is_some(){return Ok(variant);}
        }
        Ok(key.to_owned())
    }

    pub(super) fn potion_data_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let field=match m.name{
            "<init>"=>{
                self.put(this,"type",arg(args,0)?)?;
                for (index,(flag,_)) in VARIANTS.into_iter().enumerate(){
                    self.put(this,flag,args.get(index+1).is_some_and(|v|v.truth()).into())?;
                }
                return Ok(Some(Value::Null));
            }
            "getType"=>"type",
            "isExtended"=>"extended",
            "isUpgraded"=>"upgraded",
            _=>return Ok(None),
        };
        Ok(Some(self.field(this,field)))
    }

    fn stored_effect(&self,tag:&Tag)->Option<PotionEffect>{
        let Tag::Compound(tag)=tag else{return None};
        let id=(self.vm.environment.entry_id)(REGISTRY,tag.string("id")?)? as usize;
        let particles=tag.boolean("show_particles").unwrap_or(true);
        Some(PotionEffect{
            id,
            duration:tag.int("duration").unwrap_or(0),
            amplifier:tag.int("amplifier").unwrap_or(0),
            ambient:tag.boolean("ambient").unwrap_or(false),
            particles,
            icon:tag.boolean("show_icon").unwrap_or(particles),
        })
    }

    fn contents_object(&mut self,class:&str,fields:[Value;3],effects:Vec<Value>)->Result<Value>{
        let object=self.new_object(class)?;
        for (name,value) in CONTENTS_FIELDS.into_iter().zip(fields){self.put(object,name,value)?;}
        let effects=self.list(effects)?;
        self.put(object,"customEffects",effects)?;
        Ok(object)
    }

    pub(super) fn potion_contents_value(&mut self,tag:&Tag)->Result<Value>{
        let empty=Compound::new();
        let (potion,fields)=match tag{
            Tag::String(potion)=>(Some(potion.as_str()),&empty),
            Tag::Compound(fields)=>(fields.string("potion"),fields),
            _=>return Err(Fault::invalid("malformed potion contents")),
        };
        let potion=potion.map(|key|self.registry_entry(BASE,key)).transpose()?.unwrap_or_default();
        let color=fields.int("custom_color").map(|color|self.color(color|!0xffffff)).transpose()?.unwrap_or_default();
        let name=fields.string("custom_name").map(|name|self.string(name)).transpose()?.unwrap_or_default();
        let mut effects=Vec::new();
        let stored=fields.list(EFFECTS).unwrap_or_default().iter().filter_map(|tag|self.stored_effect(tag)).collect::<Vec<_>>();
        for effect in stored{
            let value=self.new_object(EFFECT)?;
            effects.push(self.potion_fields(value,effect)?);
        }
        self.contents_object(CONTENTS_VALUE,[potion,color,name],effects)
    }

    pub(super) fn potion_contents_tag(&mut self,value:Value)->Result<Tag>{
        let mut contents=Compound::new();
        let potion=self.field(value,"potion");
        if potion!=Value::Null{contents.insert("potion".into(),Tag::String(self.text(self.field(potion,"registryKey"))?.into()));}
        let color=self.field(value,"customColor");
        if color!=Value::Null{contents.insert("custom_color".into(),Tag::Int(self.field(color,"value").int()?&0xffffff));}
        let effects=self.iterable_items(self.field(value,"customEffects"))?;
        if !effects.is_empty(){
            let effects=effects.into_iter().map(|effect|self.potion_effect_tag(effect)).collect::<Result<_>>()?;
            contents.insert(EFFECTS.into(),Tag::List(effects));
        }
        let name=self.field(value,"customName");
        if name!=Value::Null{contents.insert("custom_name".into(),Tag::String(self.text(name)?.into()));}
        Ok(Tag::Compound(contents))
    }

    pub(super) fn potion_contents_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        Ok(Some(match (class,m.name){
            (CONTENTS_VALUE,"potionContents")=>self.contents_object(CONTENTS_BUILDER,[Value::Null;3],Vec::new())?,
            (CONTENTS_BUILDER,name) if args.len()==1&&CONTENTS_FIELDS.contains(&name)=>{
                self.put(this,name,arg(args,0)?)?;
                this
            }
            (CONTENTS_BUILDER,"addCustomEffect"|"addCustomEffects")=>{
                let added=if m.name=="addCustomEffect"{vec![arg(args,0)?]}else{self.iterable_items(arg(args,0)?)?};
                let effects=self.field(this,"customEffects");
                for effect in added{self.vm.heap.append_element(effects,effect)?;}
                this
            }
            (CONTENTS_BUILDER,"build")=>{
                let fields=CONTENTS_FIELDS.map(|name|self.field(this,name));
                let effects=self.iterable_items(self.field(this,"customEffects"))?;
                self.contents_object(CONTENTS_VALUE,fields,effects)?
            }
            (CONTENTS_VALUE,name) if args.is_empty()&&CONTENTS_FIELDS.contains(&name)=>self.field(this,name),
            (CONTENTS_VALUE,"customEffects")=>self.copy_object(self.field(this,"customEffects"),"java/util/ArrayList")?,
            _=>return Ok(None),
        }))
    }
}
