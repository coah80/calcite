use super::{CHAT,PAPER_CHAT,Change,HashMap,HashSet,Message,Plugins,Sender,Server};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::java::arg;

pub(in crate::api) const SYNC:&str="io/papermc/paper/event/player/ChatEvent";
pub(in crate::api) const BASE:&str="io/papermc/paper/event/player/AbstractChatEvent";
const LEGACY_SYNC:&str="org/bukkit/event/player/PlayerChatEvent";
const RENDERER:&str="io/papermc/paper/chat/ChatRenderer";
const UNAWARE:&str="io/papermc/paper/chat/ChatRenderer$ViewerUnaware";
const SIGNED:&str="net/kyori/adventure/chat/SignedMessage";
const SIGNATURE:&str="net/kyori/adventure/chat/SignedMessage$Signature";
const IDENTITY:&str="net/kyori/adventure/identity/Identity";
const RENDER:&str="(Lorg/bukkit/entity/Player;Lnet/kyori/adventure/text/Component;Lnet/kyori/adventure/text/Component;Lnet/kyori/adventure/audience/Audience;)Lnet/kyori/adventure/text/Component;";
const RENDER_ONCE:&str="(Lorg/bukkit/entity/Player;Lnet/kyori/adventure/text/Component;Lnet/kyori/adventure/text/Component;)Lnet/kyori/adventure/text/Component;";
const FORMAT:&str="<%1$s> %2$s";
const EVENTS:[&str;4]=[CHAT,LEGACY_SYNC,PAPER_CHAT,SYNC];

pub struct ChatInput<'a>{
    pub sender:u128,
    pub display:&'a calcite_nbt::Tag,
    pub content:&'a str,
    pub timestamp:i64,
    pub salt:i64,
    pub signature:Option<&'a [u8]>,
}

pub struct ChatOutput{
    pub body:Option<Message>,
    pub viewers:HashSet<Sender>,
    pub rendered:HashMap<Sender,Message>,
}

pub(in crate::api) fn native(class:&str)->bool{
    matches!(class,BASE|SYNC|RENDERER|UNAWARE|SIGNED|SIGNATURE|IDENTITY)
}

impl Plugins{
    pub fn chat(&mut self,server:&mut dyn Server,input:ChatInput<'_>)->Change<ChatOutput>{
        let first=EVENTS.iter().find_map(|&class|self.bindings.events.handlers.get(class)?.first());
        let Some(owner)=first.map(|listener|listener.owner)else{return Change::Keep};
        self.attempt(Some(server),owner,"chat",|exec|exec.handle_chat(input)).unwrap_or(Change::Cancel)
    }
}

