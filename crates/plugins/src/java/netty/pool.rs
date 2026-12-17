use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const POOL:&str="io/netty/util/internal/ObjectPool";
const CREATOR:&str="io/netty/util/internal/ObjectPool$ObjectCreator";
const HANDLE:&str="io/netty/util/internal/ObjectPool$Handle";
const RUNTIME:&str="io/netty/util/NettyRuntime";
const PLATFORM:&str="io/netty/util/internal/PlatformDependent";
const PROPERTY:&str="io/netty/util/internal/SystemPropertyUtil";

pub(super) fn native(class:&str)->bool{
    matches!(class,POOL|CREATOR|HANDLE|RUNTIME|PROPERTY|PLATFORM|"io/netty/util/internal/ObjectUtil")
}

impl Execution<'_>{
    pub(in crate::java) fn netty_util(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match (m.class,m.name){
            (super::matcher::MATCHER,_)=>return self.type_matcher(m,this,args),
            ("io/netty/util/internal/ObjectUtil","checkNotNull")=>return self.library(Member::new("java/util/Objects","requireNonNull",m.descriptor),this,args),
            (PLATFORM,"newMpscQueue"|"newSpscQueue")=>{
                let class=if args.is_empty(){"java/util/concurrent/ConcurrentLinkedQueue"}else{"java/util/concurrent/LinkedBlockingQueue"};
                let queue=self.new_object(class)?;
                self.virtual_call(queue,"<init>",if args.is_empty(){"()V"}else{"(I)V"},args)?;
                queue
            }
            (POOL,"newPool")=>{
                let creator=arg(args,0)?;
                if creator==Value::Null{return Err(Fault::null());}
                let pool=self.new_object(POOL)?;
                self.put(pool,"creator",creator)?;
                pool
            }
            (POOL,"get")=>{
                let handle=self.field(this,"free");
                if handle==Value::Null{
                    let handle=self.new_object(HANDLE)?;
                    self.put(handle,"pool",this)?;
                    let value=self.virtual_call(self.field(this,"creator"),"newObject",
                        "(Lio/netty/util/internal/ObjectPool$Handle;)Ljava/lang/Object;",&[handle])?;
                    self.put(handle,"value",value)?;
                    value
                }else{
                    self.put(this,"free",self.field(handle,"next"))?;
                    self.put(handle,"next",Value::Null)?;
                    self.put(handle,"recycled",false.into())?;
                    self.field(handle,"value")
                }
            }
            (HANDLE,"recycle")=>{
                if arg(args,0)?!=self.field(this,"value"){
                    return Err(Fault::new("java/lang/IllegalArgumentException","object does not belong to handle"));
                }
                if self.field(this,"recycled").truth(){
                    return Err(Fault::new("java/lang/IllegalStateException","object already recycled"));
                }
                let pool=self.field(this,"pool");
                self.put(this,"recycled",true.into())?;
                self.put(this,"next",self.field(pool,"free"))?;
                self.put(pool,"free",this)?;
                Value::Null
            }
            (PROPERTY,"get"|"getInt"|"getLong"|"getBoolean"|"contains")=>{
                let key=self.text(arg(args,0)?)?;
                if key.is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","empty property key"));}
                let property=self.virtual_property(key);
                let default=args.get(1).copied().unwrap_or(Value::Null);
                match (m.name,property){
                    ("contains",value)=>value.is_some().into(),
                    ("get",Some(value))=>self.string(value.to_owned())?,
                    ("getInt",Some(value))=>value.trim().parse().map(Value::Int).unwrap_or(default),
                    ("getLong",Some(value))=>value.trim().parse().map(Value::Long).unwrap_or(default),
                    ("getBoolean",Some(value))=>match value.trim().to_ascii_lowercase().as_str(){
                        "true"|"yes"|"1"=>true.into(),
                        "false"|"no"|"0"=>false.into(),
                        _=>default
                    },
                    _=>default
                }
            }
            (RUNTIME,"availableProcessors")=>{
                let processors=self.virtual_property("io.netty.availableProcessors")
                    .and_then(|v|v.trim().parse().ok()).unwrap_or_else(available_processors);
                if processors<=0{return Err(Fault::new("java/lang/IllegalArgumentException","invalid processor count"));}
                Value::Int(processors)
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}

pub(in crate::java) fn available_processors()->i32{
    std::thread::available_parallelism().map_or(1,|n|n.get() as i32)
}
