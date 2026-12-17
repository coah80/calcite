use super::{arg, COMPONENT, Execution, Fault, Member, Message, Result, Style, Value};

const CONFIG:&str="net/kyori/adventure/text/JoinConfiguration";
const BUILDER:&str="net/kyori/adventure/text/JoinConfiguration$Builder";

pub(super) fn applies(m:Member<'_>)->bool{
    matches!(m.class,CONFIG|BUILDER)||m.class==COMPONENT&&m.name=="join"
}

impl Execution<'_>{
    fn joined_component(&mut self,config:Value,source:Value)->Result<Value>{
        let configured=self.vm.heap.class(config).ok()==Some(CONFIG);
        let option=|exec:&Self,key|if configured{exec.field(config,key)}else{Value::Null};
        let separator=if configured{option(self,"separator")}else{config};
        let final_separator=option(self,"lastSeparator");
        let serial=option(self,"lastSeparatorIfSerial");
        let convertor=option(self,"convertor");
        let predicate=option(self,"predicate");
        let style=option(self,"parentStyle");
        let style=if style==Value::Null{Style::default()}else{self.message(style)?.appearance()};
        let values=self.iterable_items(source)?;
        let mut accepted=Vec::with_capacity(values.len());
        for item in values{
            if item==Value::Null{return Err(Fault::null());}
            if predicate==Value::Null||self.virtual_call(predicate,"test","(Ljava/lang/Object;)Z",&[item])?.truth(){
                let value=if convertor==Value::Null{self.virtual_call(item,"asComponent","()Lnet/kyori/adventure/text/Component;",&[])?}else{
                    self.virtual_call(convertor,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[item])?
                };
                if value==Value::Null{return Err(Fault::null());}
                accepted.push(value);
            }
        }
        let mut output=Message::default();
        let mut append=|exec:&mut Self,value|{
            if value==Value::Null{return Ok(());}
            let item=exec.message(value)?;
            exec.charge(1+item.size()/16)?;
            output.append(&item,&style);
            Ok::<(),Fault>(())
        };
        append(self,option(self,"prefix"))?;
        let count=accepted.len();
        for (index,item) in accepted.into_iter().enumerate(){
            if index>0{
                let final_item=index+1==count;
                let between=if final_item&&count>2&&serial!=Value::Null{serial}
                    else if final_item&&final_separator!=Value::Null{final_separator}
                    else{separator};
                append(self,between)?;
            }
            append(self,item)?;
        }
        append(self,option(self,"suffix"))?;
        self.component(output)
    }

    pub(super) fn join_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let value=match (m.class,m.name){
            (COMPONENT,"join")=>self.joined_component(arg(args,0)?,arg(args,1)?)?,
            (CONFIG,"builder")=>self.new_object(BUILDER)?,
            (CONFIG,"toBuilder")=>self.copy_object(this,BUILDER)?,
            (BUILDER,"build")=>self.copy_object(this,CONFIG)?,
            (CONFIG,"commas"|"newlines"|"noSeparators"|"separator"|"separators") if this==Null=>{
                let config=self.new_object(CONFIG)?;
                let separator=match m.name{
                    "commas"=>self.component(Message::literal(if args.first().is_some_and(|v|v.truth()){", "}else{","}))?,
                    "newlines"=>self.component(Message::literal("\n"))?,
                    _=>args.first().copied().unwrap_or_default()
                };
                self.put(config,"separator",separator)?;
                if let Some(&value)=args.get(1){self.put(config,"lastSeparator",value)?;}
                config
            }
            (_,"separator"|"lastSeparator"|"lastSeparatorIfSerial"|"prefix"|"suffix"|"predicate"|"convertor"|"parentStyle")=>{
                if this==Null{return Ok(None);}
                if let Some(&value)=args.first(){
                    self.put(this,m.name,value)?;
                    this
                }else{
                    let stored=self.field(this,m.name);
                    if stored==Null&&m.name=="parentStyle"{self.style_value(Style::default(),false)?}else{stored}
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
