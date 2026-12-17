use calcite_nbt::{Compound,Tag};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const KEY:&str="minecraft:custom_model_data";
pub(super) const META:&str="org/bukkit/inventory/meta/components/CustomModelDataComponent";
pub(super) const MODEL:&str="io/papermc/paper/datacomponent/item/CustomModelData";
const BUILDER:&str="io/papermc/paper/datacomponent/item/CustomModelData$Builder";
const FIELDS:[&str;4]=["floats","flags","strings","colors"];

pub(super) fn native(class:&str)->bool{matches!(class,META|MODEL|BUILDER)}

fn invalid(key:&str)->Fault{
    Fault::new("java/lang/IllegalArgumentException",format!("invalid custom model {key}"))
}

impl Execution<'_>{
    pub(super) fn model_value(&mut self,class:&str,data:Option<&Compound>)->Result<Value>{
        let value=self.new_object(class)?;
        for key in FIELDS{
            let mut items=Vec::new();
            for tag in data.and_then(|c|c.list(key)).unwrap_or_default(){
                items.push(match (key,tag){
                    ("floats",Tag::Float(f))=>self.boxed("java/lang/Float",Value::Float(*f))?,
                    ("flags",Tag::Byte(b))=>self.boxed("java/lang/Boolean",(*b!=0).into())?,
                    ("strings",Tag::String(s))=>self.string(s)?,
                    ("colors",Tag::Int(n))=>self.color(*n|!0xffffff)?,
                    _=>return Err(invalid(key)),
                });
            }
            let list=self.list(items)?;
            self.put(value,key,list)?;
        }
        Ok(value)
    }

    pub(super) fn model_data(&mut self,value:Value)->Result<Compound>{
        let mut data=Compound::new();
        for key in FIELDS{
            let mut tags=Vec::new();
            for item in self.iterable_items(self.field(value,key))?{
                let scalar=self.field(item,"value");
                tags.push(match key{
                    "floats"=>Tag::Float(scalar.float()?),
                    "flags"=>Tag::Byte(i8::from(scalar.int()?!=0)),
                    "strings"=>Tag::String(self.text(item)?.into()),
                    "colors"=>Tag::Int(scalar.int()?&0xffffff),
                    _=>return Err(invalid(key)),
                });
            }
            if !tags.is_empty(){data.insert(key.into(),Tag::List(tags));}
        }
        Ok(data)
    }

    pub(super) fn custom_model(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let key=match m.name{
            "customModelData"=>return self.model_value(BUILDER,None).map(Some),
            "build"=>{
                let data=self.model_data(this)?;
                return self.model_value(MODEL,Some(&data)).map(Some);
            }
            "getFloats"|"setFloats"|"floats"|"addFloat"|"addFloats"=>"floats",
            "getFlags"|"setFlags"|"flags"|"addFlag"|"addFlags"=>"flags",
            "getColors"|"setColors"|"colors"|"addColor"|"addColors"=>"colors",
            "getStrings"|"setStrings"|"strings"|"addString"|"addStrings"=>"strings",
            _=>return Ok(None),
        };
        let existing=self.field(this,key);
        if args.is_empty(){
            let copy=self.iterable_items(existing)?;
            return self.list(copy).map(Some);
        }
        let first=arg(args,0)?;
        if m.name.starts_with("set"){
            let values=self.iterable_items(first)?;
            let list=self.list(values)?;
            self.put(this,key,list)?;
            return Ok(Some(Value::Null));
        }
        if m.name.ends_with('s'){
            for item in self.iterable_items(first)?{self.add_element(existing,item,false)?;}
        }else{
            let item=match key{
                "floats"=>self.boxed("java/lang/Float",first)?,
                "flags"=>self.boxed("java/lang/Boolean",first)?,
                _=>first,
            };
            self.add_element(existing,item,false)?;
        }
        Ok(Some(this))
    }
}
