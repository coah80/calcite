use super::super::location::illegal;
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};

pub(in crate::api) const TRANSFORM:&str="org/bukkit/inventory/SmithingTransformRecipe";
pub(in crate::api) const TRIM:&str="org/bukkit/inventory/SmithingTrimRecipe";
pub(in crate::api) const SMITHING:&str="org/bukkit/inventory/SmithingRecipe";

pub(super) fn native(class:&str)->bool{
    matches!(class,TRANSFORM|TRIM|SMITHING)
}

impl Execution<'_>{
    pub(super) fn smithing_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match m.name{
            "<init>"=>{
                let transform=m.class==TRANSFORM;
                let names:&[&str]=if transform{&["key","result","template","base","addition"]}else{&["key","template","base","addition"]};
                if args.len()<names.len(){return Ok(None);}
                for (name,&value) in names.iter().zip(args){
                    if value==Value::Null&&*name!="result"{return Err(illegal(format!("smithing {name} cannot be null")));}
                    self.put(this,name,value)?;
                }
                let mut rest=&args[names.len()..];
                if !transform&&let Some((&pattern,tail))=rest.split_first()&&self.vm.heap.class(pattern).ok()!=Some("java/lang/Boolean")&&!matches!(pattern,Value::Int(_)){
                    self.put(this,"trimPattern",pattern)?;
                    rest=tail;
                }
                self.put(this,"copyDataComponents",rest.first().copied().unwrap_or(true.into()))?;
                Value::Null
            }
            "getKey"=>self.field(this,"key"),
            "getTemplate"|"getBase"|"getAddition"=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            "getTrimPattern"=>self.field(this,"trimPattern"),
            "getResult"=>{
                let result=self.field(this,"result");
                if result==Value::Null{self.item_value(crate::Item::empty())?}
                else{self.item_value(self.item_data(result)?.clone())?}
            }
            "willCopyDataComponents"|"willCopyNbt"=>self.field(this,"copyDataComponents").truth().into(),
            "setCopyDataComponents"|"setCopyNbt"=>{self.put(this,"copyDataComponents",first()?)?;Value::Null}
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
