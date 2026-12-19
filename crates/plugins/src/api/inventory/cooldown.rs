use calcite_nbt::{Compound,Tag};
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

pub(super) const KEY:&str="minecraft:use_cooldown";
pub(super) const VALUE:&str="io/papermc/paper/datacomponent/item/UseCooldown";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/UseCooldown$Builder";
const GROUP:&str="cooldownGroup";

impl Execution<'_>{
    fn use_cooldown_object(&mut self,class:&str,seconds:f32,group:Option<&str>)->Result<Value>{
        if seconds.is_nan()||seconds<=0.0{return Err(illegal("cooldown seconds must be positive"));}
        let cooldown=self.new_object(class)?;
        self.put(cooldown,"seconds",Value::Float(seconds))?;
        let group=match group{Some(id)=>self.key(id)?,None=>Value::Null};
        self.put(cooldown,GROUP,group)?;
        Ok(cooldown)
    }

    pub(super) fn use_cooldown_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(fields)=tag else{return Err(illegal("invalid use cooldown"))};
        self.use_cooldown_object(VALUE,fields.float("seconds").unwrap_or(0.0),fields.string("cooldown_group"))
    }

    pub(super) fn use_cooldown_tag(&mut self,cooldown:Value)->Result<Tag>{
        let mut fields=Compound::new();
        fields.insert("seconds".into(),Tag::Float(self.field(cooldown,"seconds").float()?));
        let group=self.field(cooldown,GROUP);
        if group!=Value::Null{
            let id=self.virtual_call(group,"asString","()Ljava/lang/String;",&[])?;
            fields.insert("cooldown_group".into(),Tag::String(self.text(id)?.into()));
        }
        Ok(Tag::Compound(fields))
    }

    pub(super) fn use_cooldown_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match m.name{
            "useCooldown"=>self.use_cooldown_object(BUILDER,arg(args,0)?.float()?,None)?,
            "seconds"|GROUP if args.is_empty()=>self.field(this,m.name),
            GROUP=>{self.put(this,GROUP,arg(args,0)?)?;this}
            "build"=>{
                let cooldown=self.new_object(VALUE)?;
                for field in ["seconds",GROUP]{self.put(cooldown,field,self.field(this,field))?;}
                cooldown
            }
            _=>return Ok(None),
        }))
    }
}
