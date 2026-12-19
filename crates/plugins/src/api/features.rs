use super::{adventure,worlds,rules};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(crate) const HOLDER:&str="io/papermc/paper/world/flag/FeatureFlagSetHolder";
pub(crate) const DEPENDENT:&str="io/papermc/paper/world/flag/FeatureDependant";
pub(crate) const FLAG:&str="org/bukkit/FeatureFlag";
const NMS_SET:&str="net/minecraft/world/flag/FeatureFlagSet";

pub(crate) fn holder(name:&str)->bool{
    matches!(name,HOLDER|worlds::WORLD|worlds::WORLD_API|"org/bukkit/RegionAccessor"|"org/bukkit/generator/WorldInfo"|"org/bukkit/generator/LimitedRegion")
}

pub(crate) fn dependent(name:&str)->bool{
    matches!(name,DEPENDENT|rules::RULE|super::entities::ENTITY_TYPE|super::potions::TYPE|"org/bukkit/potion/PotionEffectTypeWrapper"
        |"org/bukkit/potion/PotionType"|"org/bukkit/block/BlockType"|"org/bukkit/inventory/ItemType"|"org/bukkit/inventory/MenuType"
        |"org/bukkit/block/BlockType$Typed"|"org/bukkit/inventory/ItemType$Typed"|"org/bukkit/inventory/MenuType$Typed")
}

impl Execution<'_>{
    pub(super) fn feature_set(&mut self,flags:&[&str])->Result<Value>{
        self.named(NMS_SET,&flags.join(","))
    }

    pub(super) fn feature_constant(&mut self,name:&str)->Result<Value>{
        if name=="ALL_FLAGS"{return self.named(adventure::INDEX,FLAG);}
        let key=match name{
            "UPDATE_1_20"|"UPDATE_121"|"BUNDLE"|"WINTER_DROP"=>"minecraft:vanilla".to_owned(),
            _=>format!("minecraft:{}",name.to_ascii_lowercase()),
        };
        if !self.server()?.feature_flags(true).contains(&key.as_str()){
            return Err(Fault::new("java/lang/NoSuchFieldError",name));
        }
        self.named(FLAG,&key)
    }

    fn required_features(&self,value:Value)->Result<&'static [&'static str]>{
        match self.vm.heap.class(value)?{
            rules::RULE=>self.rule_features(value),
            class if dependent(class)=>Ok(&["minecraft:vanilla"]),
            _=>Err(Fault::invalid("expected a feature-dependent registry entry")),
        }
    }

    pub(super) fn feature_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "getKey"|"key" if m.class==FLAG||self.vm.heap.class(this).ok()==Some(FLAG)=>self.key(&self.text(this)?.to_owned())?,
            "getFeatureFlags" if holder(m.class)=>{
                let names=self.server()?.feature_flags(false);
                let set=names.into_iter().map(|name|self.named(FLAG,name)).collect::<Result<_>>()?;
                self.set(set)?
            }
            "requiredFeatures" if dependent(m.class)=>{
                let set=self.required_features(this)?.iter().map(|name|self.named(FLAG,name)).collect::<Result<_>>()?;
                self.set(set)?
            }
            "isEnabled" if holder(m.class)&&m.descriptor.contains(DEPENDENT)=>{
                let enabled=self.server()?.feature_flags(false);
                self.required_features(arg(args,0)?)?.iter().all(|name|enabled.contains(name)).into()
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
