use std::collections::VecDeque;

use super::{CLICK,Message};
use crate::vm::{Data,Execution,Fault,Result,Value};

impl Execution<'_>{
    pub(super) fn click_event(&mut self,action:&str,input:Value)->Result<Value>{
        let click=self.allocate(CLICK,Data::Text(action.into()))?;
        self.put(click,"input",input)?;
        Ok(click)
    }

    pub(super) fn traverse_components(&mut self,message:Message,method:&str,args:&[Value])->Result<Value>{
        let children_only=method=="children";
        let breadth=args.first().is_some_and(|&v|self.text(v).ok()==Some("BREADTH_FIRST"));
        let flags=if let Some(&flags)=args.get(1){self.iterable_items(flags)?}else{Vec::new()};
        let include=|flag:&str|flags.iter().any(|&f|self.text(f).ok()==Some(flag));
        let hover=include("INCLUDE_HOVER_SHOW_TEXT_COMPONENT");
        let entities=include("INCLUDE_HOVER_SHOW_ENTITY_NAME");
        let arguments=include("INCLUDE_TRANSLATABLE_COMPONENT_ARGUMENTS");
        let mut queue=VecDeque::from([message]);
        let mut values=Vec::new();
        while let Some(node)=queue.pop_front(){
            self.charge(4)?;
            let mut children=Vec::new();
            if node.parts().nth(1).is_some(){
                for (text,style) in node.parts(){
                    let mut child=Message::default();
                    child.push(text,style);
                    children.push(child);
                }
            }else if !children_only&&let Some((_,style))=node.parts().next(){
                if arguments{children.extend_from_slice(style.arguments());}
                match &style.hover{
                    Some(crate::message::Hover::Text(inner)) if hover=>children.push(inner.as_ref().clone()),
                    Some(crate::message::Hover::Entity{name:Some(inner),..}) if entities=>children.push(inner.as_ref().clone()),
                    _=>{}
                }
            }
            if values.len()+queue.len()+children.len()>65536{return Err(Fault::invalid("too many component children"));}
            if children_only{
                for child in children{values.push(self.component(child)?);}
                break;
            }
            values.push(self.component(node)?);
            if breadth{queue.extend(children);}
            else{for child in children.into_iter().rev(){queue.push_front(child);}}
        }
        if method=="iterator"{self.iterator_of(values)}else{self.list(values)}
    }
}
