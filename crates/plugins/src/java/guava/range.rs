use std::cmp::Ordering;
use crate::vm::{Execution,Fault,Member,Result,Value};
use super::arg;

const BOUND:&str="com/google/common/collect/BoundType";
const RANGE:&str="com/google/common/collect/Range";

#[derive(Clone,Copy)]
struct Cut {
    value:Value,
    after:bool,
}

impl Cut{
    fn new(value:Value,after:bool)->Self{Self{value,after}}
    fn cmp(self,other:Self,exec:&mut Execution<'_>)->Result<Ordering>{
        use Value::Null;
        let order=match (self.value,other.value){
            (Null,Null)=>self.after.cmp(&other.after),
            (Null,_)=>if self.after{Ordering::Greater}else{Ordering::Less},
            (_,Null)=>if other.after{Ordering::Less}else{Ordering::Greater},
            _=>exec.order(Null,self.value,other.value)?.then(self.after.cmp(&other.after)),
        };
        Ok(order)
    }
    fn endpoint(self)->Result<Value>{
        if self.value==Value::Null{Err(Fault::new("java/lang/IllegalStateException","range is unbounded"))}else{Ok(self.value)}
    }
}

impl Execution<'_>{
    fn cuts(&self,range:Value)->(Cut,Cut){
        (Cut::new(self.field(range,"lower"),self.field(range,"lowerAfter").truth()),
            Cut::new(self.field(range,"upper"),self.field(range,"upperAfter").truth()))
    }

    fn range_value(&mut self,low:Cut,high:Cut)->Result<Value>{
        if low.cmp(high,self)?.is_gt(){
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid range"));
        }
        let range=self.new_object(RANGE)?;
        self.put(range,"lower",low.value)?;
        self.put(range,"upper",high.value)?;
        self.put(range,"lowerAfter",low.after.into())?;
        self.put(range,"upperAfter",high.after.into())?;
        Ok(range)
    }

    fn range_contains(&mut self,low:Cut,high:Cut,value:Value)->Result<bool>{
        let before=Cut::new(value,false);
        let after=Cut::new(value,true);
        Ok(low.cmp(before,self)?.is_le()&&high.cmp(after,self)?.is_ge())
    }

    pub(super) fn range_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let bound=|i|->Result<Value>{let v=arg(args,i)?;if v==Null{Err(Fault::null())}else{Ok(v)}};
        let (low,high)=self.cuts(this);
        let answer=match m.name{
            "all"=>self.range_value(Cut::new(Null,false),Cut::new(Null,true))?,
            "singleton"=>self.range_value(Cut::new(bound(0)?,false),Cut::new(bound(0)?,true))?,
            "closed"|"open"|"closedOpen"|"openClosed"=>self.range_value(
                Cut::new(bound(0)?,m.name.starts_with("open")),Cut::new(bound(1)?,matches!(m.name,"closed"|"openClosed")))?,
            "range"=>self.range_value(Cut::new(bound(0)?,self.text(bound(1)?)?=="OPEN"),
                Cut::new(bound(2)?,self.text(bound(3)?)?=="CLOSED"))?,
            "atLeast"|"greaterThan"|"downTo"=>{
                let after=m.name=="greaterThan"||m.name=="downTo"&&self.text(bound(1)?)?=="OPEN";
                self.range_value(Cut::new(bound(0)?,after),Cut::new(Null,true))?
            }
            "atMost"|"lessThan"|"upTo"=>{
                let after=m.name=="atMost"||m.name=="upTo"&&self.text(bound(1)?)?=="CLOSED";
                self.range_value(Cut::new(Null,false),Cut::new(bound(0)?,after))?
            }
            "hasLowerBound"=>(low.value!=Null).into(),
            "hasUpperBound"=>(high.value!=Null).into(),
            "lowerEndpoint"=>low.endpoint()?,
            "upperEndpoint"=>high.endpoint()?,
            "lowerBoundType"|"upperBoundType"=>{
                let lower=m.name=="lowerBoundType";
                let cut=if lower{low}else{high};
                cut.endpoint()?;
                self.named(BOUND,if cut.after==lower{"OPEN"}else{"CLOSED"})?
            }
            "isEmpty"=>low.cmp(high,self)?.is_eq().into(),
            "apply"|"contains"|"test"=>self.range_contains(low,high,bound(0)?)?.into(),
            "containsAll"=>{
                for value in self.iterable_items(first()?)?{
                    if !self.range_contains(low,high,value)?{return Ok(Some(false.into()));}
                }
                true.into()
            }
            "encloses"|"isConnected"|"intersection"|"span"|"gap"|"equals"=>{
                if self.vm.heap.class(first()?).ok()!=Some(RANGE){return Ok(Some(false.into()));}
                let (other_low,other_high)=self.cuts(first()?);
                let l=low.cmp(other_low,self)?;
                let h=high.cmp(other_high,self)?;
                let (left,inner_left)=if l.is_le(){(low,other_low)}else{(other_low,low)};
                let (inner_right,right)=if h.is_le(){(high,other_high)}else{(other_high,high)};
                match m.name{
                    "equals"=>(l.is_eq()&&h.is_eq()).into(),
                    "encloses"=>(l.is_le()&&h.is_ge()).into(),
                    "isConnected"=>inner_left.cmp(inner_right,self)?.is_le().into(),
                    "span"=>self.range_value(left,right)?,
                    "gap"=>self.range_value(inner_right,inner_left)?,
                    _=>self.range_value(inner_left,inner_right)?,
                }
            }
            "toString"=>{
                let from=if low.value==Null{"(-∞".into()}else{format!("{}{}",if low.after{'('}else{'['},self.describe(low.value,"")?)};
                let to=if high.value==Null{"+∞)".into()}else{format!("{}{}",self.describe(high.value,"")?,if high.after{']'}else{')'})};
                self.string(format!("{from}..{to}"))?
            }
            _=>return Ok(None),
        };
        Ok(Some(answer))
    }
}

