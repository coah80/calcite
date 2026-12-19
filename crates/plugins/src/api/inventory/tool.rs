use calcite_nbt::{Compound,Tag};
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

pub(super) const KEY:&str="minecraft:tool";
pub(super) const VALUE:&str="io/papermc/paper/datacomponent/item/Tool";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/Tool$Builder";
pub(super) const RULE:&str="io/papermc/paper/datacomponent/item/Tool$Rule";
const TRISTATE:&str="net/kyori/adventure/util/TriState";
const SPEED:&str="defaultMiningSpeed";
const DAMAGE:&str="damagePerBlock";
const CREATIVE:&str="canDestroyBlocksInCreative";

impl Execution<'_>{
    fn tool_rule(&mut self,blocks:Value,speed:Value,correct:Value)->Result<Value>{
        let rule=self.allocate(RULE,Data::Empty)?;
        self.put(rule,"blocks",blocks)?;
        self.put(rule,"speed",speed)?;
        self.put(rule,"correctForDrops",correct)?;
        Ok(rule)
    }

    fn tool_object(&mut self,class:&str,rules:Vec<Value>,speed:f32,damage:i32,creative:bool)->Result<Value>{
        let tool=self.allocate(class,Data::Values(rules))?;
        self.put(tool,SPEED,Value::Float(speed))?;
        self.put(tool,DAMAGE,Value::Int(damage))?;
        self.put(tool,CREATIVE,creative.into())?;
        Ok(tool)
    }

    pub(super) fn tool_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(fields)=tag else{return Err(illegal("invalid tool"))};
        let mut rules=Vec::new();
        for rule in fields.list("rules").unwrap_or_default(){
            let Tag::Compound(rule)=rule else{return Err(illegal("invalid tool rule"))};
            let blocks=self.key_set_value("BLOCK",rule.get("blocks").ok_or_else(||illegal("missing tool rule blocks"))?)?;
            let speed=match rule.float("speed"){Some(speed)=>self.boxed("java/lang/Float",Value::Float(speed))?,None=>Value::Null};
            let correct=match rule.boolean("correct_for_drops"){Some(true)=>"TRUE",Some(false)=>"FALSE",None=>"NOT_SET"};
            let correct=self.enum_value(TRISTATE,correct)?;
            rules.push(self.tool_rule(blocks,speed,correct)?);
        }
        let speed=fields.float("default_mining_speed").unwrap_or(1.0);
        let damage=fields.int("damage_per_block").unwrap_or(1);
        self.tool_object(VALUE,rules,speed,damage,fields.boolean("can_destroy_blocks_in_creative").unwrap_or(true))
    }

    pub(super) fn tool_tag(&mut self,tool:Value)->Result<Tag>{
        let mut rules=Vec::new();
        for rule in self.vm.heap.values(tool)?.into_owned(){
            let mut fields=Compound::new();
            fields.insert("blocks".into(),self.key_set_tag(self.field(rule,"blocks"))?);
            let speed=self.field(rule,"speed");
            if speed!=Value::Null{fields.insert("speed".into(),Tag::Float(self.adapt(speed,"F")?.float()?));}
            match self.text(self.field(rule,"correctForDrops"))?{
                "TRUE"=>{fields.insert("correct_for_drops".into(),Tag::Byte(1));}
                "FALSE"=>{fields.insert("correct_for_drops".into(),Tag::Byte(0));}
                _=>{}
            }
            rules.push(Tag::Compound(fields));
        }
        let mut fields=Compound::new();
        fields.insert("rules".into(),Tag::List(rules));
        fields.insert("default_mining_speed".into(),Tag::Float(self.field(tool,SPEED).float()?));
        fields.insert("damage_per_block".into(),Tag::Int(self.field(tool,DAMAGE).int()?));
        fields.insert("can_destroy_blocks_in_creative".into(),Tag::Byte(i8::from(self.field(tool,CREATIVE).truth())));
        Ok(Tag::Compound(fields))
    }

    pub(super) fn tool_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        Ok(Some(match m.name{
            "tool"=>self.tool_object(BUILDER,Vec::new(),1.0,1,true)?,
            "rule"=>{
                let blocks=first()?;
                if blocks==Value::Null{return Err(crate::vm::Fault::null());}
                self.tool_rule(blocks,arg(args,1)?,arg(args,2)?)?
            }
            "blocks"|"speed"|"correctForDrops"=>self.field(this,m.name),
            "rules"=>{
                let rules=self.vm.heap.values(this)?.into_owned();
                self.list(rules)?
            }
            SPEED|DAMAGE|CREATIVE if args.is_empty()=>self.field(this,m.name),
            SPEED=>{self.put(this,SPEED,Value::Float(first()?.float()?))?;this}
            DAMAGE=>{
                let damage=first()?.int()?;
                if damage<0{return Err(illegal("damage per block must be non-negative"));}
                self.put(this,DAMAGE,Value::Int(damage))?;
                this
            }
            CREATIVE=>{self.put(this,CREATIVE,first()?.truth().into())?;this}
            "addRule"=>{
                let rule=first()?;
                self.vm.heap.values_mut(this)?.push(rule);
                this
            }
            "addRules"=>{
                let rules=self.iterable_items(first()?)?;
                self.vm.heap.values_mut(this)?.extend(rules);
                this
            }
            "build"=>self.copy_object(this,VALUE)?,
            _=>return Ok(None),
        }))
    }
}
