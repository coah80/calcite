use crate::java::{arg,members::FIELD};
use crate::vm::{Data,Execution,Member,Result,Value};

pub(super) const ATTRIBUTES:&str="com/google/gson/FieldAttributes";
const READ:&str="readExclusions";
const WRITE:&str="writeExclusions";

impl Execution<'_>{
    pub(super) fn exclusions(&mut self,builder:Value,method:&str,input:Value)->Result<()>{
        let strategies=if method=="setExclusionStrategies"{self.vm.heap.values(input)?.to_vec()}else{vec![input]};
        for name in [READ,WRITE]{
            if matches!((method,name),("addSerializationExclusionStrategy",READ)|("addDeserializationExclusionStrategy",WRITE)){continue;}
            let mut values=self.vm.heap.values(self.field(builder,name)).unwrap_or_default().to_vec();
            values.extend_from_slice(&strategies);
            let list=self.list(values)?;
            self.put(builder,name,list)?;
        }
        self.put(builder,"custom",true.into())
    }

    pub(super) fn field_attributes(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.name=="<init>"{
            self.put(this,"field",arg(args,0)?)?;
            return Ok(Some(Value::Null));
        }
        let field=self.field(this,"field");
        let result=match m.name{
            "getAnnotation"=>self.annotations_api(m,field,args)?,
            "getAnnotations"=>{
                let array=self.annotations_api(Member::new(FIELD,"getAnnotations","()[Ljava/lang/annotation/Annotation;"),field,&[])?;
                self.list(self.vm.heap.values(array)?.to_vec())?
            }
            "getDeclaredClass"=>self.virtual_call(field,"getType","()Ljava/lang/Class;",&[])?,
            "getDeclaredType"=>self.virtual_call(field,"getGenericType","()Ljava/lang/reflect/Type;",&[])?,
            "hasModifier"=>{
                let flags=self.virtual_call(field,"getModifiers","()I",&[])?.int()?;
                (flags&arg(args,0)?.int()?!=0).into()
            }
            "getDeclaringClass"|"getName"|"toString"=>self.virtual_call(field,m.name,m.descriptor,args)?,
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(in crate::java) fn gson_skip(&mut self,gson:Value,writing:bool,ty:&str,field:Option<(&str,&str,&str,u16)>)->Result<bool>{
        let list=self.field(gson,if writing{WRITE}else{READ});
        if list==Value::Null{return Ok(false);}
        let strategies=self.vm.heap.values(list)?.to_vec();
        let class=self.vm.heap.class_object(self.owner,ty)?;
        let attributes=if let Some((declaring,name,desc,flags))=field{
            let declared=self.vm.heap.class_object(self.owner,declaring)?;
            let reflected=self.reflected(declared,FIELD,name,desc,flags)?;
            let value=self.allocate(ATTRIBUTES,Data::Empty)?;
            self.put(value,"field",reflected)?;
            Some(value)
        }else{None};
        for strategy in strategies{
            if self.virtual_call(strategy,"shouldSkipClass","(Ljava/lang/Class;)Z",&[class])?.truth(){return Ok(true);}
            if let Some(attrs)=attributes&&self.virtual_call(strategy,"shouldSkipField","(Lcom/google/gson/FieldAttributes;)Z",&[attrs])?.truth(){return Ok(true);}
        }
        Ok(false)
    }
}
