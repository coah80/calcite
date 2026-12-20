use std::cmp::Ordering;

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const COMPARATOR: &str = "java/util/Comparator";
const COMPARE: &str = "(Ljava/lang/Object;Ljava/lang/Object;)I";
const APPLY: &str = "(Ljava/lang/Object;)Ljava/lang/Object;";

pub(super) fn abstract_method(kind:&str)->Option<(&'static str,String)>{
    let object="Ljava/lang/Object;";
    let (name,desc)=match kind{
        "Supplier"=>("get","()Ljava/lang/Object;"),
        "BooleanSupplier"=>("getAsBoolean","()Z"),
        "Function"|"UnaryOperator"=>("apply",APPLY),
        "BiFunction"|"BinaryOperator"=>("apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"),
        "Consumer"=>("accept","(Ljava/lang/Object;)V"),
        "BiConsumer"=>("accept","(Ljava/lang/Object;Ljava/lang/Object;)V"),
        "Predicate"=>("test","(Ljava/lang/Object;)Z"),
        "BiPredicate"=>("test","(Ljava/lang/Object;Ljava/lang/Object;)Z"),
        _=>{
            for (ty,code,get,apply) in [("Int","I","getAsInt","applyAsInt"),
                ("Long","J","getAsLong","applyAsLong"),("Double","D","getAsDouble","applyAsDouble")]{
                if let Some(prefix)=kind.strip_suffix(&format!("To{ty}Function")){
                    let input=match prefix{""=>object,"Int"=>"I","Double"=>"D","Long"=>"J",_=>return None};
                    if input!=code{return Some((apply,format!("({input}){code}")));}
                }
                if kind==format!("To{ty}BiFunction"){return Some((apply,format!("({object}{object}){code}")));}
                if kind==format!("Obj{ty}Consumer"){return Some(("accept",format!("({object}{code})V")));}
                if let Some(op)=kind.strip_prefix(ty){
                    return Some(match op{
                        "Supplier"=>(get,format!("(){code}")),
                        "Function"=>("apply",format!("({code}){object}")),
                        "Consumer"=>("accept",format!("({code})V")),
                        "Predicate"=>("test",format!("({code})Z")),
                        "UnaryOperator"=>(apply,format!("({code}){code}")),
                        "BinaryOperator"=>(apply,format!("({code}{code}){code}")),
                        _=>continue,
                    });
                }
            }
            return None;
        }
    };
    Some((name,desc.into()))
}

fn bounds(args:&[Value],length:usize,range_arity:usize)->Result<(usize,usize,usize)>{
    if args.len()<range_arity{return Ok((0,length,1));}
    let from=arg(args,1)?.int()?;
    let to=arg(args,2)?.int()?;
    if from>to{return Err(Fault::new("java/lang/IllegalArgumentException","reversed array bounds"));}
    if from<0||to as usize>length{return Err(Fault::new("java/lang/ArrayIndexOutOfBoundsException","array bounds"));}
    Ok((from as usize,to as usize,3))
}

