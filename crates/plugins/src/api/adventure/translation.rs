use super::{Content,Message};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const TRANSLATION:&str="net/kyori/adventure/text/TranslatableComponent";
pub(super) const TRANSLATION_BUILDER:&str="net/kyori/adventure/text/TranslatableComponent$Builder";
pub(super) const ARGUMENT:&str="net/kyori/adventure/text/TranslationArgument";

impl Execution<'_>{
    pub(super) fn add_arguments(&mut self,arguments:&mut Vec<Message>,bytes:&mut usize,items:&[Value])->Result<()>{
        for value in self.resolver_inputs(items){
            let message=self.message(value)?;
            *bytes+=message.size();
            if *bytes>1<<20{return Err(Fault::invalid("translation arguments exceed component limit"));}
            arguments.push(message);
        }
        Ok(())
    }

    pub(super) fn translation_builder(&mut self)->Result<Value>{
        let message=Message::content(Content::Language{key:String::new(),fallback:None,arguments:Vec::new()});
        self.allocate(TRANSLATION_BUILDER,Data::Rich(Box::new(message)))
    }

    pub(super) fn translation_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        if m.class==ARGUMENT{
            return Ok(Some(match m.name{
                "component"|"numeric"|"bool"|"string"=>{
                    let value=arg(args,0)?;
                    let message=if m.name=="component"{self.message(value)?}else{
                        Message::literal(&self.describe(value,m.arguments().next().unwrap_or_default())?)
                    };
                    let argument=self.allocate(ARGUMENT,Data::Rich(Box::new(message)))?;
                    let value=self.adapt(value,"Ljava/lang/Object;")?;
                    self.put(argument,"value",value)?;
                    argument
                }
                "value"=>self.field(this,"value"),
                "asComponent"=>{let message=self.message(this)?;self.component(message)?}
                _=>return Ok(None)
            }));
        }
        let original=self.message(this)?;
        if m.name=="toBuilder"{return self.copy_object(this,TRANSLATION_BUILDER).map(Some);}
        let Some(Content::Language{mut key,mut fallback,mut arguments})=original.root_content().cloned()else{
            return Err(Fault::invalid("expected translatable component"));
        };
        if args.is_empty(){
            let answer=match m.name{
                "key"=>self.string(key)?,
                "fallback"=>if let Some(value)=fallback{self.string(value)?}else{Null},
                _=>{
                    let mut items=Vec::new();
                    for argument in arguments{
                        let value=self.component(argument)?;
                        if m.name=="args"{items.push(value);}else{
                            let item=self.copy_object(value,ARGUMENT)?;
                            self.put(item,"value",value)?;
                            items.push(item);
                        }
                    }
                    self.list(items)?
                }
            };
            return Ok(Some(answer));
        }
        match m.name{
            "key"=>key=self.text(args[0])?.to_owned(),
            "fallback"=>fallback=if args[0]==Null{None}else{Some(self.text(args[0])?.to_owned())},
            "args"|"arguments"=>{
                arguments.clear();
                self.add_arguments(&mut arguments,&mut 0,args)?;
            }
            _=>return Ok(None)
        }
        let message=original.with_root(Content::Language{key,fallback,arguments});
        self.build_component(this,message).map(Some)
    }
}
