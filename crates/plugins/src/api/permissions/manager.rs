use crate::vm::{Data,Execution,Fault,Result,Value};
use super::super::SIMPLE_MANAGER;

const MAP:&str="java/util/LinkedHashMap";
const GET:&str="(Ljava/lang/Object;)Ljava/lang/Object;";
const PUT:&str="(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;";

impl Execution<'_>{
    pub(crate) fn manager_map(&mut self,manager:Value,name:&str,write:Option<Value>)->Result<Value>{
        let existing=self.field(manager,name);
        if let Some(map)=write{
            if !self.is_instance(map,"java/util/Map")?{return Err(Fault::new("java/lang/IllegalArgumentException","expected permission map"));}
            self.put(manager,name,map)?;
            return Ok(map);
        }
        if existing!=Value::Null{return Ok(existing);}
        let mut pairs=Vec::new();
        match name{
            "permissions"=>{
                let rules=self.vm.bindings.permissions.rules.iter().map(|(name,rule)|(name.clone(),rule.object)).collect::<Vec<_>>();
                for (name,value) in rules{pairs.push((self.string(name)?,value));}
            }
            "defaultPerms"|"defSubs"=>for op in [false,true]{
                let key=self.boxed("java/lang/Boolean",op.into())?;
                let value=if name=="defaultPerms"{
                    let values=self.vm.bindings.permissions.rules.values().filter(|rule|rule.policy.applies(op)).map(|rule|rule.object).collect();
                    self.set(values)?
                }else{self.allocate("java/util/WeakHashMap",Data::Map(Vec::new()))?};
                pairs.push((key,value));
            }
            "permSubs"=>(),
            _=>return Err(Fault::invalid("invalid permission map")),
        }
        let value=self.allocate(MAP,Data::Map(pairs))?;
        self.put(manager,name,value)?;
        Ok(value)
    }

    pub(super) fn update_manager_rule(&mut self,name:&str,object:Value,remove:bool)->Result<()>{
        let manager=self.named(SIMPLE_MANAGER,"plugins")?;
        let entries=self.field(manager,"permissions");
        let defaults=self.field(manager,"defaultPerms");
        if entries!=Value::Null{
            let key=self.string(name)?;
            if remove{self.virtual_call(entries,"remove",GET,&[key])?;}
            else{self.virtual_call(entries,"put",PUT,&[key,object])?;}
        }
        if defaults!=Value::Null{
            for op in [false,true]{
                let key=self.boxed("java/lang/Boolean",op.into())?;
                let set=self.virtual_call(defaults,"get",GET,&[key])?;
                if set==Value::Null{continue;}
                let include=!remove&&self.vm.bindings.permissions.rules.get(name).is_some_and(|r|r.policy.applies(op));
                self.virtual_call(set,if include{"add"}else{"remove"},"(Ljava/lang/Object;)Z",&[object])?;
            }
        }
        Ok(())
    }

    pub(super) fn subscribe(&mut self,manager:Value,name:&str,key:Value,who:Value)->Result<()>{
        let defaults=name.ends_with("DefaultPerms");
        let key=if defaults{self.boxed("java/lang/Boolean",key)?}else{self.string(self.text(key)?.to_ascii_lowercase())?};
        let entries=self.manager_map(manager,if defaults{"defSubs"}else{"permSubs"},None)?;
        let mut users=self.virtual_call(entries,"get",GET,&[key])?;
        if name.starts_with("unsubscribe"){
            if users!=Value::Null{
                self.virtual_call(users,"remove",GET,&[who])?;
                if !defaults&&self.virtual_call(users,"isEmpty","()Z",&[])?.truth(){self.virtual_call(entries,"remove",GET,&[key])?;}
            }
        }else{
            if users==Value::Null{
                users=self.allocate("java/util/WeakHashMap",Data::Map(Vec::new()))?;
                self.virtual_call(entries,"put",PUT,&[key,users])?;
            }
            let value=self.boxed("java/lang/Boolean",true.into())?;
            self.virtual_call(users,"put",PUT,&[who,value])?;
        }
        Ok(())
    }
}
