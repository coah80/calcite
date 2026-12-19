use crate::vm::{Execution,Member,Result,Value};

const RENDERER:&str="org/bukkit/map/MapRenderer";

pub(super) fn native(class:&str)->bool{class==RENDERER}

impl Execution<'_>{
    pub(super) fn map_renderer(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "<init>"=>{
                let contextual=args.first().is_some_and(|flag|flag.truth());
                self.put(this,"contextual",contextual.into())?;
                Value::Null
            }
            "isContextual"=>self.field(this,"contextual").truth().into(),
            "initialize"=>Value::Null,
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
