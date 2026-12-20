use super::{arg, members::{descriptor,FIELD}};
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const MEMORY:&str="sun/misc/Unsafe";
const ARRAY_BASE:i64=16;

fn scale(ty:&str)->Result<i64>{
    Ok(match ty{
        "[B"|"[Z"=>1,
        "[S"|"[C"=>2,
        "[I"|"[F"=>4,
        "[J"|"[D"=>8,
        _ if ty.starts_with("[L")||ty.starts_with("[[")=>4,
        _=>return Err(Fault::new("java/lang/IllegalArgumentException","expected array type")),
    })
}

pub(super) const VARIABLE:&str="java/lang/invoke/VarHandle";

fn same(a:Value,b:Value)->bool{
    match (a,b){
        (Value::Float(a),Value::Float(b))=>a.to_bits()==b.to_bits(),
        (Value::Double(a),Value::Double(b))=>a.to_bits()==b.to_bits(),
        _=>a==b,
    }
}

pub(super) fn exchange(name:&str,old:Value,args:&[Value])->Result<Option<(Value,Option<Value>)>>{
    use Value::{Int,Long,Float,Double,Null};
    let name=["Acquire","Release","Volatile","Opaque","Plain"].iter().find_map(|suffix|name.strip_suffix(suffix)).unwrap_or(name);
    let first=||arg(args,0);
    let result=match name{
        "get"=>(old,None),
        "set"|"lazySet"=>(Null,Some(first()?)),
        "getAndSet"=>(old,Some(first()?)),
        "compareAndSet"|"weakCompareAndSet"|"compareAndExchange"=>{
            let success=same(old,first()?);
            let next=arg(args,1)?;
            (if name=="compareAndExchange"{old}else{success.into()},success.then_some(next))
        }
        "getAndIncrement"|"incrementAndGet"|"getAndDecrement"|"decrementAndGet"|"getAndAdd"|"addAndGet"=>{
            let n=if matches!(name,"getAndDecrement"|"decrementAndGet"){-1}else{1};
            let next=match old{
                Int(v)=>Int(v.wrapping_add(args.first().copied().unwrap_or(Int(n)).int()?)),
                Long(v)=>Long(v.wrapping_add(args.first().copied().unwrap_or(Long(i64::from(n))).long()?)),
                Float(v)=>Float(v+first()?.float()?),
                Double(v)=>Double(v+first()?.double()?),
                _=>return Ok(None),
            };
            (if name.starts_with("get"){old}else{next},Some(next))
        }
        "getAndBitwiseAnd"|"getAndBitwiseOr"|"getAndBitwiseXor"=>{
            let combine=|a:i64,b:i64|match name{"getAndBitwiseAnd"=>a&b,"getAndBitwiseOr"=>a|b,_=>a^b};
            let next=match old{
                Int(v)=>Int(combine(v.into(),first()?.int()?.into()) as i32),
                Long(v)=>Long(combine(v,first()?.long()?)),
                _=>return Ok(None),
            };
            (old,Some(next))
        }
        _=>return Ok(None),
    };
    Ok(Some(result))
}

