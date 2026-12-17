use calcite_brigadier::{StringRange, Suggestion, Suggestions};

use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{Message,Plugins,Sender,Server};

pub(in crate::api) const STRING_UTIL:&str="org/bukkit/util/StringUtil";
pub(in crate::api) const ASYNC:&str="com/destroystokyo/paper/event/server/AsyncTabCompleteEvent";
pub(in crate::api) const COMPLETE:&str="org/bukkit/event/server/TabCompleteEvent";
pub(in crate::api) const ENTRY:&str="com/destroystokyo/paper/event/server/AsyncTabCompleteEvent$Completion";

impl Plugins{
    pub fn tab_event(&mut self,server:&mut dyn Server,sender:Sender,command:&str,standard:Option<(&[&str],StringRange)>)->Option<Suggestions<Message>>{
        let asynchronous=standard.is_none();
        let class=if asynchronous{ASYNC}else{COMPLETE};
        self.event(server,class,|vm,event|{
            let actor=vm.sender(sender)?;
            let input=vm.string(command)?;
            let names=standard.map(|(values,_)|values).unwrap_or_default();
            let entries=names.iter().map(|&value|vm.string(value)).collect::<Result<_>>()?;
            let list=vm.list(entries)?;
            vm.tab_fields(event,actor,list,input,true.into(),Value::Null)?;
            vm.background=asynchronous;
            vm.put(event,"async",asynchronous.into())?;
            vm.dispatch_listeners(event, true)?;
            if vm.cancelled(event){return Ok(Some(Suggestions::empty()));}
            let completions=vm.field(event,"completions");
            let entries=vm.iterable_items(completions)?;
            if asynchronous && entries.is_empty()&&!vm.field(event,"handled").truth(){return Ok(None);}
            let rich=vm.field(event,"rich").truth();
            let range=standard.map(|(_,range)|range).filter(|_|!names.is_empty()).unwrap_or_else(||{
                let start=command.rfind(' ').map_or(usize::from(command.starts_with('/')),|i|i+1);
                StringRange::between(start,command.len())
            });
            let mut list=Vec::new();
            for entry in entries.into_iter().take(4096){
                let value=if rich{vm.field(entry,"suggestion")}else{entry};
                let text=vm.text(value)?.to_owned();
                if text.len()>32767{continue;}
                let tooltip=vm.field(entry,"tooltip");
                let tooltip=if tooltip==Value::Null{None}else{Some(vm.message(tooltip)?)};
                list.push(Suggestion{range,text,tooltip,integer:None});
            }
            if !asynchronous&&list.iter().map(|s|s.text.as_str()).eq(names.iter().copied()){return Ok(None);}
            Ok(Some(Suggestions{range,list}))
        })
    }
}

impl Execution<'_>{
    fn tab_fields(&mut self,event:Value,sender:Value,list:Value,buffer:Value,command:Value,location:Value)->Result<()>{
        self.put(event,"player",sender)?;
        self.put(event,"buffer",buffer)?;
        self.put(event,"isCommand",command)?;
        self.put(event,"location",location)?;
        self.put(event,"completions",list)
    }

    fn tab_entry(&mut self,text:Value,tooltip:Value)->Result<Value>{
        let entry=self.new_object(ENTRY)?;
        self.put(entry,"suggestion",text)?;
        self.put(entry,"tooltip",tooltip)?;
        Ok(entry)
    }

    fn tab_list(&mut self,event:Value,rich:bool)->Result<Value>{
        let list=self.field(event,"completions");
        if rich==self.field(event,"rich").truth(){return Ok(list);}
        let mut entries=Vec::new();
        for entry in self.iterable_items(list)?{
            entries.push(if rich{self.tab_entry(entry,Value::Null)?}else{self.field(entry,"suggestion")});
        }
        let list=self.list(entries)?;
        self.put(event,"rich",rich.into())?;
        self.put(event,"completions",list)?;
        Ok(list)
    }

    pub(in crate::api) fn tab_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let value=match (m.class,m.name){
            (STRING_UTIL,"startsWithIgnoreCase"|"copyPartialMatches")=>{
                let prefix=arg(args,usize::from(m.name=="startsWithIgnoreCase"))?;
                let length=Value::Int(self.text(prefix)?.encode_utf16().count() as i32);
                let matches=|vm:&mut Self,word|vm.virtual_call(word,"regionMatches","(ZILjava/lang/String;II)Z",&[true.into(),Value::Int(0),prefix,Value::Int(0),length]);
                if m.name=="startsWithIgnoreCase"{return matches(self,arg(args,0)?).map(Some);}
                let target=arg(args,2)?;
                self.object(target)?;
                for word in self.iterable_items(arg(args,1)?)?{
                    if matches(self,word)?.truth(){self.virtual_call(target,"add","(Ljava/lang/Object;)Z",&[word])?;}
                }
                target
            }
            (ENTRY,"completion")=>self.tab_entry(arg(args,0)?,args.get(1).copied().unwrap_or_default())?,
            (ENTRY,"suggestion"|"tooltip")=>self.field(this,m.name),
            (ASYNC|COMPLETE,"<init>")=>{
                let (sender,list,buffer,command,location)=match *args{
                    [sender,list,buffer] if m.class==COMPLETE=>(sender,list,buffer,true.into(),Null),
                    [sender,buffer,command,location]=>(sender,self.list(Vec::new())?,buffer,command,location),
                    [sender,list,buffer,command,location]=>(sender,list,buffer,command,location),
                    _=>return Err(Fault::missing(&m)),
                };
                self.tab_fields(this,sender,list,buffer,command,location)?;
                self.put(this,"async",(m.class==ASYNC).into())?;
                Null
            }
            (ASYNC|COMPLETE,"getBuffer")=>self.field(this,"buffer"),
            (ASYNC|COMPLETE,"isCommand")=>self.field(this,"isCommand"),
            (ASYNC|COMPLETE,"getLocation")=>self.field(this,"location"),
            (ASYNC|COMPLETE,"getCompletions"|"completions") if args.is_empty()=>self.tab_list(this,m.name=="completions")?,
            (ASYNC|COMPLETE,"setCompletions"|"completions")=>{
                let items=self.iterable_items(arg(args,0)?)?;
                let list=self.list(items)?;
                self.put(this,"completions",list)?;
                self.put(this,"rich",(m.name=="completions").into())?;
                Null
            }
            (ASYNC,"isHandled")=>(self.field(this,"handled").truth()||!self.vm.heap.values(self.field(this,"completions"))?.is_empty()).into(),
            (ASYNC,"setHandled")=>{self.put(this,"handled",arg(args,0)?)?;Null}
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
