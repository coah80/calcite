use ristretto_classfile::Constant;
use super::{Class,Execution,Fault,Member,Result,Value};

fn invalid()->Fault{
    Fault::new("java/lang/BootstrapMethodError","invalid dynamic call")
}

fn float_bits(value:f32)->u32{
    if value.is_nan(){f32::NAN.to_bits()}else{value.to_bits()}
}

fn double_bits(value:f64)->u64{
    if value.is_nan(){f64::NAN.to_bits()}else{value.to_bits()}
}

impl Execution<'_>{
    pub(crate) fn component_hash(&mut self,value:Value,descriptor:&str)->Result<i32>{
        let hash64=|bits:u64|(bits^(bits>>32)) as i32;
        Ok(match value{
            Value::Null=>0,
            Value::Int(n) if descriptor=="Z"=>if n==0{1237}else{1231},
            Value::Int(n)=>n,
            Value::Long(n)=>hash64(n as u64),
            Value::Float(n)=>float_bits(n) as i32,
            Value::Double(n)=>hash64(double_bits(n)),
            Value::Ref(_)=>self.virtual_call(value,"hashCode","()I",&[])?.int()?
        })
    }

    pub(super) fn record_method(&mut self,class:&Class,site:Member<'_>,constants:&[u16],args:&[Value])->Result<Value>{
        let [ty,names,getters @ ..]=constants else{return Err(invalid())};
        let name=class.class_name(*ty)?;
        let first=*args.first().ok_or_else(invalid)?;
        let fields=class.file.constant_pool.try_get_string(*names)?.to_rust_string();
        let mut names=fields.split(';');
        let mut result=String::new();
        let mut hash=0i32;
        let other=if site.name=="equals"{
            let second=*args.get(1).ok_or_else(invalid)?;
            if first==second{return Ok(true.into());}
            if second==Value::Null||self.vm.heap.class(second)?!=name{return Ok(false.into());}
            second
        }else{Value::Null};
        for (i,&index) in getters.iter().enumerate(){
            self.charge(1)?;
            let getter=class.handle(index)?;
            let desc=getter.member().result();
            let item=self.call_handle(&getter,&[first],desc)?;
            match site.name{
                "equals"=>{
                    let right=self.call_handle(&getter,&[other],desc)?;
                    let same=match (item,right){
                        (Value::Float(a),Value::Float(b))=>float_bits(a)==float_bits(b),
                        (Value::Double(a),Value::Double(b))=>double_bits(a)==double_bits(b),
                        _=>self.java_equals(item,right)?
                    };
                    if !same{return Ok(false.into());}
                }
                "hashCode"=>hash=hash.wrapping_mul(31).wrapping_add(self.component_hash(item,desc)?),
                "toString"=>{
                    if i>0{result.push_str(", ");}
                    result.push_str(names.next().ok_or_else(invalid)?);
                    result.push('=');
                    let part=self.describe(item,desc)?;
                    self.charge(part.len())?;
                    result.push_str(&part);
                }
                _=>return Err(invalid())
            }
        }
        match site.name{
            "equals"=>Ok(true.into()),
            "hashCode"=>Ok(Value::Int(hash)),
            "toString"=>{
                let simple=name.rsplit(['/','$']).next().unwrap_or_default();
                self.string(format!("{simple}[{result}]"))
            }
            _=>Err(invalid())
        }
    }

    pub(super) fn type_switch(&mut self,class:&Class,constants:&[u16],args:&[Value],enumeration:bool)->Result<Value>{
        let [target,restart]=args else{return Err(invalid())};
        let start=restart.int()? as usize;
        if start>constants.len(){return Err(Fault::new("java/lang/IndexOutOfBoundsException","invalid switch restart"));}
        if *target==Value::Null{return Ok(Value::Int(-1));}
        for (i,&index) in constants.iter().enumerate().skip(start){
            self.charge(1)?;
            let matched=match class.file.constant_pool.try_get(index)?{
                Constant::Class(_)=>self.is_instance(*target,class.class_name(index)?)?,
                Constant::Integer(n)=>self.field(*target,"value")==Value::Int(*n)||target==&Value::Int(*n),
                Constant::String(_)=>{
                    let label=class.file.constant_pool.try_get_string(index)?.to_rust_string();
                    let name=self.field(*target,"name");
                    let value=if enumeration&&name!=Value::Null{name}else{*target};
                    (enumeration||self.vm.heap.class(value).ok()==Some("java/lang/String"))&&self.text(value).ok()==Some(&label)
                }
                _=>return Err(invalid())
            };
            if matched{return Ok(Value::Int(i as i32));}
        }
        Ok(Value::Int(constants.len() as i32))
    }
}
