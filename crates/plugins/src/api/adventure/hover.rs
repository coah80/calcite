use std::sync::Arc;

use super::{HOVER,Hover};
use crate::Item;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const SHOW_ENTITY:&str="net/kyori/adventure/text/event/HoverEvent$ShowEntity";
const SHOW_ITEM:&str="net/kyori/adventure/text/event/HoverEvent$ShowItem";
const ACTION:&str="net/kyori/adventure/text/event/HoverEvent$Action";
const SOURCE:&str="net/kyori/adventure/text/event/HoverEventSource";

impl Execution<'_>{
    pub(super) fn hover_value(&mut self,value:Value)->Result<Hover>{
        if self.field(value,"entityType")!=Value::Null{
            let kind=self.text(self.field(value,"entityType"))?.to_owned();
            let id=self.id(self.field(value,"entityId"))?;
            let text=self.field(value,"entityName");
            let name=if text==Value::Null{None}else{Some(Arc::new(self.message(text)?))};
            if name.as_ref().is_some_and(|n|n.depth()>=32){return Err(Fault::invalid("hover nesting limit exceeded"));}
            Ok(Hover::Entity{kind,id,name})
        }else if let Data::Item(item)=&self.object(value)?.data{
            Ok(Hover::Item(Arc::new(item.as_ref().clone())))
        }else{
            let message=self.message(value)?;
            if message.depth()>=32{return Err(Fault::invalid("hover nesting limit exceeded"));}
            Ok(Hover::Text(Arc::new(message)))
        }
    }

    pub(super) fn hover_object(&mut self,hover:&Hover)->Result<Value>{
        self.allocate(HOVER,match hover{
            Hover::Entity{kind,id,name}=>{
                let ty=self.key(kind)?;
                let id=self.uuid(*id)?;
                let name=match name{Some(name)=>self.component(name.as_ref().clone())?,None=>Value::Null};
                return self.entity_hover(HOVER,&[ty,id,name]);
            }
            Hover::Text(text)=>Data::Rich(Box::new(text.as_ref().clone())),
            Hover::Item(item)=>Data::Item(Box::new(item.as_ref().clone())),
        })
    }

    fn entity_hover(&mut self,class:&str,args:&[Value])->Result<Value>{
        let value=self.new_object(class)?;
        for (key,&item) in ["entityType","entityId","entityName"].iter().zip(args){self.put(value,key,item)?;}
        Ok(value)
    }

    fn hover_payload(&mut self,event:Value)->Result<Value>{
        match self.hover_value(event)?{
            Hover::Entity{..}=>self.copy_object(event,SHOW_ENTITY),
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
            (HOVER,"showEntity") if args.len()==1=>self.copy_object(first()?,HOVER)?,
            (HOVER,"showEntity")|(SHOW_ENTITY,"of")=>self.entity_hover(m.class,args)?,
            (SHOW_ENTITY,"type"|"id"|"name")=>{
                let key=match m.name{"type"=>"entityType","id"=>"entityId",_=>"entityName"};
                if args.is_empty(){self.field(this,key)}else{
                    let copy=self.copy_object(this,SHOW_ENTITY)?;
                    self.put(copy,key,first()?)?;
                    copy
                }
            }
            (HOVER,"value")=>self.hover_payload(this)?,
            (HOVER|SOURCE,"asHoverEvent")=>self.item_hover(this,args.first().copied())?,
            (HOVER,"action")=>{
                let action=if self.field(this,"entityType")!=Value::Null{"SHOW_ENTITY"}else if matches!(&self.object(this)?.data,Data::Item(_)){"SHOW_ITEM"}else{"SHOW_TEXT"};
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
