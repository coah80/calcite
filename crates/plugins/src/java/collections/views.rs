use crate::vm::{Execution,Fault,Member,Result,Value};

fn stale()->Fault{
    Fault::new("java/util/ConcurrentModificationException","backing list changed")
}

#[derive(Clone,Copy)]
struct Slice{
    view:Value,
    parent:Value,
    start:usize,
    end:usize,
    expected:usize,
}

impl Execution<'_>{
    pub(super) fn list_view(&mut self,parent:Value,start:usize,end:usize,fixed:bool)->Result<Value>{
        let source=self.vm.heap.values(parent)?;
        let expected=source.len();
        let items=source.get(start..end).ok_or_else(super::index_error)?.to_vec();
        let view=self.list(items)?;
        self.put(view,"sliceParent",parent)?;
        self.put(view,"start",Value::Int(start as i32))?;
        self.put(view,"end",Value::Int(end as i32))?;
        self.put(view,"expected",Value::Int(expected as i32))?;
        if fixed||self.field(parent,"fixedSize").truth(){self.put(view,"fixedSize",true.into())?;}
        if self.field(parent,"immutable").truth(){self.put(view,"immutable",true.into())?;}
        Ok(view)
    }

    fn list_chain(&mut self,mut view:Value)->Result<Vec<Slice>>{
        let mut chain=Vec::new();
        loop{
            let parent=self.field(view,"sliceParent");
            if parent==Value::Null{break;}
            self.charge(1)?;
            if chain.len()>=256{return Err(Fault::invalid("too many nested list views"));}
            let start=self.field(view,"start").int()? as usize;
            let end=self.field(view,"end").int()? as usize;
            let expected=self.field(view,"expected").int()? as usize;
            if self.vm.heap.values(parent)?.len()!=expected{return Err(stale());}
            chain.push(Slice{view,parent,start,end,expected});
            view=parent;
        }
        for &Slice{view,parent,start,end,..} in chain.iter().rev(){
            self.charge(end.saturating_sub(start))?;
            let data=self.vm.heap.values(parent)?.get(start..end).ok_or_else(stale)?.to_vec();
            *self.vm.heap.values_mut(view)?=data;
        }
        Ok(chain)
    }

    pub(super) fn refresh_list(&mut self,view:Value)->Result<()>{
        if self.field(view,"sliceParent")!=Value::Null{self.list_chain(view)?;}
        Ok(())
    }

    pub(in crate::java) fn collections(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let source=match super::kind(m.class){
            "Collections"=>args.first().copied().unwrap_or_default(),
            "Iterator"|"ListIterator" if matches!(m.name,"add"|"set"|"remove")=>self.field(this,"source"),
            _=>this,
        };
        if source==Null||self.field(source,"sliceParent")==Null{return self.collection_operation(m,this,args);}
        let chain=self.list_chain(source)?;
        if self.field(source,"fixedSize").truth()&&matches!(m.name,"add"|"addAll"|"clear"|"remove"|"removeIf"|"removeAll"|"retainAll"|"addFirst"|"addLast"|"removeFirst"|"removeLast"){
            return Err(Fault::new("java/lang/UnsupportedOperationException","fixed size list"));
        }
        let value=self.collection_operation(m,this,args)?;
        for Slice{view,parent,start,end,expected} in chain{
            if self.vm.heap.values(parent)?.len()!=expected{return Err(stale());}
            let items=self.vm.heap.values(view)?;
            if self.vm.heap.values(parent)?.get(start..end)==Some(&items){break;}
            let size=items.len();
            let data=items.to_vec();
            self.vm.heap.reserve(size.saturating_sub(end-start)*size_of::<Value>())?;
            let target=self.vm.heap.values_mut(parent)?;
            target.splice(start..end,data);
            let len=target.len();
            self.put(view,"end",Int((start+size) as i32))?;
            self.put(view,"expected",Int(len as i32))?;
        }
        Ok(value)
    }
}
