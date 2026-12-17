use crate::api::scheduler::time_nanos;
use crate::java::{arg,monotonic_nanos};
use crate::vm::{Execution,Fault,Member,Result,Value};

const MEMO:&str="com/google/common/base/Suppliers$MemoizingSupplier";
const EXPIRING:&str="com/google/common/base/Suppliers$ExpiringMemoizingSupplier";
const INSTANCE:&str="com/google/common/base/Suppliers$SupplierOfInstance";
const SYNC:&str="com/google/common/base/Suppliers$ThreadSafeSupplier";
const COMPOSE:&str="com/google/common/base/Suppliers$SupplierComposition";
const FUNCTION:&str="com/google/common/base/Suppliers$SupplierFunctionImpl";

pub(super) fn native(class:&str)->bool{
    matches!(class,MEMO|EXPIRING|INSTANCE|SYNC|COMPOSE|FUNCTION)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    matches!((class,target),
        (MEMO|EXPIRING|INSTANCE|SYNC|COMPOSE,"com/google/common/base/Supplier"|"java/util/function/Supplier")|
        (FUNCTION,"com/google/common/base/Function"|"java/util/function/Function"))
}

pub(in crate::java) fn native_supplier(class:Option<&str>,m:Member<'_>)->bool{
    matches!((class,m.name),(Some(MEMO|EXPIRING|INSTANCE|SYNC|COMPOSE),"get")|(Some(FUNCTION),"apply"))
}

impl Execution<'_>{
    pub(super) fn duration_nanos(&mut self,args:&[Value])->Result<i64>{
        let duration=arg(args,0)?;
        if args.len()==1{return self.virtual_call(duration,"toNanos","()J",&[])?.long();}
        let nanos=time_nanos(self.text(arg(args,1)?)?,duration.long()?)?;
        Ok(nanos.clamp(i128::from(i64::MIN),i128::from(i64::MAX)) as i64)
    }

    pub(super) fn supplier_factory(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let class=match m.name{
            "memoize"=>MEMO,
            "memoizeWithExpiration"=>EXPIRING,
            "ofInstance"=>INSTANCE,
            "compose"=>COMPOSE,
            "synchronizedSupplier"=>SYNC,
            "supplierFunction"=>return self.named(FUNCTION,"INSTANCE").map(Some),
            _=>return Ok(None)
        };
        let delegate=arg(args,usize::from(class==COMPOSE))?;
        if class!=INSTANCE{
            self.object(delegate)?;
            if class==MEMO&&self.vm.heap.class(delegate)?==MEMO{return Ok(Some(delegate));}
        }
        let object=self.new_object(class)?;
        if class==EXPIRING{
            let ttl=self.duration_nanos(&args[1..])?;
            if ttl<=0{return Err(Fault::new("java/lang/IllegalArgumentException","duration must be positive"));}
            self.put(object,"ttl",Value::Long(ttl))?;
        }else if class==COMPOSE{
            let function=arg(args,0)?;
            self.object(function)?;
            self.put(object,"function",function)?;
        }
        self.put(object,"delegate",delegate)?;
        Ok(Some(object))
    }

    pub(in crate::java) fn supplier_get(&mut self,this:Value,args:&[Value])->Result<Value>{
        let class=self.vm.heap.class(this)?;
        let delegate=self.field(this,"delegate");
        let expires=class==EXPIRING;
        match class{
            INSTANCE=>return Ok(delegate),
            FUNCTION=>return self.virtual_call(arg(args,0)?,"get","()Ljava/lang/Object;",&[]),
            SYNC=>return self.virtual_call(delegate,"get","()Ljava/lang/Object;",&[]),
            COMPOSE=>{
                let input=self.virtual_call(delegate,"get","()Ljava/lang/Object;",&[])?;
                return self.apply_fn(self.field(this,"function"),input)
            }
            _=>{}
        }
        let now=if expires{monotonic_nanos()}else{0};
        if self.field(this,"until").long().is_ok_and(|end|now<end){return Ok(self.field(this,"value"));}
        let value=self.virtual_call(delegate,"get","()Ljava/lang/Object;",&[])?;
        let end=if expires{now.saturating_add(self.field(this,"ttl").long()?)}else{
            self.put(this,"delegate",Value::Null)?;
            i64::MAX
        };
        self.put(this,"value",value)?;
        self.put(this,"until",Value::Long(end))?;
        Ok(value)
    }
}
