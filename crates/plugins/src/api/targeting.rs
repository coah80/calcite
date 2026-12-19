use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

pub(super) const CONDITIONS:&str="net/minecraft/world/entity/ai/targeting/TargetingConditions";

impl Execution<'_>{
    pub(super) fn targeting_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let result=match m.name{
            "forCombat"|"forNonCombat"=>{
                let conditions=self.allocate(CONDITIONS,Data::Empty)?;
                self.put(conditions,"isCombat",(m.name=="forCombat").into())?;
                self.put(conditions,"range",Value::Double(-1.))?;
                self.put(conditions,"checkLineOfSight",true.into())?;
                self.put(conditions,"testInvisible",true.into())?;
                conditions
            }
            "copy"=>self.copy_object(this,CONDITIONS)?,
            "range"=>{self.put(this,"range",arg(args,0)?)?;this}
            "ignoreLineOfSight"=>{self.put(this,"checkLineOfSight",false.into())?;this}
            "ignoreInvisibilityTesting"=>{self.put(this,"testInvisible",false.into())?;this}
            "selector"=>{self.put(this,"selector",arg(args,0)?)?;this}
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
