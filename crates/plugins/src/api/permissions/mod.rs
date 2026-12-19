mod api;
mod attachments;
mod manager;
mod permissible;

pub(super) const BASE:&str="org/bukkit/permissions/PermissibleBase";

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::manifest::text;
use crate::vm::{Data,Execution,Fault,Result,Value};
use crate::{Plugins,Sender,Server};

pub(super) const PERMISSION:&str="org/bukkit/permissions/Permission";
const DEFAULT:&str="org/bukkit/permissions/PermissionDefault";
pub(super) const DEFAULTS:&str="org/bukkit/util/permissions/DefaultPermissions";
const ATTACHMENT:&str="org/bukkit/permissions/PermissionAttachment";
const INFO:&str="org/bukkit/permissions/PermissionAttachmentInfo";

#[derive(Clone,Copy,Debug,PartialEq)]
enum Policy {
    True,
    False,
    Op,
    NotOp,
}

impl Policy {
    fn parse(name:&str)->Option<Self>{
        match name.to_ascii_lowercase().as_str() {
            "true"|"yes"|"everyone"|"all"=>Some(Self::True),
            "false"|"no"|"none"=>Some(Self::False),
            "op"|"operator"|"isop"|"admin"|"isadmin"=>Some(Self::Op),
            "notop"|"not_op"|"not op"|"!op"|"!operator"|"nonop"|"!admin"|"notadmin"=>Some(Self::NotOp),
            _=>None,
        }
    }

    fn id(self)->&'static str {
        match self {Self::True=>"TRUE",Self::False=>"FALSE",Self::Op=>"OP",Self::NotOp=>"NOT_OP"}
    }

    fn applies(self,op:bool)->bool {
        match self {Self::True=>true,Self::False=>false,Self::Op=>op,Self::NotOp=>!op}
    }
}

struct Rule {
    owner:usize,
    object:Value,
    policy:Policy,
    children:Vec<(String,bool)>,
}

struct Attachment {
    owner:usize,
    sender:Sender,
    object:Value,
    expires:Option<u64>,
    values:Vec<(String,bool)>,
}

#[derive(Clone,Copy)]
struct Grant {
    value:bool,
    source:Value,
}

type Grants=BTreeMap<String,Grant>;

#[derive(Default)]
pub(super) struct Permissions {
    rules:BTreeMap<String,Rule>,
    defaults:[Grants;2],
    attachments:Vec<Attachment>,
    grants:HashMap<Sender,Grants>,
}

fn propagate(rules:&BTreeMap<String,Rule>,grants:&mut Grants, roots:impl IntoIterator<Item=(String,bool)>,source:Value) {
    let mut seen=HashSet::new();
    let mut pending=roots.into_iter().collect::<Vec<_>>();
    pending.reverse();
    while let Some((name,value))=pending.pop() {
        if !seen.insert((name.clone(),value)) {continue;}
        if let Some(rule)=rules.get(&name) {
            pending.extend(rule.children.iter().rev().map(|(child,positive)|(child.clone(),*positive==value)));
        }
        grants.insert(name,Grant{value,source});
    }
}

impl Permissions {
    pub fn remove(&mut self,owner:usize) {
        self.rules.retain(|_,rule|rule.owner!=owner);
        self.attachments.retain(|a|a.owner!=owner);
        self.rebuild();
    }

    pub fn disconnect(&mut self,id:u128) {
        let sender=Sender::Player(id);
        self.attachments.retain(|a|a.sender!=sender);
        self.grants.remove(&sender);
    }

    pub fn roots(&self,roots:&mut Vec<Value>){
        roots.extend(self.rules.values().map(|r|r.object));
        roots.extend(self.attachments.iter().map(|a|a.object));
    }

    fn rebuild(&mut self) {
        for op in [false,true] {
            let grants=&mut self.defaults[usize::from(op)];
            grants.clear();
            let defaults=self.rules.iter().filter(|(_,r)|r.policy.applies(op)).map(|(name,_)|(name.clone(),true));
            propagate(&self.rules,grants,defaults,Value::Null);
        }
        self.grants.clear();
        for attachment in &self.attachments {
            propagate(&self.rules,self.grants.entry(attachment.sender).or_default(),attachment.values.iter().cloned(),attachment.object);
        }
    }

    fn grant(&self,sender:Sender,op:bool,name:&str)->Option<Grant>{
        self.grants.get(&sender).and_then(|map|map.get(name)).or_else(||self.defaults[usize::from(op)].get(name)).copied()
    }

    fn policy(&self,name:&str)->Policy {
        self.rules.get(name).map_or(Policy::Op,|rule|rule.policy)
    }
}

impl Plugins {
    pub(super) fn is_operator(&self,server:&dyn Server,sender:Sender)->bool {
        match sender { Sender::Player(id)=>server.is_op(id),_=>true }
    }