impl Execution<'_>{
    pub(super) fn tree_ranges(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        const IMMUTABLE:&str="com/google/common/collect/ImmutableRangeMap";
        const BUILDER:&str="com/google/common/collect/ImmutableRangeMap$Builder";
        let map=self.field(this,"ranges");
        let kind=self.vm.heap.class(this).ok();
        if kind==Some(IMMUTABLE)&&matches!(m.name,"put"|"remove"|"clear"|"putAll"){
            return Err(Fault::new("java/lang/UnsupportedOperationException","immutable range map"));
        }
        let builder=kind==Some(BUILDER);
        let result=match m.name{
            "builder"|"of"|"create"|"<init>"=>{
                let ranges=self.allocate(if m.name=="of"{"com/google/common/collect/ImmutableMap"}else{"java/util/LinkedHashMap"},crate::vm::Data::Map(Vec::new()))?;
                let value=match m.name{"<init>"=>this,"builder"=>self.new_object(BUILDER)?,_=>self.new_object(m.class)?};
                self.put(value,"ranges",ranges)?;
                if m.name=="of"{self.put(ranges,"immutable",true.into())?;}
                if args.len()==2{self.pairs_mut(ranges)?.push((arg(args,0)?,arg(args,1)?));}
                if m.name=="<init>"{Null}else{value}
            }
            "build"|"copyOf"=>{
                let source=if m.name=="build"{map}else{self.field(arg(args,0)?,"ranges")};
                let entries=self.pairs(source)?.to_vec();
                let ranges=self.allocate("com/google/common/collect/ImmutableMap",crate::vm::Data::Map(entries))?;
                self.put(ranges,"immutable",true.into())?;
                let value=self.new_object(IMMUTABLE)?;
                self.put(value,"ranges",ranges)?;
                value
            }
            "asMapOfRanges"=>map,
            "clear"=>{self.pairs_mut(map)?.clear();Null}
            "get"|"getEntry"=>{
                let key=arg(args,0)?;
                for (range,value) in self.pairs(map)?.to_vec(){
                    let (lo,hi)=self.cuts(range);
                    if self.range_contains(lo,hi,key)?{
                        return Ok(Some(if m.name=="get"{value}else{self.entry(range,value)?}));
                    }
                }
                Null
            }
            "put"|"remove"=>{
                let range=arg(args,0)?;
                if range==Null{return Err(Fault::null());}
                let (lo,hi)=self.cuts(range);
                if lo.cmp(hi,self)?.is_eq(){
                    if builder{return Err(Fault::new("java/lang/IllegalArgumentException","empty range"));}
                    return Ok(Some(Null));
                }
                let mut insert=m.name=="put";
                let value=if insert{arg(args,1)?}else{Null};
                if insert&&value==Null{return Err(Fault::null());}
                let mut out=Vec::new();
                for (old,item) in self.pairs(map)?.to_vec(){
                    self.charge(1)?;
                    let (a,b)=self.cuts(old);
                    if b.cmp(lo,self)?.is_le(){out.push((old,item));continue;}
                    if builder&&a.cmp(hi,self)?.is_lt(){return Err(Fault::new("java/lang/IllegalArgumentException","overlapping ranges"));}
                    if a.cmp(lo,self)?.is_lt(){out.push((self.range_value(a,lo)?,item));}
                    if insert{out.push((range,value));insert=false;}
                    if a.cmp(hi,self)?.is_ge(){out.push((old,item));}
                    else if b.cmp(hi,self)?.is_gt(){out.push((self.range_value(hi,b)?,item));}
                }
                if insert{out.push((range,value));}
                self.vm.heap.reserve(out.len().saturating_sub(self.pairs(map)?.len())*size_of::<(Value,Value)>())?;
                *self.pairs_mut(map)?=out;
                if builder{this}else{Null}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
