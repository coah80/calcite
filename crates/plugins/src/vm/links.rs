use std::hash::{BuildHasher,BuildHasherDefault,Hasher};
use std::sync::Arc;

use calcite_data::NameHasher;

use super::{Class,Execution,Member,Result,Value};

const SLOTS: usize = 32_768;
const RECEIVERS: usize = 4;
const MEMO: usize = 8_192;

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

struct Call{
    owner:usize,
    receiver:Option<Arc<str>>,
    exact:bool,
    arity:usize,
    target:Option<(Arc<Class>,usize,bool,bool)>,
}

impl Call{
    fn matches(&self,owner:usize,receiver:Option<&str>,exact:bool)->bool{
        self.owner==owner&&self.exact==exact&&self.receiver.as_deref()==receiver
    }
}

enum Link{
    Field{key:Box<str>,zero:Value,statics:Option<usize>},
    Calls(Vec<Call>),
}

struct Remembered<T>{
    hash:u64,
    owner:usize,
    parts:Box<[Box<str>]>,
    value:T,
}

struct Memo<T>{
    slots:Vec<Option<Remembered<T>>>,
}

impl<T> Default for Memo<T>{
    fn default()->Self{Self{slots:Vec::new()}}
}

impl<T:Clone> Memo<T>{
    fn hash(owner:usize,parts:&[&str])->u64{
        let mut hasher=BuildHasherDefault::<NameHasher>::default().build_hasher();
        hasher.write_usize(owner);
        for part in parts{
            hasher.write_usize(part.len());
            hasher.write(part.as_bytes());
        }
        hasher.finish()
    }

    fn get(&self,owner:usize,parts:&[&str])->Option<T>{
        let hash=Self::hash(owner,parts);
        let entry=self.slots.get(hash as usize&(MEMO-1))?.as_ref()?;
        (entry.hash==hash&&entry.owner==owner&&entry.parts.len()==parts.len()
            &&entry.parts.iter().zip(parts).all(|(stored,part)|&**stored==*part)).then(||entry.value.clone())
    }

    fn put(&mut self,owner:usize,parts:&[&str],value:T){
        if self.slots.is_empty(){self.slots.resize_with(MEMO,||None);}
        let hash=Self::hash(owner,parts);
        self.slots[hash as usize&(MEMO-1)]=Some(Remembered{hash,owner,parts:parts.iter().map(|&part|part.into()).collect(),value});
    }
}

#[derive(Default)]
pub(super) struct Links{
    slots:Vec<Option<(Site,Link)>>,
    resolved:Memo<Option<(Arc<Class>,usize)>>,
    ancestry:Memo<bool>,
}

impl Links{
    fn get(&self,site:Site)->Option<&Link>{
        let (key,value)=self.slots.get(site.slot())?.as_ref()?;
        (*key==site).then_some(value)
    }

    fn calls(&self,site:Site)->&[Call]{
        match self.get(site){
            Some(Link::Calls(calls))=>calls,
            _=>&[],
        }
    }

    fn insert(&mut self,site:Site,value:Link){
        if self.slots.is_empty(){self.slots.resize_with(SLOTS,||None);}
        self.slots[site.slot()]=Some((site,value));
    }

    fn remember(&mut self,site:Site,call:Call){
        if self.slots.is_empty(){self.slots.resize_with(SLOTS,||None);}
        let slot=&mut self.slots[site.slot()];
        if let Some((key,Link::Calls(calls)))=slot&&*key==site{
            calls.retain(|known|!known.matches(call.owner,call.receiver.as_deref(),call.exact));
            if calls.len()>=RECEIVERS{calls.remove(0);}
            calls.push(call);
            return;
        }
        *slot=Some((site,Link::Calls(vec![call])));
    }

    pub(super) fn arity(&self,site:Site,member:Member<'_>)->usize{
        self.calls(site).first().map_or_else(||member.arguments().count(),|call|call.arity)
    }

    pub(super) fn method(&self,site:Site,owner:usize,receiver:Option<&str>,exact:bool)->Option<ResolvedLink>{
        let call=self.calls(site).iter().find(|call|call.matches(owner,receiver,exact))?;
        Some(match &call.target{
            Some((target,method,..))=>ResolvedLink::Bytecode(Arc::clone(target),*method),
            None=>ResolvedLink::Native,
        })
    }

    pub(super) fn fast_bytecode_arity(&self,site:Site,exact:bool)->Option<usize>{
        self.calls(site).iter().find(|call|call.exact==exact&&matches!(call.target,Some((..,true)))).map(|call|call.arity)
    }

    pub(super) fn fast_bytecode(&self,site:Site,owner:usize,receiver:Option<&str>,exact:bool)->Option<(Arc<Class>,usize,bool)>{
        self.calls(site).iter().find(|call|call.matches(owner,receiver,exact)).and_then(|call|match &call.target{
            Some((target,method,is_void,true))=>Some((Arc::clone(target),*method,*is_void)),
            _=>None,
        })
    }

    pub(super) fn remember_method(&mut self,site:Site,owner:usize,receiver:Option<Arc<str>>,exact:bool,target:&Arc<Class>,method:usize,arity:usize,is_void:bool,plain:bool){
        self.remember(site,Call{owner,receiver,exact,arity,target:Some((Arc::clone(target),method,is_void,plain))});
    }

    pub(super) fn remember_native(&mut self,site:Site,owner:usize,receiver:Option<Arc<str>>,exact:bool,arity:usize){
        self.remember(site,Call{owner,receiver,exact,arity,target:None});
    }

    pub(super) fn remember_field(&mut self,site:Site,key:&str,descriptor:&str,statics:Option<usize>){
        if key.len()<=512{
            self.insert(site,Link::Field{key:key.into(),zero:Value::zero(descriptor),statics});
        }
    }

    pub(super) fn resolved(&self,owner:usize,parts:&[&str])->Option<Option<(Arc<Class>,usize)>>{
        self.resolved.get(owner,parts)
    }

    pub(super) fn remember_resolved(&mut self,owner:usize,parts:&[&str],target:Option<(Arc<Class>,usize)>){
        self.resolved.put(owner,parts,target);
    }

    pub(super) fn ancestry(&self,owner:usize,parts:&[&str])->Option<bool>{
        self.ancestry.get(owner,parts)
    }

    pub(super) fn remember_ancestry(&mut self,owner:usize,parts:&[&str],assignable:bool){
        self.ancestry.put(owner,parts,assignable);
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
