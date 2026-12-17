use super::{BUILDER,COMPONENT,Message,TEXT};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const CONFIG:&str="net/kyori/adventure/text/TextReplacementConfig";
const RULE:&str="net/kyori/adventure/text/TextReplacementConfig$Builder";

#[derive(Default)]
struct Progress{
    matches:i32,
    replacements:i32,
    stopped:bool,
}

impl Execution<'_>{
    fn replacement_config(&mut self,builder:Value)->Result<Value>{
        if self.field(builder,"match")==Value::Null||self.field(builder,"mode")==Value::Null{
            return Err(Fault::new("java/lang/IllegalStateException","a match and replacement are required"));
        }
        self.copy_object(builder,CONFIG)
    }

    pub(super) fn replacement_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (CONFIG,"builder")=>self.new_object(RULE)?,
            (CONFIG,"toBuilder")=>self.copy_object(this,RULE)?,
            (CONFIG,"matchPattern")=>self.field(this,"match"),
            (RULE,"match"|"matchLiteral")=>{
                let pattern=first()?;
                let compiled=if self.vm.heap.class(pattern)?=="java/util/regex/Pattern"{pattern}else{
                    let source=self.text(pattern)?.to_owned();
                    self.regex_pattern(&source,if m.name=="matchLiteral"{16}else{0})?
                };
                self.put(this,"match",compiled)?;
                this
            }
            (RULE,"replacement")=>{
                let mode=match m.arguments().next(){
                    Some("Ljava/util/function/Function;")=>1,
                    Some("Ljava/util/function/BiFunction;")=>2,
                    _=>0,
                };
                self.put(this,"mode",Int(mode))?;
                self.put(this,"replacement",first()?)?;
                this
            }
            (RULE,"once"|"times")=>{
                let count=if m.name=="once"{1}else{first()?.int()?};
                self.put(this,"count",Int(count))?;
                self.put(this,"condition",Null)?;
                this
            }
            (RULE,"condition")=>{
                self.put(this,"condition",first()?)?;
                self.put(this,"withMatch",m.descriptor.contains("$Condition;").into())?;
                self.put(this,"count",Null)?;
                this
            }
            (RULE,"build")=>self.replacement_config(this)?,
            (COMPONENT|TEXT,"replaceText")=>{
                let rule=if m.descriptor.contains("Ljava/util/function/Consumer;"){
                    let builder=self.new_object(RULE)?;
                    self.virtual_call(first()?,"accept","(Ljava/lang/Object;)V",&[builder])?;
                    self.replacement_config(builder)?
                }else{first()?};
                let input=self.message(this)?;
                let result=self.replace_text(&input,rule,&mut Progress::default())?;
                self.component(result)?
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    fn replacement_allowed(&mut self,rule:Value,matcher:Value,progress:&mut Progress)->Result<bool>{
        use Value::Int;
        progress.matches+=1;
        let condition=self.field(rule,"condition");
        if condition==Value::Null{return Ok(true);}
        let result=if self.field(rule,"withMatch").truth(){
            self.virtual_call(condition,"shouldReplace","(Ljava/util/regex/MatchResult;II)Lnet/kyori/adventure/text/PatternReplacementResult;",
                &[matcher,Int(progress.matches),Int(progress.replacements)])?
        }else{
            self.virtual_call(condition,"apply","(II)Ljava/lang/Object;",&[Int(progress.matches),Int(progress.replacements)])?
        };
        let action=self.text(result)?;
        progress.stopped=action=="STOP";
        Ok(action=="REPLACE")
    }

    fn substitute(&mut self,rule:Value,matched:&str,matcher:Value)->Result<Value>{
        let replacement=self.field(rule,"replacement");
        let mode=self.field(rule,"mode").int()?;
        if mode==0{return Ok(replacement);}
        let builder=self.allocate(BUILDER,Data::Rich(Box::new(Message::literal(matched))))?;
        if mode==1{self.virtual_call(replacement,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[builder])}
        else{
            let snapshot=self.copy_object(matcher,"java/util/regex/Matcher")?;
            self.virtual_call(replacement,"apply","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[snapshot,builder])
        }
    }

    fn replace_text(&mut self,input:&Message,rule:Value,progress:&mut Progress)->Result<Message>{
        let pattern=self.field(rule,"match");
        if pattern==Value::Null{return Err(Fault::invalid("missing text pattern"));}
        let limit=self.field(rule,"count").int().unwrap_or(i32::MAX);
        let mut output=Message::default();
        for (text,style) in input.parts(){
            let scope=self.vm.heap.scope();
            let mut from=0;
            if progress.replacements<limit && !progress.stopped {
                let source=self.string(text)?;
                let matcher=self.regex_matcher(pattern,source)?;
                while progress.replacements<limit&&!progress.stopped && let Some((start,end))=self.next_span(matcher)?{
                    self.charge(16)?;
                    if !self.replacement_allowed(rule,matcher,progress)?{continue;}
                    let matched=self.substitute(rule,&text[start..end],matcher)?;
                    output.push(&text[from..start],style);
                    if matched!=Value::Null{
                        let message=if self.vm.heap.class(matched)?=="java/lang/String"{Message::literal(self.text(matched)?)}else{self.message(matched)?};
                        output.append(&message,style);
                    }
                    progress.replacements+=1;
                    from=end;
                }
            }
            output.push(&text[from..],style);
            self.vm.heap.leave(scope);
        }
        Ok(output)
    }
}
