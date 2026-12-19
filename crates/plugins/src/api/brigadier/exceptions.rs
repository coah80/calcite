use super::{SIMPLE_EXCEPTION,SYNTAX,reader::byte_offset};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const DYNAMIC:&str="com/mojang/brigadier/exceptions/DynamicCommandExceptionType";
const DYNAMIC_2:&str="com/mojang/brigadier/exceptions/Dynamic2CommandExceptionType";
const DYNAMIC_3:&str="com/mojang/brigadier/exceptions/Dynamic3CommandExceptionType";
const DYNAMIC_4:&str="com/mojang/brigadier/exceptions/Dynamic4CommandExceptionType";
const DYNAMIC_N:&str="com/mojang/brigadier/exceptions/DynamicNCommandExceptionType";
const LITERAL:&str="com/mojang/brigadier/LiteralMessage";
const TYPE:&str="com/mojang/brigadier/exceptions/CommandExceptionType";

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(LITERAL,"com/mojang/brigadier/Message")|(DYNAMIC|DYNAMIC_2|DYNAMIC_3|DYNAMIC_4|DYNAMIC_N|SIMPLE_EXCEPTION,TYPE))
}

pub(super) fn native(class:&str)->bool{matches!(class,DYNAMIC|DYNAMIC_2|DYNAMIC_3|DYNAMIC_4|DYNAMIC_N|LITERAL|TYPE)}

fn arity(class:&str)->Option<usize>{
    match class{DYNAMIC_2=>Some(2),DYNAMIC_3=>Some(3),DYNAMIC_4=>Some(4),_=>None}
}

impl Execution<'_>{
    fn syntax_context(&self,input:Value,cursor:i32)->Result<Option<String>>{
        if input==Value::Null||cursor<0{return Ok(None);}
        let text=self.text(input)?;
        let end=byte_offset(text,cursor.min(text.encode_utf16().count() as i32))?;
        let units=text[..end].encode_utf16().collect::<Vec<_>>();
        let start=units.len().saturating_sub(10);
        let mut context=if start>0{"...".to_owned()}else{String::new()};
        context.push_str(&String::from_utf16_lossy(&units[start..]));
        context.push_str("<--[HERE]");
        Ok(Some(context))
    }

    fn syntax_error(&mut self,error:Value,kind:Value,raw:Value,input:Value,cursor:i32)->Result<()>{
        let mut text=match self.text(raw){
            Ok(text)=>text.to_owned(),
            Err(_)=>{
                let message=self.virtual_call(raw,"getString","()Ljava/lang/String;",&[])?;
                self.text(message)?.to_owned()
            }
        };
        if let Some(context)=self.syntax_context(input,cursor)?{text.push_str(&format!(" at position {cursor}: {context}"));}
        self.object_mut(error)?.data=Data::Text(text);
        self.put(error,"type",kind)?;
        self.put(error,"message",raw)?;
        self.put(error,"input",input)?;
        self.put(error,"cursor",Value::Int(cursor))
    }

    pub(super) fn brigadier_exception(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let value=match (m.class,m.name){
            (LITERAL,"<init>")=>{
                let text=self.text(arg(args,0)?)?.to_owned();
                self.object_mut(this)?.data=Data::Text(text);
                Null
            }
            (LITERAL,"getString"|"toString")=>self.string(self.text(this)?.to_owned())?,
            (SIMPLE_EXCEPTION|DYNAMIC|DYNAMIC_2|DYNAMIC_3|DYNAMIC_4|DYNAMIC_N,"<init>")=>{
                self.put(this,"factory",arg(args,0)?)?;
                Null
            }
            (SIMPLE_EXCEPTION|DYNAMIC|DYNAMIC_2|DYNAMIC_3|DYNAMIC_4|DYNAMIC_N,"create"|"createWithContext")=>{
                let context=m.name=="createWithContext";
                let factory=self.field(this,"factory");
                let inputs=args.get(usize::from(context)..).unwrap_or_default();
                let raw=if m.class==DYNAMIC{
                    self.virtual_call(factory,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[arg(inputs,0)?])?
                }else if let Some(count)=arity(m.class){
                    if inputs.len()!=count{return Err(Fault::invalid("wrong number of exception arguments"));}
                    let descriptor=format!("({})Lcom/mojang/brigadier/Message;","Ljava/lang/Object;".repeat(count));
                    self.virtual_call(factory,"apply",&descriptor,inputs)?
                }else if m.class==DYNAMIC_N{
                    let values=if m.descriptor.contains("[Ljava/lang/Object;"){arg(inputs,0)?}else{self.allocate("[Ljava/lang/Object;",Data::Values(inputs.to_vec()))?};
                    self.virtual_call(factory,"apply","([Ljava/lang/Object;)Lcom/mojang/brigadier/Message;",&[values])?
                }else if factory!=Null{factory}else{
                    self.allocate(LITERAL,Data::Text(self.text(this)?.to_owned()))?
                };
                let (input,cursor)=if context{
                    let reader=arg(args,0)?;
                    (self.field(reader,"input"),self.field(reader,"cursor").int()?)
                }else{(Null,-1)};
                let error=self.new_object(SYNTAX)?;
                self.syntax_error(error,this,raw,input,cursor)?;
                error
            }
            (SYNTAX,"<init>")=>{
                let cursor=args.get(3).copied().unwrap_or(Value::Int(-1)).int()?;
                self.syntax_error(this,arg(args,0)?,arg(args,1)?,args.get(2).copied().unwrap_or_default(),cursor)?;
                Null
            }
            (SYNTAX,"getCursor")=>Value::Int(self.field(this,"cursor").int().unwrap_or(-1)),
            (SYNTAX,"getInput"|"getType")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (SYNTAX,"getRawMessage")=>{
                let raw=self.field(this,"message");
                if raw==Null{
                    let message=self.text(this).map_err(|_|Fault::invalid("missing syntax message"))?.to_owned();
                    self.allocate(LITERAL,Data::Text(message))?
                }else{raw}
            }
            (SYNTAX,"getContext")=>match self.syntax_context(self.field(this,"input"),self.field(this,"cursor").int().unwrap_or(-1))?{
                Some(context)=>self.string(context)?,
                None=>Null
            },
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
