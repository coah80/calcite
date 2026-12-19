use super::{ENV, WORLD, WORLD_API};
use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

pub(in crate::api) const CREATOR:&str="org/bukkit/WorldCreator";
const TYPE:&str="org/bukkit/WorldType";
const TRI_STATE:&str="net/kyori/adventure/util/TriState";
const PROPERTIES:[&str;10]=["name","key","seed","environment","type","generator","biomeProvider","generatorSettings","generateStructures","hardcore"];

impl Execution<'_>{
    fn creator_defaults(&mut self,creator:Value,name:Value,key:Value)->Result<()>{
        if name==Value::Null||key==Value::Null{return Err(Fault::null());}
        let seed=self.new_object("java/util/Random")?;
        self.library(Member::new("java/util/Random","<init>","()V"),seed,&[])?;
        let seed=self.virtual_call(seed,"nextLong","()J",&[])?;
        let environment=self.enum_value(ENV,"NORMAL")?;
        let kind=self.enum_value(TYPE,"NORMAL")?;
        let settings=self.string("")?;
        let keep=self.enum_value(TRI_STATE,"NOT_SET")?;
        for (field,value) in [("name",name),("key",key),("seed",seed),("environment",environment),("type",kind),
            ("generatorSettings",settings),("generateStructures",true.into()),("hardcore",false.into()),("keepSpawnLoaded",keep)]{
            self.put(creator,field,value)?;
        }
        Ok(())
    }

    fn creator_key(&mut self,name:Value)->Result<Value>{
        let text=self.text(name)?.to_owned();
        let main=self.server()?.world(0).map(|world|world.name);
        if main.as_deref()==Some(text.as_str()){return self.key("minecraft:overworld");}
        let path=text.to_lowercase().replace(' ',"_");
        self.key(&format!("minecraft:{path}"))
    }

    fn new_creator(&mut self,name:Value,key:Value)->Result<Value>{
        let creator=self.new_object(CREATOR)?;
        self.creator_defaults(creator,name,key)?;
        Ok(creator)
    }

    pub(in crate::api) fn create_world(&mut self,creator:Value)->Result<Value>{
        let name=self.field(creator,"name");
        let found=self.find_world(name)?;
        if found!=Value::Null{return Ok(found);}
        let key=self.field(creator,"key");
        let found=self.find_world(key)?;
        if found!=Value::Null{return Ok(found);}
        let label=self.text(name)?.to_owned();
        Err(Fault::new("java/lang/UnsupportedOperationException",format!("Calcite cannot create world {label} while running; only loaded worlds can be returned")))
    }

    pub(in crate::api) fn world_creator(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match m.name{
            "<init>"=>{
                let (name,key)=match args{
                    [name,key]=>(*name,*key),
                    [input] if self.vm.heap.class(*input)?=="java/lang/String"=>(*input,self.creator_key(*input)?),
                    [key]=>{
                        let text=self.text(*key)?.to_owned();
                        let name=self.string(text.rsplit(':').next().unwrap_or(&text).to_owned())?;
                        (name,*key)
                    }
                    _=>return Ok(None),
                };
                self.creator_defaults(this,name,key)?;
                Value::Null
            }
            "name" if this==Value::Null=>{
                let key=self.creator_key(first()?)?;
                self.new_creator(first()?,key)?
            }
            "ofKey"=>{
                let text=self.text(first()?)?.to_owned();
                let name=self.string(text.rsplit(':').next().unwrap_or(&text).to_owned())?;
                self.new_creator(name,first()?)?
            }
            "ofNameAndKey"=>self.new_creator(first()?,arg(args,1)?)?,
            "copy"=>{
                let source=first()?;
                if self.is_instance(source,WORLD_API)?||self.vm.heap.class(source)?==WORLD{
                    let index=self.level_index(source)?;
                    let world=self.server()?.world(index).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","unknown world"))?;
                    let environment=self.virtual_call(source,"getEnvironment","()Lorg/bukkit/World$Environment;",&[])?;
                    let kind=self.virtual_call(source,"getWorldType","()Lorg/bukkit/WorldType;",&[])?;
                    let key=self.key(&world.key)?;
                    let name=self.string(world.name)?;
                    for (field,value) in [("name",name),("key",key),("seed",Value::Long(world.seed)),("environment",environment),("type",kind),
                        ("generateStructures",world.generates_structures.into()),("hardcore",world.hardcore.into())]{
                        self.put(this,field,value)?;
                    }
                }else{
                    for field in PROPERTIES.into_iter().skip(2).chain(["keepSpawnLoaded"]){self.put(this,field,self.field(source,field))?;}
                }
                this
            }
            "generator" if args.first().is_some_and(|&input|self.vm.heap.class(input).ok()==Some("java/lang/String"))=>{
                self.put(this,"generatorName",first()?)?;
                this
            }
            "seed" if args.is_empty()=>{
                let seed=self.field(this,"seed");
                if seed==Value::Null{Value::Long(0)}else{seed}
            }
            "keepSpawnLoaded" if args.is_empty()=>self.field(this,"keepSpawnLoaded"),
            "keepSpawnLoaded"=>{self.put(this,"keepSpawnLoaded",first()?)?;this}
            name if PROPERTIES.contains(&name)=>{
                if args.is_empty(){
                    let value=self.field(this,name);
                    if matches!(name,"generateStructures"|"hardcore"){value.truth().into()}else{value}
                }else{
                    if matches!(name,"environment"|"type"|"generatorSettings")&&first()?==Value::Null{return Err(Fault::null());}
                    self.put(this,name,first()?)?;
                    this
                }
            }
            "createWorld"=>self.create_world(this)?,
            "getGeneratorForName"=>Value::Null,
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