impl Execution<'_>{
    pub(super) fn memory_access(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid virtual field offset");
        let first=||arg(args,0);
        Ok(Some(match m.name{
            "getUnsafe"=>return Err(Fault::new("java/lang/SecurityException","Unsafe")),
            "allocateInstance"=>{
                let class=first()?;
                let owner=self.object(class)?.owner;
                let name=self.text(class)?.to_owned();
                let concrete=if let Some(ty)=self.vm.classes.find(owner,&name)?{
                    !ty.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ABSTRACT)
                }else{
                    self.native_class(&name)&&!super::members::catalog::fields(&name).is_empty()
                        &&self.virtual_call(class,"getModifiers","()I",&[])?.int()?&0x600==0
                };
                if !concrete{
                    return Err(Fault::new("java/lang/InstantiationException",name));
                }
                self.in_loader(owner,|exec|exec.new_object(&name))?
            }
            "arrayBaseOffset"|"arrayIndexScale"=>{
                let width=scale(self.text(first()?)?)?;
                Int(if m.name=="arrayBaseOffset"{ARRAY_BASE}else{width} as i32)
            }
            "addressSize"=>Int(8),
            "objectFieldOffset"|"staticFieldOffset"|"staticFieldBase"=>{
                let field=first()?;
                if self.vm.heap.class(field)?!=FIELD
                    ||(self.field(field,"modifiers").int()?&8!=0)!=(m.name!="objectFieldOffset"){
                    return Err(invalid());
                }
                let class=self.field(field,"class");
                if m.name=="staticFieldBase"{return Ok(Some(class));}
                let key=format!("offset:{}",self.text(self.field(field,"name"))?);
                let handle=self.field(class,&key);
                let handle=if handle!=Null{handle}else{
                    let handle=self.variable_handle("unreflectVarHandle",&[field])?;
                    self.put(class,&key,handle)?;
                    self.put(this,&format!("handle:{}",handle.index()?),handle)?;
                    handle
                };
                Long((1_i64<<32)+handle.index()? as i64)
            }
            "loadFence"|"storeFence"|"fullFence"=>Null,
            "ensureClassInitialized"=>{
                let owner=self.object(first()?)?.owner;
                let name=self.text(first()?)?.to_owned();
                if let Some(class)=self.vm.classes.find(owner,&name)?{self.initialize(&class)?;}
                Null
            }
            _=>{
                if !m.descriptor.starts_with("(Ljava/lang/Object;J"){return Ok(None);}
                let target=first()?;
                let offset=arg(args,1)?.long()?;
                let (op,suffix)=[("compareAndSwap","compareAndSet"),("getAndAdd","getAndAdd"),("getAndSet","getAndSet"),("putOrdered","set"),("put","set"),("get","get")]
                    .into_iter().find_map(|(prefix,op)|m.name.strip_prefix(prefix).map(|tail|(op,tail))).ok_or_else(||Fault::missing(&m))?;
                let kind=suffix.strip_suffix("Volatile").unwrap_or(suffix);
                let compatible=|desc:&str|match kind{
                    "Object"=>desc.starts_with(['L','[']),
                    "Int"=>desc=="I","Long"=>desc=="J","Float"=>desc=="F","Double"=>desc=="D",
                    "Boolean"=>desc=="Z","Byte"=>desc=="B","Char"=>desc=="C","Short"=>desc=="S",
                    _=>false,
                };
                let ty=self.vm.heap.class(target)?;
                if let Some(element)=ty.strip_prefix('['){
                    let width=scale(ty)?;
                    if !compatible(element)||offset<ARRAY_BASE||(offset-ARRAY_BASE)%width!=0{return Err(invalid());}
                    let index=usize::try_from((offset-ARRAY_BASE)/width).map_err(|_|invalid())?;
                    let old=self.object(target)?.data.array_get(index)?;
                    let (result,write)=exchange(op,old,&args[2..])?.ok_or_else(invalid)?;
                    if let Some(value)=write{
                        let desc=element.to_owned();
                        let value=self.adapt(value,&desc)?;
                        self.object_mut(target)?.data.array_set(index,value)?;
                    }
                    result
                }else{
                    let index=offset.checked_sub(1_i64<<32).ok_or_else(invalid)?;
                    let handle=self.field(this,&format!("handle:{index}"));
                    if handle==Null||!compatible(self.text(self.field(handle,"field"))?){return Err(invalid());}
                    let field=self.field(handle,"field");
                    if kind=="Boolean"&&self.override_alias(field,target)?{
                        let old=self.field(target,"accessible").truth().into();
                        let (result,write)=exchange(op,old,&args[2..])?.ok_or_else(invalid)?;
                        if let Some(value)=write{self.put(target,"accessible",value.truth().into())?;}
                        return Ok(Some(result));
                    }
                    let mut coords:smallvec::SmallVec<[Value;3]>=smallvec::smallvec![target];
                    if self.field(field,"modifiers").int()?&8!=0{
                        if target!=self.field(field,"class"){return Err(invalid());}
                        coords.clear();
                    }
                    coords.extend_from_slice(&args[2..]);
                    return self.variable_access(Member::new(MEMORY,op,m.descriptor),handle,&coords);
                }
            }
        }))
    }

    fn override_alias(&mut self,field:Value,target:Value)->Result<bool>{
        if self.field(field,"modifiers").int()?&8!=0||self.text(field)?!="Z"
            ||!self.is_instance(target,"java/lang/reflect/AccessibleObject")?{return Ok(false);}
        let class=self.field(field,"class");
        let name=self.text(class)?.to_owned();
        if self.is_instance(target,&name)?{return Ok(false);}
        let fields=self.virtual_call(class,"getDeclaredFields","()[Ljava/lang/reflect/Field;",&[])?;
        let fields=self.vm.heap.values(fields)?.into_owned();
        let first=fields.into_iter().find(|&item|self.field(item,"modifiers").int().is_ok_and(|flags|flags&8==0));
        Ok(first.is_some_and(|item|self.text(self.field(item,"name")).ok()==self.text(self.field(field,"name")).ok()))
    }

    pub(super) fn variable_handle(&mut self,op:&str,args:&[Value])->Result<Value>{
        let class=arg(args,0)?;
        let handle=self.new_object(VARIABLE)?;
        if op=="arrayElementVarHandle"{
            if !self.text(class)?.starts_with('['){return Err(Fault::new("java/lang/IllegalArgumentException","expected array class"));}
            self.put(handle,"arrayType",class)?;
        }else{
            let field=if op=="unreflectVarHandle"{class}else{
                let name=self.text(arg(args,1)?)?.to_owned();
                let value=self.lookup_member(class,FIELD,&name,"",true)?;
                let flags=self.field(value,"modifiers").int()?;
                if self.text(value)?!=descriptor(self.text(arg(args,2)?)?)|| (flags&8!=0)!=(op=="findStaticVarHandle"){
                    return Err(Fault::new("java/lang/NoSuchFieldException",name));
                }
                value
            };
            self.put(handle,"field",field)?;
        }
        Ok(handle)
    }

    pub(super) fn variable_access(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if matches!(m.name,"fullFence"|"acquireFence"|"releaseFence"|"loadLoadFence"|"storeStoreFence"){return Ok(Some(Value::Null));}
        let field=self.field(this,"field");
        let array=self.field(this,"arrayType");
        if field==Value::Null&&array==Value::Null{return self.buffer_view_handle(m,this,args);}
        let spread;
        let args=if m.descriptor.starts_with("([Ljava/lang/Object;)")&&args.len()==1{
            spread=self.vm.heap.values(args[0])?.into_owned();
            spread.as_slice()
        }else{args};
        let result=if array!=Value::Null{
            let target=arg(args,0)?;
            let index=arg(args,1)?.int()? as usize;
            let ty=self.text(array)?.to_owned();
            if !self.is_instance(target,&ty)?{return Err(Fault::new("java/lang/ClassCastException",ty));}
            let old=self.object(target)?.data.array_get(index)?;
            let Some((result,write))=exchange(m.name,old,&args[2..])?else{return Ok(None);};
            if let Some(value)=write{
                let value=self.adapt(value,&ty[1..])?;
                self.object_mut(target)?.data.array_set(index,value)?;
            }
            result
        }else{
            let flags=self.field(field,"modifiers").int()?;
            let class=self.field(field,"class");
            let owner=self.object(class)?.owner;
            let ty=self.text(class)?.to_owned();
            let name=self.text(self.field(field,"name"))?.to_owned();
            let desc=self.text(field)?.to_owned();
            let target=if flags&8!=0{None}else{
                let target=arg(args,0)?;
                if !self.is_instance(target,&ty)?{return Err(Fault::new("java/lang/ClassCastException",ty));}
                Some(target)
            };
            let access=|vm:&mut Self,write:Option<Value>|vm.in_loader(owner,|vm|{
                let member=Member::new(&ty,&name,&desc);
                if let Some(target)=target{
                    if let Some(value)=vm.catalog_field(member,target,write)?{return Ok(value);}
                    vm.instance_field(member,target,write)
                }else{vm.static_field(member,write)}
            });
            let old=access(self,None)?;
            let Some((result,write))=exchange(m.name,old,&args[usize::from(target.is_some())..])?else{return Ok(None);};
            if let Some(value)=write{
                if flags&16!=0 && m.class!=MEMORY{return Err(Fault::new("java/lang/UnsupportedOperationException","cannot set final field"));}
                let value=self.adapt(value,&desc)?;
                access(self,Some(value))?;
            }
            result
        };
        self.adapt(result,m.result()).map(Some)
    }
}