impl Execution<'_>{
    pub(in crate::api) fn unsigned_message(&mut self,sender:u128,content:Value)->Result<Value>{
        let signed=self.new_object(SIGNED)?;
        self.put(signed,"message",content)?;
        self.put(signed,"salt",Value::Long(0))?;
        let identity=self.allocate(IDENTITY,Data::Id(sender))?;
        self.put(signed,"identity",identity)?;
        let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
        let timestamp=self.date_value("java/time/Instant",now)?;
        self.put(signed,"timestamp",timestamp)?;
        Ok(signed)
    }

    fn signed_message(&mut self,input:&ChatInput<'_>,content:Value)->Result<Value>{
        let signed=self.unsigned_message(input.sender,content)?;
        self.put(signed,"salt",Value::Long(input.salt))?;
        let timestamp=self.date_value("java/time/Instant",input.timestamp)?;
        self.put(signed,"timestamp",timestamp)?;
        if let Some(bytes)=input.signature{
            let signature=self.allocate(SIGNATURE,Data::Bytes(bytes.to_vec()))?;
            self.put(signed,"signature",signature)?;
        }
        Ok(signed)
    }

    fn handle_chat(&mut self,input:ChatInput<'_>)->Result<Change<ChatOutput>>{
        let player=self.sender(Sender::Player(input.sender))?;
        let display=self.field(player,"displayName");
        let display=if display==Value::Null{self.component(Message::from_tag(input.display))?}else{display};
        let original=self.string(input.content)?;
        let signed=self.signed_message(&input,original)?;
        let recipients=self.server()?.online().into_iter().map(|id|self.sender(Sender::Player(id))).collect::<Result<Vec<_>>>()?;
        let viewers=self.set(recipients)?;
        let console=self.sender(Sender::Console)?;
        let mut message=original;
        let mut format=self.string(FORMAT)?;
        let mut renderer=Value::Null;
        let mut cancelled=false;
        for class in EVENTS{
            if class==PAPER_CHAT{self.add_element(viewers,console,true)?;}
            if !self.vm.listens(class){continue;}
            let event=self.new_object(class)?;
            for (name,value) in [
                ("player",player),("original",original),("message",message),("format",format),("renderer",renderer),
                ("signedMessage",signed),("viewers",viewers),("cancelled",cancelled.into()),("async",matches!(class,CHAT|PAPER_CHAT).into())
            ]{self.put(event,name,value)?;}
            self.fire(event)?;
            cancelled=self.cancelled(event);
            message=self.field(event,"message");
            format=self.field(event,"format");
            renderer=self.field(event,"renderer");
        }
        if cancelled||message==Value::Null{return Ok(Change::Cancel);}
        let body=self.message(message)?;
        let mut delivery=ChatOutput{body:None,viewers:HashSet::new(),rendered:HashMap::new()};
        let content=self.component(body.clone())?;
        let display=self.message(display)?;
        let name=self.component(display.clone())?;
        let custom=renderer!=Value::Null&&self.text(renderer).ok()!=Some("default");
        let uniform=if !custom&&self.text(format)?!=FORMAT{
            let format=self.text(format)?.to_owned();
            let name=self.string(display.legacy_string('§','x',true,true))?;
            let text=self.string(body.legacy_string('§','x',true,true))?;
            let value=self.string_format(&format,&[name,text])?;
            Some(Message::legacy(self.text(value)?,'§'))
        }else if custom&&self.field(renderer,"viewerUnaware")!=Value::Null{
            let result=self.virtual_call(self.field(renderer,"viewerUnaware"),"render",RENDER_ONCE,&[player,name,content])?;
            Some(self.message(result)?)
        }else{None};
        if !body.is_plain()||body.text()!=input.content{delivery.body=Some(body);}
        let mut total=0usize;
        for viewer in self.vm.heap.values(viewers)?.into_owned(){
            let Some(sender)=self.as_sender(viewer)else{continue;};
            if !delivery.viewers.insert(sender){continue;}
            let rendered=if let Some(value)=&uniform{value.clone()}else if custom{
                let result=self.virtual_call(renderer,"render",RENDER,&[player,name,content,viewer])?;
                self.message(result)?
            }else{continue};
            total=total.saturating_add(rendered.size());
            if total>8<<20{return Err(Fault::invalid("chat renderer output exceeds 8 MiB"));}
            delivery.rendered.insert(sender,rendered);
        }
        Ok(Change::Replace(delivery))
    }

    pub(in crate::api) fn chat_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (BASE|PAPER_CHAT|SYNC,"viewers"|"signedMessage")=>self.field(this,m.name),
            (CHAT|LEGACY_SYNC,"getRecipients")=>self.field(this,"viewers"),
            (CHAT|LEGACY_SYNC,"getFormat")=>self.field(this,"format"),
            (CHAT|LEGACY_SYNC,"setFormat")=>{
                let format=self.text(first()?)?.to_owned();
                let empty=self.string("")?;
                self.string_format(&format,&[empty,empty])?;
                self.put(this,"format",first()?)?;
                Value::Null
            }
            (BASE|PAPER_CHAT|SYNC,"renderer") if args.is_empty()=>{
                let renderer=self.field(this,"renderer");
                if renderer==Value::Null{self.named(RENDERER,"default")?}else{renderer}
            }
            (BASE|PAPER_CHAT|SYNC,"renderer")=>{
                if first()?==Value::Null{return Err(Fault::null());}
                self.put(this,"renderer",first()?)?;
                Value::Null
            }
            (RENDERER,"defaultRenderer")=>self.named(RENDERER,"default")?,
            (RENDERER,"viewerUnaware")=>{
                let value=self.new_object(RENDERER)?;
                self.put(value,"viewerUnaware",first()?)?;
                value
            }
            (RENDERER,"render")=>{
                let wrapped=self.field(this,"viewerUnaware");
                if wrapped!=Value::Null{
                    self.virtual_call(wrapped,"render",RENDER_ONCE,args.get(..3).ok_or_else(||Fault::missing(&m))?)?
                }else{
                    let mut text=Message::literal("<");
                    text.append(&self.message(arg(args,1)?)?,&Default::default());
                    text.push("> ",&Default::default());
                    text.append(&self.message(arg(args,2)?)?,&Default::default());
                    self.component(text)?
                }
            }
            (SIGNED,"timestamp"|"salt"|"signature"|"message"|"identity"|"unsignedContent")=>self.field(this,m.name),
            (SIGNED,"isSystem")=>(self.id(self.field(this,"identity"))?==0).into(),
            (SIGNED,"canDelete")=>(self.field(this,"signature")!=Value::Null).into(),
            (SIGNATURE,"bytes")=>self.allocate("[B",Data::Bytes(self.bytes(this)?.to_vec()))?,
            (SIGNATURE,"signature")=>self.allocate(SIGNATURE,Data::Bytes(self.bytes(first()?)?.to_vec()))?,
            (IDENTITY,"identity")=>self.allocate(IDENTITY,Data::Id(self.id(first()?)?))?,
            (IDENTITY,"nil")=>self.allocate(IDENTITY,Data::Id(0))?,
            (IDENTITY,"uuid")=>self.uuid(self.id(this)?)?,
            _=>return Ok(None)
        }))
    }
}