    fn default_permission(&self,server:&dyn Server,sender:Sender,permission:&str)->bool {
        if permission.is_empty() {return true;}
        let op=self.is_operator(server,sender);
        let node=permission.to_ascii_lowercase();
        let permissions=&self.bindings.permissions;
        permissions.grant(sender,op,&node).map_or_else(||permissions.policy(&node).applies(op),|grant|grant.value)
    }
}

impl Execution<'_>{
    fn recalculate_permissions(&mut self) {
        self.vm.bindings.permissions.rebuild();
        self.refresh_commands();
    }

    fn make_permission(&mut self,object:Value,name:&str,description:Value,default:Value,children:Value)->Result<()> {
        let description=if description==Value::Null {self.vm.heap.intern("")?} else {description};
        let default=if default==Value::Null {self.enum_value(DEFAULT,"OP")?} else {default};
        let children=if children==Value::Null {self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?}else{children};
        self.object_mut(object)?.data=Data::Text(name.to_owned());
        self.put(object,"default",default)?;
        self.put(object,"description",description)?;
        self.put(object,"children",children)
    }

    fn permission_children(&mut self,object:Value)->Result<Vec<(Value,Value)>> {
        let map=self.field(object,"children");
        if let Ok(pairs)=self.pairs(map){return Ok(pairs.to_vec());}
        let entries=self.virtual_call(map,"entrySet","()Ljava/util/Set;",&[])?;
        let mut children=Vec::new();
        for entry in self.iterable_items(entries)?{
            let key=self.virtual_call(entry,"getKey","()Ljava/lang/Object;",&[])?;
            let value=self.virtual_call(entry,"getValue","()Ljava/lang/Object;",&[])?;
            children.push((key,value));
        }
        Ok(children)
    }

    fn insert_permission(&mut self,object:Value,update:bool)->Result<()> {
        let name=self.text(object)?.to_ascii_lowercase();
        let permissions=&self.vm.bindings.permissions;
        let owner=if let Some(rule)=permissions.rules.get(&name) {
            if !update {return Err(Fault::new("java/lang/IllegalArgumentException",format!("permission already defined: {name}")));}
            if rule.object!=object{return Ok(());}
            rule.owner
        }else if update {return Ok(())}else{self.principal};
        let policy=Policy::parse(self.text(self.field(object,"default"))?).ok_or_else(||Fault::invalid("invalid permission default"))?;
        let children=self.permission_children(object)?.into_iter().map(|(key,enabled)| {
            Ok((self.text(key)?.to_ascii_lowercase(),self.field(enabled,"value").truth()))
        }).collect::<Result<_>>()?;
        self.vm.bindings.permissions.rules.insert(name.clone(),Rule{owner,object,policy,children});
        self.update_manager_rule(&name,object,false)
    }

    pub(in crate::api) fn declared_permissions(&mut self,id:usize)->Result<Vec<Value>> {
        let metadata=&self.vm.plugins[id].info.metadata;
        let default=text(&metadata["default-permission"]).as_deref().and_then(Policy::parse).unwrap_or(Policy::Op);
        let Some(nodes)=metadata["permissions"].as_object() else {return Ok(Vec::new())};
        let mut pending=nodes.clone().into_iter().collect::<Vec<_>>();
        let mut declared=Vec::new();
        while let Some((name,details))=pending.pop() {
            let policy=text(&details["default"]).as_deref().and_then(Policy::parse).unwrap_or(default);
            let default=self.enum_value(DEFAULT,policy.id())?;
            let description=self.string(text(&details["description"]).unwrap_or_default())?;
            let mut children=Vec::new();
            if let Some(nodes)=details["children"].as_object() {
                for (child,details) in nodes {
                    if details.is_object(){ pending.push((child.clone(),details.clone())); }
                    let enabled=self.boxed("java/lang/Boolean",details.as_bool().unwrap_or(true).into())?;
                    children.push((self.string(child)?,enabled));
                }
            }else if let Some(nodes)=details["children"].as_array() {
                for child in nodes.iter().filter_map(text) {
                    let enabled=self.boxed("java/lang/Boolean",true.into())?;
                    children.push((self.string(child)?,enabled));
                }
            }
            let children=self.allocate("java/util/LinkedHashMap",Data::Map(children))?;
            let object=self.new_object(PERMISSION)?;
            self.make_permission(object,&name,description,default,children)?;
            declared.push(object);
        }
        Ok(declared)
    }

    pub(crate) fn register_permissions(&mut self)->Result<()> {
        for object in self.declared_permissions(self.owner)? {
            if self.vm.bindings.permissions.rules.contains_key(&self.text(object)?.to_ascii_lowercase()){continue;}
            self.insert_permission(object,false)?;
        }
        self.recalculate_permissions();
        Ok(())
    }
}
