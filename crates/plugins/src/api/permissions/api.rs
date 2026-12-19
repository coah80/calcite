use crate::api::MANAGER;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use super::{ATTACHMENT,DEFAULT,DEFAULTS,INFO,PERMISSION,Policy};

impl Execution<'_>{
    fn get_permission(&self,name:&str)->Value {
        self.vm.bindings.permissions.rules.get(&name.to_ascii_lowercase()).map_or(Value::Null,|rule|rule.object)
    }

    fn define_permission(&mut self,object:Value,m:Member<'_>,args:&[Value])->Result<Option<Value>> {
        let name=self.text(arg(args,0)?)?.to_owned();
        let (mut description,mut default,mut children,mut parent)=(Value::Null,Value::Null,Value::Null,Value::Null);
        for (kind,value) in m.arguments().zip(args.iter().copied()).skip(1) {
            match kind {
                "Ljava/lang/String;"=>description=value,
                "Ljava/util/Map;"=>children=value,
                "Lorg/bukkit/permissions/PermissionDefault;"=>default=value,
                "Lorg/bukkit/permissions/Permission;"=>parent=value,
                _=>return Ok(None),
            }
        }
        self.make_permission(object,&name,description,default,children)?;
        Ok(Some(parent))
    }

    fn add_permission_child(&mut self,parent:Value,child:Value,enabled:Value)->Result<()> {
        let key=self.string(self.text(child)?.to_owned())?;
        let value=self.boxed("java/lang/Boolean",enabled)?;
        self.virtual_call(self.field(parent,"children"),"put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[key,value])?;
        self.insert_permission(parent,true)
    }

    pub(in crate::api) fn permissions_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Null;
        let first=||arg(args,0);
        let manager=m.class==MANAGER;
        let result=match (m.class,m.name) {
            (DEFAULT,"getByName")=>{
                if let Some(policy)=Policy::parse(self.text(first()?)?){self.enum_value(DEFAULT,policy.id())?}else{Null}
            }
            (DEFAULT,"getValue")=>Policy::parse(self.text(this)?).is_some_and(|p|p.applies(args[0].truth())).into(),
            (PERMISSION,"<init>")=>{
                if self.define_permission(this,m,args)?.is_none(){return Ok(None);}
                Null
            }
            (DEFAULTS,"registerPermission")=>{
                let (permission,parent)=if m.arguments().next()==Some("Lorg/bukkit/permissions/Permission;"){
                    (first()?,if m.arguments().nth(1)==Some("Lorg/bukkit/permissions/Permission;"){arg(args,1)?}else{Null})
                }else{
                    let permission=self.new_object(PERMISSION)?;
                    let Some(parent)=self.define_permission(permission,m,args)? else{return Ok(None)};
                    (permission,parent)
                };
                if parent!=Null{self.add_permission_child(parent,permission,Value::Int(1))?;}
                let existing=self.get_permission(self.text(permission)?);
                if existing!=Null{existing}else{
                    self.insert_permission(permission,false)?;
                    self.recalculate_permissions();
                    permission
                }
            }
            (PERMISSION,"getName")=>self.string(self.text(this)?.to_owned())?,
            (PERMISSION,"getDefault"|"getDescription"|"getChildren")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (PERMISSION,"setDescription")=>{self.put(this,"description",first()?)?;Null}
            (PERMISSION,"addParent")=>{
                let input=first()?;
                let parent=if self.is_instance(input,PERMISSION)? {input}else{
                    let name=self.text(input)?.to_owned();
                    let parent=self.get_permission(&name);
                    if parent!=Null{parent}else{
                        let parent=self.new_object(PERMISSION)?;
                        self.make_permission(parent,&name,Null,Null,Null)?;
                        self.insert_permission(parent,false)?;
                        parent
                    }
                };
                self.add_permission_child(parent,this,arg(args,1)?)?;
                self.recalculate_permissions();
                if m.result()=="V"{Null}else{parent}
            }
            (PERMISSION,"setDefault"|"recalculatePermissibles")|(MANAGER,"recalculatePermissionDefaults")=>{
                let object=if manager {first()?}else{this};
                if m.name=="setDefault" {
                    if first()?==Null{return Err(Fault::new("java/lang/IllegalArgumentException","missing default"));}
                    self.put(object,"default",first()?)?;
                }
                self.insert_permission(object,true)?;
                self.recalculate_permissions();
                Null
            }
            (MANAGER,"subscribeToPermission"|"unsubscribeFromPermission"|"subscribeToDefaultPerms"|"unsubscribeFromDefaultPerms")=>{
                self.subscribe(this,m.name,first()?,arg(args,1)?)?;
                Null
            }
            (MANAGER,"getPermission")=>self.get_permission(self.text(first()?)?),
            (MANAGER,"getPermissions"|"getDefaultPermissions")=>{
                let values=self.vm.bindings.permissions.rules.values()
                    .filter(|rule|args.first().is_none_or(|op|rule.policy.applies(op.truth())))
                    .map(|rule|rule.object).collect();
                self.set(values)?
            }
            (MANAGER,"addPermission"|"addPermissions")=>{
                let permissions=if m.name=="addPermissions"{self.iterable_items(first()?)?}else{vec![first()?]};
                for permission in permissions{self.insert_permission(permission,false)?;}
                self.recalculate_permissions();
                Null
            }
            (MANAGER,"removePermission")=>{
                let name=self.text(first()?)?.to_ascii_lowercase();
                if let Some(rule)=self.vm.bindings.permissions.rules.remove(&name){
                    self.update_manager_rule(&name,rule.object,true)?;
                }
                self.recalculate_permissions();
                Null
            }
            (PERMISSION,"getPermissibles")|(MANAGER,"getPermissionSubscriptions"|"getDefaultPermSubscriptions")=>{
                let mut users=Vec::new();
                for (&id,&object) in &self.vm.bindings.senders {
                    let op=self.server()?.is_op(id);
                    let subscribed=if m.name=="getDefaultPermSubscriptions" {first()?.truth()==op}
                    else {
                        let name=self.text(if manager{first()?}else{this})?.to_ascii_lowercase();
                        self.vm.bindings.permissions.grant(crate::Sender::Player(id),op,&name).is_some()
                    };
                    if subscribed{users.push(object);}
                }
                self.set(users)?
            }
            (super::BASE,_)=>return self.route_permission(m,this,args),
            (ATTACHMENT|INFO,_)=>return self.attachment_api(m,this,args),
            (_, "isPermissionSet"|"hasPermission"|"getEffectivePermissions"|"addAttachment"|"removeAttachment"|"recalculatePermissions")
                if self.as_sender(this).is_some() =>return self.route_permission(m,this,args),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
