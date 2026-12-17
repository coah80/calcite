use std::sync::Arc;

use super::{HOVER,Hover};
use crate::Item;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const SHOW_ITEM:&str="net/kyori/adventure/text/event/HoverEvent$ShowItem";
const ACTION:&str="net/kyori/adventure/text/event/HoverEvent$Action";
const SOURCE:&str="net/kyori/adventure/text/event/HoverEventSource";

impl Execution<'_>{
    pub(super) fn hover_value(&mut self,value:Value)->Result<Hover>{
        if let Data::Item(item)=&self.object(value)?.data{
            Ok(Hover::Item(Arc::new(item.as_ref().clone())))
        }else{
            let message=self.message(value)?;
            if message.depth()>=32{return Err(Fault::invalid("hover nesting limit exceeded"));}
            Ok(Hover::Text(Arc::new(message)))
        }
    }

    pub(super) fn hover_object(&mut self,hover:&Hover)->Result<Value>{
        self.allocate(HOVER,match hover{
            Hover::Text(text)=>Data::Rich(Box::new(text.as_ref().clone())),
            Hover::Item(item)=>Data::Item(Box::new(item.as_ref().clone())),
        })
    }

    fn hover_payload(&mut self,event:Value)->Result<Value>{
        match self.hover_value(event)?{
            Hover::Text(text)=>self.component(text.as_ref().clone()),
            Hover::Item(item)=>self.allocate(SHOW_ITEM,Data::Item(Box::new(item.as_ref().clone()))),
        }
    }

    pub(in crate::api) fn item_hover(&mut self,value:Value,operator:Option<Value>)->Result<Value>{
        let payload=if let Some(operator)=operator{
            let payload=self.hover_payload(value)?;
            self.virtual_call(operator,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[payload])?
        }else{value};
        let event=self.hover_value(payload)?;
        self.hover_object(&event)
    }

    pub(super) fn hover_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (HOVER,"value")=>self.hover_payload(this)?,
            (HOVER|SOURCE,"asHoverEvent")=>self.item_hover(this,args.first().copied())?,
            (HOVER,"action")=>{
                let action=if matches!(&self.object(this)?.data,Data::Item(_)){"SHOW_ITEM"}else{"SHOW_TEXT"};
                self.named(ACTION,action)?
            }
            (HOVER,"showItem") if args.len()==1=>self.item_hover(first()?,None)?,
            (HOVER|SHOW_ITEM,"showItem"|"of") if args.len()==2=>{
                let kind=crate::items::material_id(self.text(first()?)?);
                let amount=arg(args,1)?.int()?;
                if !(1..=99).contains(&amount){return Err(Fault::invalid("invalid hover item amount"));}
                self.allocate(m.class,Data::Item(Box::new(Item{kind,amount,encoded:Vec::new()})))?
            }
            (SHOW_ITEM,"item"|"count")=>{
                let mut stack=self.item_data(this)?.clone();
                if args.is_empty(){
                    if m.name=="item"{self.key(&stack.kind)?}else{Value::Int(stack.amount)}
                }else{
                    if m.name=="item"{stack.kind=crate::items::material_id(self.text(first()?)?);}
                    else{stack.amount=first()?.int()?;}
                    self.allocate(SHOW_ITEM,Data::Item(Box::new(stack)))?
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
