use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const SCHEMA:&str="net/kyori/option/OptionSchema";
const MUTABLE:&str="net/kyori/option/OptionSchema$Mutable";
const OPTION:&str="net/kyori/option/Option";
const BUILDER:&str="net/kyori/option/OptionState$Builder";
const STATE:&str="net/kyori/option/OptionState";
const SOURCE:&str="net/kyori/option/value/ValueSource";
const TYPE:&str="net/kyori/option/value/ValueType";

impl Execution<'_>{
    fn property_option(&mut self,source:Value,key:Value)->Result<Value>{
        use Value::Null;
        if self.field(source,"environment").truth(){return Ok(Null);}
        let id=self.text(self.field(key,"id"))?;
        let name=self.string(format!("{}{id}",self.text(self.field(source,"prefix"))?))?;
        let value=self.invoke(Member::new("java/lang/System","getProperty","(Ljava/lang/String;)Ljava/lang/String;"),None,&[name],true)?;
        if value==Null{return Ok(Null);}
        let class=self.text(self.field(key,"type"))?.to_owned();
        if class=="java/lang/String"{return Ok(value);}
        let desc=format!("(Ljava/lang/String;)L{class};");
        self.invoke(Member::new(&class,"valueOf",&desc),None,&[value],true)
    }

    pub(in crate::api) fn option_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (SCHEMA,"emptySchema")=>self.allocate(MUTABLE,Data::Values(Vec::new()))?,
            (SCHEMA,"childSchema")=>self.copy_object(first()?,MUTABLE)?,
            (MUTABLE,"frozenView")=>self.copy_object(this,SCHEMA)?,
            (MUTABLE,"booleanOption"|"intOption"|"longOption"|"stringOption"|"enumOption")=>{
                let id=first()?;
                for &option in self.vm.heap.values(this)?.iter(){
                    if self.text(self.field(option,"id"))?==self.text(id)?{
                        return Err(Fault::new("java/lang/IllegalArgumentException","duplicate option"));
                    }
                }
                let value=arg(args,1)?;
                let (class,default)=match m.name{
                    "booleanOption"=>("java/lang/Boolean",self.boxed("java/lang/Boolean",value)?),
                    "intOption"=>("java/lang/Integer",self.boxed("java/lang/Integer",value)?),
                    "longOption"=>("java/lang/Long",self.boxed("java/lang/Long",value)?),
                    "stringOption"=>("java/lang/String",value),
                    _=>("",arg(args,2)?)
                };
                let class=if class.is_empty(){value}else{self.vm.heap.class_object(self.owner,class)?};
                let option=self.new_object(OPTION)?;
                self.put(option,"id",id)?;
                self.put(option,"default",default)?;
                self.put(option,"type",class)?;
                self.vm.heap.reserve(size_of::<Value>())?;
                self.vm.heap.values_mut(this)?.push(option);
                option
            }
            (OPTION,"id")=>self.field(this,"id"),
            (OPTION,"defaultValue")=>self.field(this,"default"),
            (OPTION,"valueType")=>self.copy_object(this,TYPE)?,
            (TYPE,"type")=>self.field(this,"type"),
            (SCHEMA|MUTABLE,"stateBuilder"|"defaultState")=>{
                let value=self.allocate(if m.name=="stateBuilder"{BUILDER}else{STATE},Data::Map(Vec::new()))?;
                self.put(value,"schema",this)?;
                value
            }
            (SOURCE,"systemProperty"|"environmentVariable")=>{
                let source=self.new_object(SOURCE)?;
                self.put(source,"environment",(m.name=="environmentVariable").into())?;
                self.put(source,"prefix",first()?)?;
                source
            }
            (SOURCE,"value")=>self.property_option(this,first()?)?,
            (BUILDER,"value")=>{self.map_put(this,first()?,arg(args,1)?)?;this}
            (BUILDER,"values")=>{
                let source=first()?;
                if self.vm.heap.class(source)?==STATE{
                    for (key,value) in self.pairs(source)?.to_vec(){self.map_put(this,key,value)?;}
                }else{
                    let schema=self.field(this,"schema");
                    for option in self.vm.heap.values(schema)?.to_vec(){
                        let value=self.virtual_call(source,"value","(Lnet/kyori/option/Option;)Ljava/lang/Object;",&[option])?;
                        if value!=Null{self.map_put(this,option,value)?;}
                    }
                }
                this
            }
            (BUILDER,"build")=>self.copy_object(this,STATE)?,
            (STATE,"toBuilder")=>self.copy_object(this,BUILDER)?,
            (STATE|BUILDER,"schema")=>self.field(this,"schema"),
            (STATE,"value"|"has")=>{
                let option=first()?;
                let value=self.pairs(this)?.iter().find(|pair|pair.0==option).map(|pair|pair.1);
                if m.name=="has"{value.is_some().into()}else{value.unwrap_or_else(||self.field(option,"default"))}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
