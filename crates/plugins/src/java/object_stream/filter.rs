use super::{State, arg};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const CONFIG:&str="java/io/ObjectInputFilter$Config";
pub(super) const GLOBAL:&str="java/io/ObjectInputFilter$Config$Global";
const LIMITS:[&str;4]=["maxdepth","maxrefs","maxbytes","maxarray"];

fn illegal(reason:String)->Fault{
    Fault::new("java/lang/IllegalArgumentException",reason)
}

fn rules(pattern:&str)->impl Iterator<Item=&str>{
    pattern.split(';').map(str::trim).filter(|rule|!rule.is_empty())
}

fn validate(pattern:&str)->Result<()>{
    for rule in rules(pattern){
        if let Some((name,value))=rule.split_once('='){
            if !LIMITS.contains(&name){return Err(illegal(format!("unknown limit: {name}")));}
            value.parse::<u64>().map_err(|_|illegal(format!("invalid limit: {rule}")))?;
        }else if rule.trim_start_matches('!').is_empty(){
            return Err(illegal(format!("class or package missing in: {pattern}")));
        }
    }
    Ok(())
}

fn class_matches(rule:&str,class:&str)->bool{
    let rule=match rule.split_once('/'){
        Some((module,rest))=>{
            if module!="java.base"||!class.starts_with("java."){return false;}
            rest
        }
        None=>rule
    };
    if let Some(package)=rule.strip_suffix("**"){
        class.starts_with(package)
    }else if let Some(package)=rule.strip_suffix(".*"){
        class.rsplit_once('.').is_some_and(|(owner,_)|owner==package)
    }else if let Some(prefix)=rule.strip_suffix('*'){
        class.starts_with(prefix)
    }else{class==rule}
}

impl State{
    pub(super) fn admit(&self,class:&str,array:Option<usize>,depth:usize)->Result<()>{
        let Some(pattern)=&self.filter else{return Ok(())};
        let reject=||Fault::new("java/io/InvalidClassException",format!("filter status: REJECTED {class}"));
        let mut element=class;
        while let Some(component)=element.strip_prefix('['){element=component;}
        let element=if class.starts_with('['){element.strip_prefix('L').and_then(|name|name.strip_suffix(';'))}else{Some(class)};
        let mut decided=false;
        for rule in rules(pattern){
            if let Some((name,value))=rule.split_once('='){
                let limit=value.parse::<u64>().unwrap_or(u64::MAX);
                let actual=match name{
                    "maxdepth"=>depth,
                    "maxrefs"=>self.refs.len(),
                    "maxbytes"=>self.pos,
                    _=>array.unwrap_or_default(),
                } as u64;
                if actual>limit{return Err(reject());}
                continue;
            }
            let Some(element)=element.filter(|_|!decided) else{continue};
            let (deny,rule)=rule.strip_prefix('!').map_or((false,rule),|rule|(true,rule));
            if class_matches(rule,element){
                if deny{return Err(reject());}
                decided=true;
            }
        }
        Ok(())
    }

    pub(super) fn set_filter(&mut self,exec:&mut Execution<'_>,stream:Value,filter:Value)->Result<()>{
        if self.filter.is_some(){
            return Err(Fault::new("java/lang/IllegalStateException","filter can not be set more than once"));
        }
        if !self.refs.is_empty(){
            return Err(Fault::new("java/lang/IllegalStateException","filter can not be set after an object has been read"));
        }
        if filter==Value::Null{return Ok(());}
        if exec.vm.heap.class(filter)?!=GLOBAL{
            return Err(Fault::new("java/lang/UnsupportedOperationException","only pattern-based ObjectInputFilters are supported"));
        }
        self.filter=Some(exec.text(filter)?.to_owned());
        exec.put(stream,"serialFilter",filter)
    }
}

impl Execution<'_>{
    pub(super) fn input_filter(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        match m.name{
            "createFilter"=>{
                let pattern=self.text(arg(args,0)?)?.to_owned();
                validate(&pattern)?;
                self.allocate(GLOBAL,Data::Text(pattern)).map(Some)
            }
            _=>Ok(None)
        }
    }
}
