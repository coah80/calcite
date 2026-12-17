use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Plugins,Server};
use super::{Attachment,Policy,ATTACHMENT,INFO,PERMISSION};

fn invalid()->Fault{
    Fault::new("java/lang/IllegalArgumentException","permission attachment is not registered")
}

impl Plugins {
    pub(in crate::api) fn expire_permissions(&mut self,server:&mut dyn Server,tick:u64){
        let expired=self.bindings.permissions.attachments.iter()
            .filter(|a|a.expires.is_some_and(|due|due<=tick)).map(|a|(a.owner,a.object)).collect::<Vec<_>>();
        for (id,object) in expired {
            self.attempt(Some(server),id,"permission removal",|exec|exec.remove_attachment(object));
        }
    }
}

impl Execution<'_> {
    fn remove_attachment(&mut self,object:Value)->Result<bool> {
        let list=&mut self.vm.bindings.permissions.attachments;
        let Some(index)=list.iter().position(|a|a.object==object) else{return Ok(false)};
        let owner=list.remove(index).owner;
        self.recalculate_permissions();
        let callback=self.field(object,"callback");
        if callback!=Value::Null {
            self.as_plugin(owner,|exec|exec.virtual_call(callback,"attachmentRemoved","(Lorg/bukkit/permissions/PermissionAttachment;)V",&[object]))?;
        }
        Ok(true)
    }

    fn set_attachment(&mut self,object:Value,key:Value,value:Option<Value>)->Result<()> {
        let name=self.text(key)?.to_ascii_lowercase();
        let record=self.vm.bindings.permissions.attachments.iter_mut().find(|a|a.object==object).ok_or_else(invalid)?;
        record.values.retain(|(k,_)|k!=&name);
        if let Some(value)=value {record.values.push((name,value.truth()));}
        self.recalculate_permissions();
        Ok(())
    }

    pub(super) fn attachment_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name) {
            (ATTACHMENT|INFO,"getPermissible")=>self.field(this,"permissible"),
            (INFO,"getPermission")=>self.field(this,"permission"),
            (INFO,"getAttachment")=>self.field(this,"attachment"),
            (INFO,"getValue")=>self.field(this,"value"),
            (ATTACHMENT,"getPlugin")=>self.field(this,"plugin"),
            (ATTACHMENT,"getRemovalCallback")=>self.field(this,"callback"),
            (ATTACHMENT,"setRemovalCallback")=>{self.put(this,"callback",first()?)?;Null}
            (ATTACHMENT,"setPermission"|"unsetPermission")=>{
                self.set_attachment(this,first()?,args.get(1).copied())?;
                Null
            }
            (ATTACHMENT,"getPermissions")=>{
                let entries=self.vm.bindings.permissions.attachments.iter().find(|a|a.object==this).ok_or_else(invalid)?.values.clone();
                let mut pairs=Vec::with_capacity(entries.len());
                for (name,value) in entries {
                    pairs.push((self.string(name)?,self.boxed("java/lang/Boolean",value.into())?));
                }
                self.allocate("java/util/LinkedHashMap",Data::Map(pairs))?
            }
            (ATTACHMENT,"remove")=>self.remove_attachment(this)?.into(),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    fn permission_entries(&mut self,this:Value,sender:crate::Sender,op:bool)->Result<Vec<(Value,Value)>>{
                let perms=&self.vm.bindings.permissions;
                let mut grants=perms.defaults[usize::from(op)].clone();
                if let Some(extra)=perms.grants.get(&sender){grants.extend(extra.clone());}
                let mut values=Vec::with_capacity(grants.len());
                for (permission,grant) in grants {
                    let info=self.new_object(INFO)?;
                    let key=self.string(permission)?;
                    self.put(info,"permissible",this)?;
                    self.put(info,"permission",key)?;
                    self.put(info,"attachment",grant.source)?;
                    self.put(info,"value",grant.value.into())?;
                    values.push((key,info));
                }
        Ok(values)
    }

    pub(in crate::api) fn permission_map(&mut self,base:Value,write:Option<Value>)->Result<Value>{
        if let Some(value)=write{self.put(base,"permissions",value)?;return Ok(value);}
        let map=self.field(base,"permissions");
        if map!=Value::Null{return Ok(map);}
        let actor=self.field(base,"opable");
        let entries=if let Some(sender)=self.as_sender(actor){
            let op=self.vm.is_operator(self.server()?,sender);
            self.permission_entries(actor,sender,op)?
        }else{Vec::new()};
        let map=self.allocate("java/util/HashMap",Data::Map(entries))?;
        self.put(base,"permissions",map)?;
        Ok(map)
    }

    pub(super) fn permissible_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Null;
        let sender=self.as_sender(this).ok_or_else(invalid)?;
        let first=||arg(args,0);
        let op=self.vm.is_operator(self.server()?,sender);
        let result=match m.name {
            "hasPermission"|"isPermissionSet"=>{
                let input=first()?;
                let name=self.text(input)?.to_ascii_lowercase();
                let grant=self.vm.bindings.permissions.grant(sender,op,&name);
                if m.name=="isPermissionSet" {grant.is_some().into()}
                else if let Some(grant)=grant {grant.value.into()}
                else if self.vm.heap.class(input)?==PERMISSION {
                    Policy::parse(self.text(self.field(input,"default"))?).is_some_and(|p|p.applies(op)).into()
                }else{self.vm.default_permission(self.server()?,sender,&name).into()}
            }
            "getEffectivePermissions"=>{
                let values=self.permission_entries(this,sender,op)?.into_iter().map(|(_,grant)|grant).collect();
                self.set(values)?
            }
            "addAttachment"=>{
                let plugin=first()?;
                let owner=self.module(plugin);
                if self.vm.plugins[owner].instance!=plugin || !self.vm.plugins[owner].enabled || self.principal!=owner {
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid permission attachment owner"));
                }
                let expires=if m.descriptor.contains("I)") {
                    let ticks=args.last().copied().ok_or_else(invalid)?.int()?.max(1);
                    Some(self.vm.bindings.scheduler.tick.saturating_add(ticks as u64))
                }else{None};
                let object=self.new_object(ATTACHMENT)?;
                self.put(object,"permissible",this)?;
                self.put(object,"plugin",plugin)?;
                self.vm.bindings.permissions.attachments.push(Attachment{owner,sender,object,expires,values:Vec::new()});
                if args.len()>=3 {self.set_attachment(object,args[1],Some(args[2]))?;}
                object
            }
            "removeAttachment"=>{
                if self.field(first()?,"permissible")!=this || !self.remove_attachment(first()?)? {return Err(invalid());}
                Null
            }
            "recalculatePermissions"=>{self.recalculate_permissions();Null}
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
