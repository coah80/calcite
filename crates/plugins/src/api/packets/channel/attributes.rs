use super::{Execution,Member,Value,Result,Fault,arg};

const ATTR:&str="io/netty/util/Attribute";
const KEY:&str="io/netty/util/AttributeKey";
const MAP:&str="io/netty/util/AttributeMap";

pub(super) fn native(name:&str)->bool{matches!(name,KEY|MAP|ATTR)}

impl Execution<'_>{
    pub(super) fn netty_attribute(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (KEY,"valueOf"|"newInstance"|"exists")=>{
                let mut name=self.text(first()?)?.to_owned();
                if args.len()==2{name=format!("{}#{}",name.replace('/',"."),self.text(arg(args,1)?)?);}
                if name.is_empty()||name.len()>1024{return Err(Fault::new("java/lang/IllegalArgumentException","invalid attribute name"));}
                let key=self.named(KEY,&name)?;
                let exists=self.field(key,"declared").truth();
                if m.name=="exists"{return Ok(Some(exists.into()));}
                if m.name=="newInstance"&&exists{return Err(Fault::new("java/lang/IllegalArgumentException","duplicate attribute name"));}
                self.put(key,"declared",true.into())?;
                key
            }
            (KEY,"name"|"toString")=>self.string(self.text(this)?.to_owned())?,
            (_,"attr"|"hasAttr")=>{
                let key=first()?;
                let name=format!("attribute:{}",self.text(key)?);
                let value=self.field(this,&name);
                if m.name=="hasAttr"{(value!=Null).into()}else if value!=Null{value}
                else{
                    let attr=self.new_object(ATTR)?;
                    self.put(attr,"key",key)?;
                    self.put(attr,"owner",this)?;
                    self.put(this,&name,attr)?;
                    attr
                }
            }
            (ATTR,"key"|"get")=>self.field(this,if m.name=="key"{"key"}else{"value"}),
            (ATTR,"set"|"setIfAbsent"|"getAndSet"|"compareAndSet"|"remove"|"getAndRemove")=>{
                let old=self.field(this,"value");
                if m.name=="setIfAbsent"&&old!=Null{return Ok(Some(old));}
                if m.name=="compareAndSet"&&old!=first()?{return Ok(Some(false.into()));}
                let value=if matches!(m.name,"remove"|"getAndRemove"){
                    let owner=self.field(this,"owner");
                    let name=format!("attribute:{}",self.text(self.field(this,"key"))?);
                    if self.field(owner,&name)==this{self.put(owner,&name,Null)?;}
                    Null
                }else{arg(args,usize::from(m.name=="compareAndSet"))?};
                self.put(this,"value",value)?;
                match m.name{
                    "compareAndSet"=>true.into(),
                    "set"|"remove"=>Null,
                    _=>old,
                }
            }
            _=>return Ok(None)
        }))
    }
}
