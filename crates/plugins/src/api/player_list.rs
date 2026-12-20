use super::PLAYER;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{ChatCompletions,Message};

impl crate::Plugins {
    pub fn chat_display_name(&self,id:u128)->Option<&Message>{
        let player = self.heap.object(*self.bindings.senders.get(&id)?).ok()?;
        match &self.heap.object(player.get("displayName")?).ok()?.data {
            crate::vm::Data::Rich(name) => Some(name),
            _ => None,
        }
    }
}

impl Execution<'_>{
    fn optional_text(&mut self,v:Value)->Result<Option<Message>>{
        if v==Value::Null {Ok(None)}else{self.message(v).map(Some)}
    }

    fn set_list(&mut self,player:Value,name:Value,order:i32)->Result<()> {
        if order<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative player list order"));}
        let text=self.optional_text(name)?;
        let id=self.id(player)?;
        if !self.server_mut()?.update_list(id,text.as_ref(),order){
            return Err(Fault::new("java/lang/IllegalStateException","cannot update player list"));
        }
        self.put(player,"listName",name)?;
        self.put(player,"listOrder",Value::Int(order))
    }

    fn set_header(&mut self,player:Value,header:Value,footer:Value)->Result<()>{
        let first=self.optional_text(header)?.unwrap_or_default();
        let second=self.optional_text(footer)?.unwrap_or_default();
        if !self.server()?.tab_list(self.id(player)?,&first,&second){
            return Err(Fault::new("java/lang/IllegalStateException","cannot update player list header"));
        }
        self.put(player,"listHeader",header)?;
        self.put(player,"listFooter",footer)
    }

    pub(super) fn player_list(&mut self,m:Member<'_>,player:Value,args:&[Value])->Result<Option<Value>>{
        if self.vm.heap.class(player).ok()!=Some(PLAYER){return Ok(None);}
        let first=||arg(args,0);
        let order=self.field(player,"listOrder").int().unwrap_or_default();
        let result=match m.name{
            "addCustomChatCompletions"|"addAdditionalChatCompletions"|"removeCustomChatCompletions"|"removeAdditionalChatCompletions"
            |"setCustomChatCompletions"|"setAdditionalChatCompletions"=>{
                let action=if m.name.starts_with("add"){ChatCompletions::Add}else if m.name.starts_with("remove"){ChatCompletions::Remove}else{ChatCompletions::Set};
                let values=self.iterable_items(first()?)?;
                let entries=values.iter().map(|&value|self.text(value)).collect::<Result<Vec<_>>>()?;
                if entries.len()>65536||entries.iter().map(|s|s.len()+3).sum::<usize>()>1<<20{
                    return Err(Fault::new("java/lang/IllegalArgumentException","too many chat completions"));
                }
                if !self.server()?.chat_completions(self.id(player)?,action,&entries){
                    return Err(Fault::new("java/lang/IllegalStateException","cannot update chat completions"));
                }
                Value::Null
            }
            "getPlayerListOrder"=>Value::Int(order),
            "setPlayerListOrder"=>{self.set_list(player,self.field(player,"listName"),first()?.int()?)?;Value::Null}
            "setPlayerListName"|"playerListName" if !args.is_empty()=>{self.set_list(player,first()?,order)?;Value::Null}
            "setDisplayName"|"displayName" if !args.is_empty()=>{
                let value=first()?;
                let display=if value!=Value::Null && m.name=="setDisplayName" {
                    self.component(Message::legacy(self.text(value)?,'§'))?
                }else{value};
                self.put(player,"displayName",display)?;
                Value::Null
            }
            "getPlayerListName"|"getDisplayName"|"displayName"|"playerListName"|"getPlayerListHeader"|"getPlayerListFooter"
            |"playerListHeader"|"playerListFooter"=>{
                let key=match m.name{
                    "getPlayerListHeader"|"playerListHeader"=>"listHeader",
                    "getPlayerListFooter"|"playerListFooter"=>"listFooter",
                    "getDisplayName"|"displayName"=>"displayName",
                    _=>"listName"
                };
                let value=self.field(player,key);
                if value==Value::Null{
                    if matches!(key,"listHeader"|"listFooter"){return Ok(Some(Value::Null));}
                    return Ok(None);
                }
                let text=self.message(value)?;
                if m.name.starts_with("get"){self.string(text.serialize_legacy('§',true,true))?}else{self.component(text)?}
            }
            "setPlayerListHeaderFooter"|"sendPlayerListHeaderAndFooter"=>{
                self.set_header(player,first()?,arg(args,1)?)?;
                Value::Null
            }
            "setPlayerListHeader"|"sendPlayerListHeader"=>{self.set_header(player,first()?,self.field(player,"listFooter"))?;Value::Null}
            "setPlayerListFooter"|"sendPlayerListFooter"=>{self.set_header(player,self.field(player,"listHeader"),first()?)?;Value::Null}
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
