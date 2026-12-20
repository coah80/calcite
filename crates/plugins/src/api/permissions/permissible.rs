use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{Plugins,Sender,Server};
use super::BASE;

impl Plugins{
    pub fn permission(&mut self,server:&mut dyn Server,sender:Sender,permission:&str)->bool{
        self.permission_or(server,sender,permission,None)
    }

    pub fn vanilla_permission(&mut self, server:&mut dyn Server, id:u128, name:&str, fallback:bool)->bool {
        self.permission_or(server,Sender::Player(id),&format!("minecraft.command.{name}"),Some(fallback))
    }

    fn permission_or(&mut self,server:&mut dyn Server,sender:Sender,permission:&str,fallback:Option<bool>)->bool{
        let provider=match sender{
            Sender::Player(id)=>self.bindings.senders.get(&id).and_then(|&player|self.heap.object(player).ok())
                .and_then(|p|p.get("perm")).and_then(|p|self.heap.object(p).ok()).filter(|p|&*p.class!=BASE).map(|p|p.owner),
            _=>None,
        };
        if let Some(owner)=provider{
            self.attempt(Some(server),owner,"permission check",|exec|{
                if let (Some(default), Sender::Player(id)) = (fallback,sender) {
                    let provider = exec.field(exec.vm.bindings.senders[&id],"perm");
                    let key = exec.string(permission)?;
                    if exec.injected_permission(provider,"isPermissionSet","(Ljava/lang/String;)Z",&[key])?
                        .is_some_and(|set| !set.truth()) {
                        return Ok(default);
                    }
                }
                exec.allowed(sender,permission)
            }).unwrap_or(false)
        }else if let Some(default)=fallback{
            self.bindings.permissions.grant(sender,self.is_operator(server,sender),permission)
                .map_or(default,|grant|grant.value)
        }else{
            self.default_permission(server,sender,permission)
        }
    }
}

impl Execution<'_>{
    pub(in crate::api) fn player_permissible(&mut self,player:Value,write:Option<Value>)->Result<Value>{
        let Some(sender@Sender::Player(_))=self.as_sender(player) else{return Err(Fault::new("java/lang/IllegalArgumentException","expected a player"))};
        if let Some(perm)=write{
            if perm!=Value::Null&&!self.is_instance(perm,BASE)?{return Err(Fault::new("java/lang/IllegalArgumentException","invalid permissible"));}
            self.put(player,"perm",perm)?;
            self.refresh_commands();
            return Ok(perm);
        }
        let perm=self.field(player,"perm");
        if perm!=Value::Null{return Ok(perm);}
        let base=self.new_object(BASE)?;
        let entries=self.vm.bindings.permissions.attachments.iter().filter(|a|a.sender==sender).map(|a|a.object).collect();
        self.initialize_permissible(base,player,entries)?;
        self.put(player,"perm",base)?;
        Ok(base)
    }

    fn initialize_permissible(&mut self,base:Value,player:Value,entries:Vec<Value>)->Result<()>{
        self.put(base,"opable",player)?;
        let attachments=self.list(entries)?;
        self.put(base,"attachments",attachments)
    }

    pub(in crate::api) fn allowed(&mut self,sender:Sender,node:&str)->Result<bool>{
        if node.is_empty(){return Ok(true);}
        if let Sender::Player(id)=sender && let Some(&player)=self.vm.bindings.senders.get(&id){
            let provider=self.field(player,"perm");
            if provider!=Value::Null && self.vm.heap.class(provider)?!=BASE{
                let name=self.string(node)?;
                if let Some(value)=self.injected_permission(provider,"hasPermission","(Ljava/lang/String;)Z",&[name])?{
                    return Ok(value.truth());
                }
            }
        }
        Ok(self.vm.default_permission(self.server()?,sender,node))
    }

    fn injected_permission(&mut self,provider:Value,name:&str,descriptor:&str,args:&[Value])->Result<Option<Value>>{
        let owner=self.object(provider)?.owner;
        if !self.vm.plugins[owner].enabled{return Ok(None);}
        self.as_plugin(owner,|exec|exec.override_call(provider,name,descriptor,args))
    }

    pub(super) fn route_permission(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==BASE{
            if m.name=="<init>"{
                self.initialize_permissible(this,arg(args,0)?,Vec::new())?;
                return Ok(Some(Value::Null));
            }
            if m.name=="clearPermissions"{
                let operator=self.field(this,"opable");
                if let Some(sender)=self.as_sender(operator) && self.field(operator,"perm")==this {
                    let attachments=self.field(this,"attachments");
                    let keep=self.vm.heap.values(attachments)?.to_vec();
                    self.vm.bindings.permissions.attachments.retain(|a|a.sender!=sender||keep.contains(&a.object));
                    self.recalculate_permissions();
                }
                return Ok(Some(Value::Null));
            }
            let operator=self.field(this,"opable");
            if matches!(m.name,"isOp"|"setOp"){
                if operator==Value::Null && m.name=="isOp"{return Ok(Some(false.into()));}
                return self.virtual_call(operator,m.name,m.descriptor,args).map(Some);
            }
            return self.permissible_api(m,operator,args)
        }
        let provider=self.field(this,"perm");
        if provider!=Value::Null&&self.vm.heap.class(provider)?!=BASE &&
            let Some(value)=self.injected_permission(provider,m.name,m.descriptor,args)?{return Ok(Some(value));}
        self.permissible_api(m,this,args)
    }
}
