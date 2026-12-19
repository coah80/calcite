use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const ENCHANTMENT:&str="org/bukkit/enchantments/Enchantment";
const REGISTRY:&str="minecraft:enchantment";

impl Execution<'_>{
    pub(super) fn enchantment_id(&self,enchantment:Value)->Result<u32>{
        if enchantment==Value::Null{return Err(Fault::null());}
        let key=self.text(self.field(enchantment,"registryKey"))?;
        calcite_data::entry_id(REGISTRY,key).ok_or_else(||Fault::invalid("unknown enchantment"))
    }

    pub(super) fn enchantment_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "getByName"|"getByKey"=>{
                let input=arg(args,0)?;
                if input==Value::Null{return Ok(Some(Value::Null));}
                let key=self.text(input)?.to_owned();
                if m.name=="getByKey"||key.contains(':'){
                    if calcite_data::entry_id(REGISTRY,&key).is_some(){self.registry_entry(ENCHANTMENT,&key)?}else{Value::Null}
                }else{
                    match self.registry_constant(ENCHANTMENT,&key.to_ascii_uppercase()){
                        Err(e) if e.class=="java/lang/IllegalArgumentException"=>Value::Null,
                        result=>result?,
                    }
                }
            }
            "<init>" if args.is_empty()=>Value::Null,
            "getName"=>self.string(self.text(this)?.to_owned())?,
            "getMaxLevel"=>Value::Int(calcite_data::enchantment_rules(self.enchantment_id(this)?).max_level),
            "getStartLevel"=>Value::Int(1),
            "getAnvilCost"=>Value::Int(calcite_data::enchantment_rules(self.enchantment_id(this)?).anvil_cost),
            "getWeight"=>Value::Int(calcite_data::enchantment_rules(self.enchantment_id(this)?).weight),
            "canEnchantItem"=>{
                let id=self.enchantment_id(this)?;
                let stack=self.item_data(arg(args,0)?)?.stack();
                stack.is_some_and(|stack|stack.can_enchant(id)).into()
            }
            "conflictsWith"=>{
                let (id,other)=(self.enchantment_id(this)?,self.enchantment_id(arg(args,0)?)?);
                (!calcite_items::enchantments_compatible(id,other)).into()
            }
            "isCursed"|"isTreasure"|"isTradeable"|"isDiscoverable"=>{
                let tag=match m.name{
                    "isCursed"=>"minecraft:curse",
                    "isTreasure"=>"minecraft:treasure",
                    "isTradeable"=>"minecraft:tradeable",
                    _=>"minecraft:on_random_loot",
                };
                calcite_data::tagged(REGISTRY,tag,self.enchantment_id(this)?).into()
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
