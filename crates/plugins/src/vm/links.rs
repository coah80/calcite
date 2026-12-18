use std::sync::Arc;

use super::{Class,Execution,Member,Result,Value};

const SLOTS: usize = 32_768;

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) struct Site{
    caller:usize,
    index:u16,
}

impl Site{
    pub(super) fn new(caller:&Class,index:u16)->Self{
        Self{caller:caller.slot,index}
    }

    fn slot(self)->usize{
        self.caller.wrapping_mul(0x9e3779b1).wrapping_add(usize::from(self.index))&(SLOTS-1)
    }
}

pub(super) enum ResolvedLink{
    Bytecode(Arc<Class>,usize),
    Native,
}

enum Link{
    Field{key:Box<str>,zero:Value,statics:Option<usize>},
    Method{owner:usize,receiver:Option<Arc<str>>,exact:bool,target:Arc<Class>,method:usize,arity:usize,is_void:bool,plain:bool},
    Native{owner:usize,receiver:Option<Arc<str>>,exact:bool,arity:usize},
}

#[derive(Default)]
pub(super) struct Links{
    slots:Vec<Option<(Site,Link)>>,
}

impl Links{
    fn get(&self,site:Site)->Option<&Link>{
        let (key,value)=self.slots.get(site.slot())?.as_ref()?;
        (*key==site).then_some(value)
    }

    fn insert(&mut self,site:Site,value:Link){
        if self.slots.is_empty(){self.slots.resize_with(SLOTS,||None);}
        self.slots[site.slot()]=Some((site,value));
    }

    pub(super) fn arity(&self,site:Site,member:Member<'_>)->usize{
        match self.get(site){
            Some(Link::Method{arity,..}|Link::Native{arity,..})=>*arity,
            _=>member.arguments().count(),
        }
    }

    pub(super) fn method(&self,site:Site,owner:usize,receiver:Option<&str>,exact:bool)->Option<ResolvedLink>{
        match self.get(site)?{
            Link::Method{owner:loader,receiver:ty,exact:e,target,method,..}
                if *loader==owner&&*e==exact&&ty.as_deref()==receiver=>Some(ResolvedLink::Bytecode(target.clone(),*method)),
            Link::Native{owner:loader,receiver:ty,exact:e,..}
                if *loader==owner&&*e==exact&&ty.as_deref()==receiver=>Some(ResolvedLink::Native),
            _=>None,
        }
    }

    pub(super) fn fast_bytecode_arity(&self,site:Site,exact:bool)->Option<usize>{
        match self.get(site){
            Some(Link::Method{exact:e,arity,plain:true,..}) if *e==exact=>Some(*arity),
            _=>None,
        }
    }

    pub(super) fn fast_bytecode(&self,site:Site,owner:usize,receiver:Option<&str>,exact:bool)->Option<(Arc<Class>,usize,bool)>{
        match self.get(site)?{
            Link::Method{owner:loader,receiver:ty,exact:e,target,method,is_void,plain:true,..}
                if *loader==owner&&*e==exact&&ty.as_deref()==receiver=>Some((Arc::clone(target),*method,*is_void)),
            _=>None,
        }
    }

    pub(super) fn remember_method(&mut self,site:Site,owner:usize,receiver:Option<Arc<str>>,exact:bool,target:&Arc<Class>,method:usize,arity:usize,is_void:bool,plain:bool){
        self.insert(site,Link::Method{owner,receiver,exact,target:target.clone(),method,arity,is_void,plain});
    }

    pub(super) fn remember_native(&mut self,site:Site,owner:usize,receiver:Option<Arc<str>>,exact:bool,arity:usize){
        self.insert(site,Link::Native{owner,receiver,exact,arity});
    }

    pub(super) fn remember_field(&mut self,site:Site,key:&str,descriptor:&str,statics:Option<usize>){
        if key.len()<=512{
            self.insert(site,Link::Field{key:key.into(),zero:Value::zero(descriptor),statics});
        }
    }
}

impl Execution<'_>{
    pub(super) fn linked_field(&mut self,site:Site,receiver:Option<Value>,write:Option<Value>)->Option<Result<Value>>{
        let classes=&mut self.vm.classes;
        let Link::Field{key,zero,statics}=classes.links.get(site)? else{return None};
        match (receiver,*statics){
            (None,Some(slot))=>{
                let fields=&mut classes.runtime[slot].statics;
                if let Some(value)=write{fields.insert(key.to_string(),value);}
                Some(Ok(fields.get(key.as_ref()).copied().unwrap_or(*zero)))
            }
            (Some(object),None)=>{
                let heap=&mut self.vm.heap;
                Some(match write{
                    Some(value)=>heap.put(object,key,value).map(|_|value),
                    None=>heap.object(object).map(|obj|obj.get(key).unwrap_or(*zero)),
                })
            }
            _=>None,
        }
    }
}
