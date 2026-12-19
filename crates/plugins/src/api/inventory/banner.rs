use calcite_nbt::{Compound, Tag, text::compound};

use super::{material_id,set_tag};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::java::arg;

pub(super) const BANNER:&str="org/bukkit/block/Banner";
pub(super) const PATTERN:&str="org/bukkit/block/banner/Pattern";
const PATTERN_TYPE:&str="org/bukkit/block/banner/PatternType";
use super::super::color::DYE;
const BASE:&str="minecraft:base_color";
pub(super) const PATTERNS:&str="minecraft:banner_patterns";
pub(super) const LAYERS:&str="io/papermc/paper/datacomponent/item/BannerPatternLayers";
pub(super) const LAYERS_BUILDER:&str="io/papermc/paper/datacomponent/item/BannerPatternLayers$Builder";

pub(super) fn pattern_method(name:&str)->bool{
    matches!(name,"getPatterns"|"numberOfPatterns"|"setPatterns"|"addPattern"|"getPattern"|"setPattern"|"removePattern")
}

fn bad_pattern()->Fault{
    Fault::new("java/lang/IllegalArgumentException","invalid banner pattern")
}

impl Execution<'_>{
    pub(super) fn shield_state(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Value>{
        let item=self.item_data(this)?;
        Ok(match m.name{
            "getBlockState"=>self.allocate(BANNER,Data::Item(Box::new(item.clone())))?,
            "hasBlockState"=>(data.contains_key(BASE)||data.contains_key(PATTERNS)).into(),
            _=>{
                let banner=arg(args,0)?;
                if self.vm.heap.class(banner)?!=BANNER{return Err(bad_pattern());}
                let state=self.item_data(banner)?.components()?;
                for name in [BASE,PATTERNS]{set_tag(data,name,state.get(name).cloned());}
                self.set_item_data(this,data)?;
                Value::Null
            }
        })
    }

    fn pattern_tag(&self,pattern:Value)->Result<Tag>{
        let key=self.field(self.field(pattern,"pattern"),"registryKey");
        Ok(compound(vec![("pattern",Tag::String(self.text(key)?.to_owned())),("color",Tag::String(self.text(self.field(pattern,"color"))?.to_ascii_lowercase()))]))
    }

    fn pattern_object(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(tag)=tag else{return Err(bad_pattern());};
        let color=self.enum_value(DYE,&tag.string("color").ok_or_else(bad_pattern)?.to_ascii_uppercase())?;
        let kind=self.registry_entry(PATTERN_TYPE,&material_id(tag.string("pattern").ok_or_else(bad_pattern)?))?;
        let value=self.new_object(PATTERN)?;
        self.put(value,"color",color)?;
        self.put(value,"pattern",kind)?;
        Ok(value)
    }

    fn pattern_layers(&mut self,patterns:Vec<Value>)->Result<Value>{
        if patterns.contains(&Value::Null){return Err(bad_pattern());}
        let patterns=self.list(patterns)?;
        let layers=self.new_object(LAYERS)?;
        self.put(layers,"patterns",patterns)?;
        Ok(layers)
    }

    pub(super) fn pattern_layers_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::List(entries)=tag else{return Err(bad_pattern());};
        let patterns=entries.iter().map(|entry|self.pattern_object(entry)).collect::<Result<Vec<_>>>()?;
        self.pattern_layers(patterns)
    }

    pub(super) fn pattern_layers_tag(&mut self,layers:Value)->Result<Tag>{
        let patterns=self.iterable_items(self.field(layers,"patterns"))?;
        Ok(Tag::List(patterns.into_iter().map(|pattern|self.pattern_tag(pattern)).collect::<Result<_>>()?))
    }

    pub(super) fn pattern_layers_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        Ok(Some(match (class,m.name){
            (LAYERS,"bannerPatternLayers") if args.len()==1=>{
                let patterns=self.iterable_items(arg(args,0)?)?;
                self.pattern_layers(patterns)?
            }
            (LAYERS,"bannerPatternLayers")=>{
                let patterns=self.list(Vec::new())?;
                let builder=self.new_object(LAYERS_BUILDER)?;
                self.put(builder,"patterns",patterns)?;
                builder
            }
            (LAYERS,"patterns")=>self.copy_object(self.field(this,"patterns"),"java/util/ArrayList")?,
            (LAYERS_BUILDER,"add"|"addAll")=>{
                let added=if m.name=="add"{vec![arg(args,0)?]}else{self.iterable_items(arg(args,0)?)?};
                if added.contains(&Value::Null){return Err(bad_pattern());}
                let patterns=self.field(this,"patterns");
                for pattern in added{self.vm.heap.append_element(patterns,pattern)?;}
                this
            }
            (LAYERS_BUILDER,"build")=>{
                let patterns=self.iterable_items(self.field(this,"patterns"))?;
                self.pattern_layers(patterns)?
            }
            _=>return Ok(None),
        }))
    }

    pub(super) fn banner(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if self.vm.heap.class(this)?==PATTERN {
            return Ok(Some(match m.name{
                "<init>"=>{
                    self.put(this,"color",first()?)?;
                    self.put(this,"pattern",arg(args,1)?)?;
                    Null
                }
                "getColor"=>self.field(this,"color"),
                "getPattern"=>self.field(this,"pattern"),
                _=>return Ok(None),
            }));
        }
        let mut data=self.item_data(this)?.components()?;
        let mut patterns=data.list(PATTERNS).unwrap_or_default().to_vec();
        let mut removed=Null;
        let index=||->Result<usize>{Ok(first()?.int()? as usize)};
        let bounds=||Fault::new("java/lang/IndexOutOfBoundsException","banner pattern");
        match m.name{
            "setBaseColor"=>set_tag(&mut data,BASE,Some(Tag::String(self.text(first()?)?.to_ascii_lowercase()))),
            "getBaseColor"=>return Ok(Some(self.enum_value(DYE,&data.string(BASE).unwrap_or("white").to_ascii_uppercase())?)),
            "getPatterns"=>{
                let values=patterns.iter().map(|entry|self.pattern_object(entry)).collect::<Result<Vec<_>>>()?;
                return Ok(Some(self.list(values)?));
            }
            "getPattern"=>return Ok(Some(self.pattern_object(patterns.get(index()?).ok_or_else(bounds)?)?)),
            "numberOfPatterns"=>return Ok(Some(Value::Int(patterns.len() as i32))),
            "setPatterns"=>patterns=self.iterable_items(first()?)?.into_iter().map(|value|self.pattern_tag(value)).collect::<Result<Vec<_>>>()?,
            "addPattern"=>patterns.push(self.pattern_tag(first()?)?),
            "setPattern"=>*patterns.get_mut(index()?).ok_or_else(bounds)?=self.pattern_tag(arg(args,1)?)?,
            "removePattern"=>{
                let index=index()?;
                if index>=patterns.len(){return Err(bounds());}
                removed=self.pattern_object(&patterns.remove(index))?;
            }
            _=>return Ok(None),
        }
        set_tag(&mut data,PATTERNS,(!patterns.is_empty()).then_some(Tag::List(patterns)));
        self.set_item_data(this,&data)?;
        Ok(Some(removed))
    }
}