impl Execution<'_> {
    pub(crate) fn apply_fn(&mut self, func: Value, value: Value) -> Result<Value> {
        self.virtual_call(func, "apply", APPLY, &[value])
    }

    fn natural_order(&mut self, a: Value, b: Value) -> Result<Ordering> {
        if a == b&&matches!(a,Value::Ref(_)|Value::Null) { return Ok(Ordering::Equal); }
        if let Ok(class)=self.vm.heap.class(a)&&super::decimal::is_numeric(class){
            return Ok(self.virtual_call(a,"compareTo","(Ljava/lang/Object;)I",&[b])?.int()?.cmp(&0));
        }
        if let (Ok(a), Ok(b)) = (self.text(a), self.text(b)) {
            return Ok(a.encode_utf16().cmp(b.encode_utf16()));
        }
        let unbox = |v| if matches!(v, Value::Ref(_)) { self.field(v, "value") } else { v };
        if let Some(order)=super::numbers::compare(unbox(a),unbox(b)){return Ok(order);}
        Ok(self.virtual_call(a, "compareTo", "(Ljava/lang/Object;)I", &[b])?.int()?.cmp(&0))
    }

    pub(super) fn order(&mut self, cmp: Value, a: Value, b: Value) -> Result<Ordering> {
        if cmp == Value::Null { self.natural_order(a, b) }
        else { Ok(self.virtual_call(cmp, "compare", COMPARE, &[a, b])?.int()?.cmp(&0)) }
    }

    pub(super) fn sort_values(&mut self, items: &mut [Value], cmp: Value) -> Result<()> {
        self.sort_by_value(items,cmp,|item|item)
    }

    pub(super) fn sort_by_value<T:Copy>(&mut self,items:&mut [T],cmp:Value,key:impl Fn(T)->Value)->Result<()>{
        if items.len()<2{return Ok(());}
        self.charge(items.len())?;
        let mut temp=items.to_vec();
        let mut width=1;
        while width<items.len(){
            for (input,output) in items.chunks(width*2).zip(temp.chunks_mut(width*2)){
                let split=width.min(input.len());
                if split==input.len()||self.order(cmp,key(input[split-1]),key(input[split]))?!=Ordering::Greater{
                    output.copy_from_slice(input);
                    continue;
                }
                let (mut left,mut right)=(0,split);
                for value in output{
                    self.charge(1)?;
                    if right==input.len()||left<split&&self.order(cmp,key(input[left]),key(input[right]))?!=Ordering::Greater{
                        *value=input[left];
                        left+=1;
                    }else{
                        *value=input[right];
                        right+=1;
                    }
                }
            }
            items.copy_from_slice(&temp);
            width*=2;
        }
        Ok(())
    }

    fn comparator(&mut self, this: Value, a: Value, b: Value) -> Result<Ordering> {
        let kind = self.text(this)?.to_owned();
        let parent = self.field(this, "parent");
        let arg = self.field(this, "first");
        match kind.as_str() {
            "timeLineOrder"=>return Ok(self.epoch_nanos(a)?.cmp(&self.epoch_nanos(b)?)),
            "caseInsensitive"=>return Ok(calcite_java_core::character::compare_ignore_case(self.text(a)?,self.text(b)?)),
            "naturalOrder" => return self.natural_order(a, b),
            "allEqual" => return Ok(Ordering::Equal),
            "lexicographical" => {
                let left = self.virtual_call(a, "iterator", "()Ljava/util/Iterator;", &[])?;
                let right = self.virtual_call(b, "iterator", "()Ljava/util/Iterator;", &[])?;
                loop {
                    let more_left = self.virtual_call(left, "hasNext", "()Z", &[])?.truth();
                    let more_right = self.virtual_call(right, "hasNext", "()Z", &[])?.truth();
                    if !more_left || !more_right { return Ok(more_left.cmp(&more_right)); }
                    let x = self.virtual_call(left, "next", "()Ljava/lang/Object;", &[])?;
                    let y = self.virtual_call(right, "next", "()Ljava/lang/Object;", &[])?;
                    let order = self.order(parent, x, y)?;
                    if order != Ordering::Equal { return Ok(order); }
                }
            }
            "usingToString" => return Ok(self.describe(a, "")?.encode_utf16().cmp(self.describe(b, "")?.encode_utf16())),
            "comparingByKey"|"comparingByValue"=>{
                let method=if kind=="comparingByKey"{"getKey"}else{"getValue"};
                let left=self.virtual_call(a,method,"()Ljava/lang/Object;",&[])?;
                let right=self.virtual_call(b,method,"()Ljava/lang/Object;",&[])?;
                return self.order(arg,left,right);
            }
            "reverseOrder" | "reversed" => return self.order(parent, b, a),
            "nullsFirst" | "nullsLast" => {
                if a == Value::Null || b == Value::Null {
                    let cmp = (a == Value::Null).cmp(&(b == Value::Null));
                    return Ok(if kind == "nullsFirst" { cmp.reverse() } else { cmp });
                }
                return self.order(arg, a, b);
            }
            name if name.starts_with("then") => {
                let order = self.order(parent, a, b)?;
                if order != Ordering::Equal { return Ok(order); }
                if self.field(this, "direct").truth() { return self.order(arg, a, b); }
            }
            _ => (),
        }
        let (name, desc) = if kind.ends_with("Int") { ("applyAsInt", "(Ljava/lang/Object;)I") }
            else if kind.ends_with("Long") { ("applyAsLong", "(Ljava/lang/Object;)J") }
            else if kind.ends_with("Double") { ("applyAsDouble", "(Ljava/lang/Object;)D") }
            else { ("apply", APPLY) };
        let left = self.virtual_call(arg, name, desc, &[a])?;
        let right = self.virtual_call(arg, name, desc, &[b])?;
        self.order(self.field(this, "second"), left, right)
    }

    pub(super) fn functions(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (_,"apply") if self.field(this,"registryDecorator")!=Null=>{
                let registry=self.field(this,"registryDecorator");
                let buffer=self.new_object(super::netty::REGISTRY)?;
                self.netty_buffer(Member::new(super::netty::REGISTRY,"<init>","(Lio/netty/buffer/ByteBuf;Lnet/minecraft/core/RegistryAccess;)V"),buffer,&[first()?,registry])?;
                buffer
            }
            (_,"accept") if self.field(this,"streamSink").truth()=>{
                self.vm.heap.reserve(size_of::<Value>())?;
                self.vm.heap.values_mut(this)?.push(first()?);
                Null
            }
            (COMPARATOR, "compare") if self.object(this)?.string().is_some() => {
                Int(self.comparator(this, first()?, arg(args, 1)?)? as i32)
            }
            ("java/util/Collections","reverseOrder")|
            ("java/util/Map$Entry","comparingByKey"|"comparingByValue") |
            (COMPARATOR, "comparing" | "comparingInt" | "comparingDouble" | "comparingLong" | "reversed"
                | "thenComparing" | "thenComparingInt" | "thenComparingDouble" | "thenComparingLong"
                | "naturalOrder" | "reverseOrder" | "nullsFirst" | "nullsLast") => {
                let obj = self.allocate(COMPARATOR, Data::Text(m.name.into()))?;
                let parent=if m.name=="reverseOrder"{args.first().copied().unwrap_or_default()}else{this};
                self.put(obj,"parent",parent)?;
                if let Some(&arg) = args.first() { self.put(obj, "first", arg)?; }
                if let Some(&arg) = args.get(1) { self.put(obj, "second", arg)?; }
                self.put(obj, "direct", m.descriptor.starts_with("(Ljava/util/Comparator;").into())?;
                obj
            }
            ("java/util/Collections","min"|"max")=>{
                let comparator=args.get(1).copied().unwrap_or_default();
                let items=self.iterable_items(first()?)?;
                self.charge(items.len())?;
                let Some((&initial,rest))=items.split_first()else{
                    return Err(Fault::new("java/util/NoSuchElementException","empty collection"));
                };
                let wanted=if m.name=="min"{Ordering::Less}else{Ordering::Greater};
                let mut candidate=initial;
                for &item in rest{if self.order(comparator,item,candidate)?==wanted{candidate=item;}}
                candidate
            }
            ("java/util/Collections" | "java/util/Arrays","binarySearch")=>{
                let values=first()?;
                let length=self.object(values)?.data.array_len()?;
                let (mut low,mut high,key)=bounds(args,length,4)?;
                let cmp=args.get(key+1).copied().unwrap_or(Null);
                let wanted=arg(args,key)?;
                while low<high {
                    let mid=low+(high-low)/2;
                    let value=self.object(values)?.data.array_get(mid).map_err(|_|Fault::new("java/util/ConcurrentModificationException","search input changed"))?;
                    match self.order(cmp,value,wanted)?{
                        Ordering::Equal=>return Ok(Some(Int(mid as i32))),
                        Ordering::Less=>low=mid+1,
                        Ordering::Greater=>high=mid,
                    }
                }
                Int(!(low as i32))
            }
            ("java/util/Arrays","sort"|"parallelSort")=>{
                let array=first()?;
                let data=&self.object(array)?.data;
                let (from,to,cmp)=bounds(args,data.array_len()?,3)?;
                let mut values=(from..to).map(|index|data.array_get(index)).collect::<Result<Vec<_>>>()?;
                self.sort_values(&mut values,args.get(cmp).copied().unwrap_or_default())?;
                let data=&mut self.object_mut(array)?.data;
                for (index,value) in (from..to).zip(values){data.array_set(index,value)?;}
                Null
            }
            (ty,"sort") if args.len()<=2&&(matches!(ty,"java/util/Collections"|"java/util/List")||super::collections::assignable(ty,"java/util/List")) => {
                let list = if this == Null { first()? } else { this };
                let cmp = args.get(usize::from(this == Null)).copied().unwrap_or_default();
                let mut values = self.vm.heap.values(list)?.to_vec();
                self.sort_values(&mut values, cmp)?;
                *self.vm.heap.values_mut(list)? = values;
                Null
            }
            (ty,"andThen"|"compose") if ty.starts_with("java/util/function/")=>{
                let other=first()?;
                if this==Null||other==Null{return Err(Fault::null());}
                let pair=if m.name=="compose"{(other,this)}else{(this,other)};
                let result=self.allocate(crate::vm::reference_type(m.result()).unwrap_or(ty),Data::Empty)?;
                self.put(result,"before",pair.0)?;
                self.put(result,"after",pair.1)?;
                result
            }
            (ty,"accept"|"apply"|"applyAsInt"|"applyAsLong"|"applyAsDouble")
                if ty.starts_with("java/util/function/")&&self.field(this,"before")!=Null=>{
                let before=self.field(this,"before");
                let after=self.field(this,"after");
                let first=self.virtual_call(before,m.name,m.descriptor,args)?;
                if m.name=="accept"{self.virtual_call(after,m.name,m.descriptor,args)?}
                else if args.len()>1{self.apply_fn(after,first)?}
                else{self.virtual_call(after,m.name,m.descriptor,&[first])?}
            }
            (ty, "identity") if ty.starts_with("java/util/function/") => self.named(ty, "identity")?,
            (_, "apply" | "applyAsInt" | "applyAsLong" | "applyAsDouble") if self.text(this).ok() == Some("identity") => first()?,
            ("java/util/function/Predicate", "isEqual" | "not" | "negate" | "and" | "or") => {
                let obj = self.allocate(m.class, Data::Text(m.name.into()))?;
                self.put(obj, "parent", this)?;
                self.put(obj, "arg", args.first().copied().unwrap_or_default())?;
                obj
            }
            ("java/util/function/BiPredicate", "negate" | "and" | "or") => {
                if m.name != "negate" && first()? == Null { return Err(Fault::null()); }
                let obj = self.allocate(m.class, Data::Text(m.name.into()))?;
                self.put(obj, "parent", this)?;
                self.put(obj, "arg", args.first().copied().unwrap_or_default())?;
                obj
            }
            ("java/util/function/BiPredicate", "test") if self.field(this, "parent") != Null => {
                let parent = self.field(this, "parent");
                let other = self.field(this, "arg");
                let op = self.text(this)?.to_owned();
                let mut test = |func| self.virtual_call(func, "test", "(Ljava/lang/Object;Ljava/lang/Object;)Z", args).map(Value::truth);
                match op.as_str() {
                    "negate" => !test(parent)?,
                    "and" => test(parent)? && test(other)?,
                    "or" => test(parent)? || test(other)?,
                    _ => return Err(Fault::missing(&m)),
                }.into()
            }
            ("java/util/function/Predicate","test") if self.is_instance(this,"com/google/common/base/Predicate")?=>{
                self.virtual_call(this,"apply","(Ljava/lang/Object;)Z",&[first()?])?
            }
            ("java/util/function/Predicate","test") if self.vm.heap.class(this).ok()==Some(crate::api::OPAQUE_PREDICATE)=>return Ok(None),
            ("java/util/function/Predicate", "test") => {
                let v = first()?;
                let parent = self.field(this, "parent");
                let other = self.field(this, "arg");
                let op = self.text(this)?.to_owned();
                let mut test = |func| self.virtual_call(func, "test", "(Ljava/lang/Object;)Z", &[v]).map(Value::truth);
                match op.as_str() {
                    "asPredicate" | "asMatchPredicate" => {
                        let matcher = self.virtual_call(self.field(this,"pattern"),"matcher",
                            "(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;",&[v])?;
                        let method=if op=="asPredicate" {"find"} else {"matches"};
                        self.virtual_call(matcher,method,"()Z",&[])?.truth()
                    }
                    "isEqual" => self.equal(other, v),
                    "not" => !test(other)?,
                    "negate" => !test(parent)?,
                    "and" => test(parent)? && test(other)?,
                    "or" => test(parent)? || test(other)?,
                    _ => return Err(Fault::missing(&m)),
                }.into()
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
