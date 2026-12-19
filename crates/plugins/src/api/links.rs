use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

const LINKS:&str="org/bukkit/ServerLinks";
const LINK:&str="org/bukkit/ServerLinks$ServerLink";
pub(super) const TYPE:&str="org/bukkit/ServerLinks$Type";
pub(super) const TYPES:[&str;10]=["REPORT_BUG","COMMUNITY_GUIDELINES","SUPPORT","STATUS","FEEDBACK","COMMUNITY","WEBSITE","FORUMS","NEWS","ANNOUNCEMENTS"];

pub(super) fn native(class:&str)->bool{
    matches!(class,LINKS|LINK)
}

impl Execution<'_>{
    fn link_list(&mut self,links:Value)->Result<Value>{
        let list=self.field(links,"links");
        if list!=Value::Null{return Ok(list);}
        let list=self.list(Vec::new())?;
        self.put(links,"links",list)?;
        Ok(list)
    }

    fn server_link(&mut self,label:Value,url:Value)->Result<Value>{
        if label==Value::Null||url==Value::Null{return Err(Fault::null());}
        let link=self.new_object(LINK)?;
        if self.vm.heap.class(label)?==TYPE{
            self.put(link,"type",label)?;
            let key=format!("known_server_link.{}",self.text(label)?.to_ascii_lowercase());
            let name=self.component(crate::Message::content(crate::message::Content::Language{key,fallback:None,arguments:Vec::new()}))?;
            self.put(link,"displayName",name)?;
        }else if self.vm.heap.class(label)?=="java/lang/String"{
            let message=crate::Message::legacy(self.text(label)?,'§');
            let name=self.component(message)?;
            self.put(link,"displayName",name)?;
        }else{
            self.put(link,"displayName",label)?;
        }
        self.put(link,"url",url)?;
        Ok(link)
    }

    pub(super) fn links_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (_,"getServerLinks") if !native(m.class)=>self.named(LINKS,"server")?,
            (LINKS,"getLinks")=>{
                let list=self.link_list(this)?;
                let items=self.iterable_items(list)?;
                let copy=self.list(items)?;
                self.put(copy,"immutable",true.into())?;
                copy
            }
            (LINKS,"getLink")=>{
                let list=self.link_list(this)?;
                let mut found=Value::Null;
                for link in self.iterable_items(list)?{
                    if self.field(link,"type")==first()?{found=link;break;}
                }
                found
            }
            (LINKS,"addLink"|"setLink")=>{
                let link=self.server_link(first()?,arg(args,1)?)?;
                let list=self.link_list(this)?;
                let mut items=self.iterable_items(list)?;
                let typed=self.field(link,"type");
                let existing=if m.name=="setLink"{items.iter().position(|&item|self.field(item,"type")==typed)}else{None};
                match existing{Some(index)=>items[index]=link,None=>items.push(link)}
                let list=self.list(items)?;
                self.put(this,"links",list)?;
                link
            }
            (LINKS,"removeLink")=>{
                let list=self.link_list(this)?;
                let mut items=self.iterable_items(list)?;
                let before=items.len();
                items.retain(|&item|item!=first().unwrap_or_default());
                let removed=items.len()!=before;
                let list=self.list(items)?;
                self.put(this,"links",list)?;
                removed.into()
            }
            (LINKS,"copy")=>{
                let list=self.link_list(this)?;
                let items=self.iterable_items(list)?;
                let copy=self.new_object(LINKS)?;
                let list=self.list(items)?;
                self.put(copy,"links",list)?;
                copy
            }
            (LINK,"getType"|"type")=>self.field(this,"type"),
            (LINK,"getDisplayName"|"displayName")=>self.field(this,"displayName"),
            (LINK,"getUrl"|"url")=>self.field(this,"url"),
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
