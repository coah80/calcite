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
    fn primitive_component(&self,parent:Value)->Result<Option<(&'static str,&'static str)>>{
        let class=self.vm.heap.class(parent)?;
        Ok(crate::java::PRIMITIVES.iter().find_map(|&(_,desc,wrapper)|{
            (class.strip_prefix('[')==Some(desc)).then_some((desc,wrapper))
        }))
    }

    fn slice_items(&mut self,parent:Value,start:usize,end:usize)->Result<Vec<Value>>{
        if let Some((_,wrapper))=self.primitive_component(parent)?{
            self.charge(end.saturating_sub(start))?;
            return (start..end).map(|i|{
                let value=self.object(parent)?.data.array_get(i)?;
                self.boxed(wrapper,value)
            }).collect();
        }
        Ok(self.vm.heap.values(parent)?.get(start..end).ok_or_else(super::index_error)?.to_vec())
    }

    pub(in crate::java) fn list_view(&mut self,parent:Value,start:usize,end:usize,fixed:bool)->Result<Value>{
        self.sequence_view(parent,start,end,fixed,"java/util/ArrayList")
    }

    fn sequence_view(&mut self,parent:Value,start:usize,end:usize,fixed:bool,kind:&str)->Result<Value>{
        let expected=self.object(parent)?.data.array_len()?;
        let items=self.slice_items(parent,start,end)?;
        let view=self.allocate(kind,crate::vm::Data::Values(items))?;
        self.put(view,"sliceParent",parent)?;
        self.put(view,"start",Value::Int(start as i32))?;
        self.put(view,"end",Value::Int(end as i32))?;
        self.put(view,"expected",Value::Int(expected as i32))?;
        if fixed||self.field(parent,"fixedSize").truth(){self.put(view,"fixedSize",true.into())?;}
        if self.field(parent,"immutable").truth(){self.put(view,"immutable",true.into())?;}
        Ok(view)
    }

    pub(in crate::java) fn reversed_list(&mut self,list:Value)->Result<Value>{
        if self.field(list,"reversed").truth(){return Ok(self.field(list,"sliceParent"));}
        self.reversed_view(list,"java/util/ArrayList")
    }

    pub(super) fn reversed_view(&mut self,list:Value,kind:&str)->Result<Value>{
        self.refresh_list(list)?;
        let size=self.vm.heap.values(list)?.len();
        let view=self.sequence_view(list,0,size,false,kind)?;
        self.vm.heap.values_mut(view)?.reverse();
        self.put(view,"reversed",true.into())?;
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
            if !self.field(view,"reversed").truth()&&self.object(parent)?.data.array_len()?!=expected{return Err(stale());}
            chain.push(Slice{view,parent,start,end,expected});
            view=parent;
        }
        for slice in chain.iter_mut().rev(){
            let Slice{view,parent,start,..}=*slice;
            let reverse=self.field(view,"reversed").truth();
            if reverse{
                slice.end=self.object(parent)?.data.array_len()?;
                slice.expected=slice.end;
            }
            self.charge(slice.end.saturating_sub(start))?;
            let mut data=self.slice_items(parent,start,slice.end)?;
            if reverse{data.reverse();}
            *self.vm.heap.values_mut(view)?=data;
        }
        Ok(chain)
    }

    pub(super) fn refresh_list(&mut self,view:Value)->Result<()>{
        if let Value::Int(mode)=self.field(view,"mapView"){self.refresh_map_view(view,self.field(view,"map"),mode)?;}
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
        if self.field(source,"rangeSource")!=Null&&self.vm.heap.values(source).is_ok(){
            self.sync_range_map(source,false)?;
            let value=self.collection_operation(m,this,args)?;
            if matches!(m.name,"add"|"remove"|"clear"|"addAll"|"removeAll"|"retainAll"|"removeIf"|"pollFirst"|"pollLast"){self.sync_range_map(source,true)?;}
            return Ok(value);
        }
        if source==Null||self.field(source,"sliceParent")==Null{return self.collection_operation(m,this,args);}
        let chain=self.list_chain(source)?;
        if self.field(source,"fixedSize").truth()&&matches!(m.name,"add"|"addAll"|"clear"|"remove"|"removeRange"|"removeIf"|"removeAll"|"retainAll"|"addFirst"|"addLast"|"removeFirst"|"removeLast"){
            return Err(Fault::new("java/lang/UnsupportedOperationException","fixed size list"));
        }
        let value=self.collection_operation(m,this,args)?;
        for Slice{view,parent,start,end,expected} in chain{
            if self.object(parent)?.data.array_len()?!=expected{return Err(stale());}
            if let Some((desc,wrapper))=self.primitive_component(parent)?{
                let items=self.vm.heap.values(view)?.into_owned();
                if items.len()!=end-start{return Err(stale());}
                for &item in &items{
                    if item==Null{return Err(Fault::null());}
                    if self.vm.heap.class(item)?!=wrapper{return Err(Fault::new("java/lang/ClassCastException",wrapper));}
                }
                for (i,item) in (start..end).zip(items){
                    let raw=self.adapt(item,desc)?;
                    self.object_mut(parent)?.data.array_set(i,raw)?;
                }
                break;
            }
            let mut data=self.vm.heap.values(view)?.into_owned();
            if self.field(view,"reversed").truth(){data.reverse();}
            if self.vm.heap.values(parent)?.get(start..end)==Some(&data){break;}
            let size=data.len();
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

impl Execution<'_>{
    pub(super) fn range_map(&mut self,parent:Value,method:&str,args:&[Value])->Result<Value>{
        use Value::Null;
        let root=self.field(parent,"rangeSource");
        let root=if root==Null{parent}else{root};
        let view=if method.ends_with("Set"){self.allocate("java/util/TreeSet",crate::vm::Data::Values(Vec::new()))?}
            else{self.allocate("java/util/TreeMap",crate::vm::Data::Map(Vec::new()))?};
        self.put(view,"rangeSource",root)?;
        self.put(view,"comparator",self.field(root,"comparator"))?;
        if self.field(parent,"immutable").truth(){self.put(view,"immutable",true.into())?;}
        for (lower,key,flag) in [(true,"lower","lowerInclusive"),(false,"upper","upperInclusive")]{
            let inherited=if lower{method.starts_with("head")}else{method.starts_with("tail")};
            let (bound,inclusive)=if inherited{(self.field(parent,key),self.field(parent,flag).truth())}else{
                let i=if lower||method.starts_with("head"){0}else{args.len()/2};
                let explicit=args.len()==if method.starts_with("sub"){4}else{2};
                let bound=crate::java::arg(args,i)?;
                let inclusive=if explicit{crate::java::arg(args,i+1)?.truth()}else{lower};
                if bound==Null{return Err(Fault::null());}
                self.range_check(parent,bound,inclusive)?;
                (bound,inclusive)
            };
            self.put(view,key,bound)?;
            self.put(view,flag,inclusive.into())?;
        }
        let lower=self.field(view,"lower");
        let upper=self.field(view,"upper");
        if lower!=Null&&upper!=Null&&self.order(self.field(view,"comparator"),lower,upper)?.is_gt(){
            return Err(Fault::new("java/lang/IllegalArgumentException","reversed map bounds"));
        }
        self.sync_range_map(view,false)?;
        Ok(view)
    }

    fn range_check(&mut self,view:Value,key:Value,inclusive:bool)->Result<()>{
        for (lower,bound,flag) in [(true,"lower","lowerInclusive"),(false,"upper","upperInclusive")]{
            let limit=self.field(view,bound);
            if limit==Value::Null{continue;}
            let comparison=self.order(self.field(view,"comparator"),key,limit)?;
            if comparison.is_eq()&&inclusive&&!self.field(view,flag).truth()||comparison.is_lt()&&lower||comparison.is_gt()&&!lower{
                return Err(Fault::new("java/lang/IllegalArgumentException","key outside map range"));
            }
        }
        Ok(())
    }

    pub(super) fn sync_range_map(&mut self,view:Value,write:bool)->Result<()>{
        let root=self.field(view,"rangeSource");
        let lower_after=!self.field(view,"lowerInclusive").truth();
        let upper_after=self.field(view,"upperInclusive").truth();
        let set=self.vm.heap.values(root).is_ok();
        let length=if set{self.vm.heap.values(root)?.len()}else{self.pairs(root)?.len()};
        let mut bound=|key:&str,after:bool,default:usize|->Result<usize>{
            let value=self.field(view,key);
            if value==Value::Null{return Ok(default);}
            Ok(match self.ordered_index(root,value)?{Ok(i)=>i+usize::from(after),Err(i)=>i})
        };
        let start=bound("lower",lower_after,0)?;
        let end=bound("upper",upper_after,length)?.max(start);
        if set{
            let (source,target)=if write{(view,root)}else{(root,view)};
            let values=self.vm.heap.values(source)?;
            let items=if write{values.into_owned()}else{values[start..end].to_vec()};
            if write&&let (Some(&first),Some(&last))=(items.first(),items.last()){
                self.range_check(view,first,true)?;
                self.range_check(view,last,true)?;
            }
            let range=if write{start..end}else{0..self.vm.heap.values(view)?.len()};
            self.vm.heap.reserve(items.len().saturating_sub(range.len())*size_of::<Value>())?;
            self.vm.heap.values_mut(target)?.splice(range,items);
        }else if write{
            let items=self.pairs(view)?.to_vec();
            if let (Some(&(first,_)),Some(&(last,_)))=(items.first(),items.last()){
                self.range_check(view,first,true)?;
                self.range_check(view,last,true)?;
            }
            self.vm.heap.reserve(items.len().saturating_sub(end-start)*size_of::<(Value,Value)>())?;
            self.pairs_mut(root)?.splice(start..end,items);
        }else{
            self.charge(end-start)?;
            self.vm.heap.reserve((end-start).saturating_sub(self.pairs(view)?.len())*size_of::<(Value,Value)>())?;
            *self.pairs_mut(view)?=self.pairs(root)?[start..end].to_vec();
        }
        Ok(())
    }
}
