use calcite_nbt::json_to_tag;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use std::sync::Arc;

use crate::message::Hover;
use crate::{Message,Style};

const B_TEXT:&str="net/md_5/bungee/api/chat/TextComponent";
const BASE:&str="net/md_5/bungee/api/chat/BaseComponent";
const B_CLICK:&str="net/md_5/bungee/api/chat/ClickEvent";
const B_HOVER:&str="net/md_5/bungee/api/chat/HoverEvent";
const B_HOVER_TEXT:&str="net/md_5/bungee/api/chat/hover/content/Text";
const B_BUILDER:&str="net/md_5/bungee/api/chat/ComponentBuilder";
const SERIALIZER:&str="net/md_5/bungee/chat/ComponentSerializer";
const GSON:&str="net/kyori/adventure/text/serializer/gson/GsonComponentSerializer";
const JSON:&str="net/kyori/adventure/text/serializer/json/JSONComponentSerializer";
const GSON_BUILDER:&str="net/kyori/adventure/text/serializer/gson/GsonComponentSerializer$Builder";
const JSON_BUILDER:&str="net/kyori/adventure/text/serializer/json/JSONComponentSerializer$Builder";
const POPULATOR:&str="net/kyori/adventure/text/serializer/gson/GsonComponentSerializerImpl$Populator";
const ADAPTER:&str="net/kyori/adventure/text/serializer/gson/ComponentSerializerImpl";

pub(in crate::api) fn native(class:&str)->bool{
    matches!(class,B_TEXT|BASE|B_CLICK|B_HOVER|B_HOVER_TEXT|B_BUILDER|SERIALIZER|GSON|JSON|GSON_BUILDER|JSON_BUILDER|POPULATOR|ADAPTER)
}

pub(in crate::api) fn assignable(name:&str,target:&str)->bool{
    match name{
        POPULATOR=>matches!(target,"java/util/function/UnaryOperator"|"java/util/function/Function"),
        ADAPTER=>matches!(target,"com/google/gson/JsonSerializer"|"com/google/gson/JsonDeserializer"),
        GSON=>matches!(target,JSON|"net/kyori/adventure/text/serializer/ComponentSerializer"),
        JSON=>target=="net/kyori/adventure/text/serializer/ComponentSerializer",
        _=>false,
    }
}

impl Execution<'_>{
    pub(in crate::api) fn join_messages(&mut self,args:&[Value])->Result<Message>{
        let mut message=Message::default();
        for item in self.resolver_inputs(args){
            message.append(&self.message(item)?,&Style::default());
        }
        Ok(message)
    }

    fn component_data(&mut self,input:Value)->Result<serde_json::Value>{
        let text=self.text(input)?;
        let data=serde_json::from_str(text).map_err(|e|Fault::new("com/google/gson/JsonParseException",e.to_string()))?;
        self.charge(text.len())?;
        Ok(data)
    }

    pub(in crate::api) fn component_codec(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (GSON,"gson"|"colorDownsamplingGson")|(JSON,"json")=>self.named(m.class,m.name)?,
            (GSON,"builder")=>self.new_object(GSON_BUILDER)?,
            (JSON,"builder")=>self.new_object(JSON_BUILDER)?,
            (GSON|JSON,"toBuilder")=>{
                let builder=self.new_object(if m.class==GSON{GSON_BUILDER}else{JSON_BUILDER})?;
                self.put(builder,"downsampleColors",(self.text(this)?=="colorDownsamplingGson").into())?;
                builder
            }
            (GSON_BUILDER,"downsampleColors")=>{self.put(this,"downsampleColors",true.into())?;this}
            (GSON_BUILDER|JSON_BUILDER,"build")=>{
                let name=if self.field(this,"downsampleColors").truth(){"colorDownsamplingGson"}else if m.class==GSON_BUILDER{"gson"}else{"json"};
                self.named(if m.class==GSON_BUILDER{GSON}else{JSON},name)?
            }
            (GSON_BUILDER|JSON_BUILDER,_) if m.result().ends_with("$Builder;")=>this,
            (GSON,"populator")=>{
                let populator=self.new_object(POPULATOR)?;
                self.put(populator,"serializer",this)?;
                populator
            }
            (POPULATOR,"apply")=>{
                let builder=first()?;
                let adapter=self.new_object(ADAPTER)?;
                self.put(adapter,"serializer",self.field(this,"serializer"))?;
                let component=self.vm.heap.class_object(self.owner,crate::api::COMPONENT)?;
                self.virtual_call(builder,"registerTypeHierarchyAdapter",
                    "(Ljava/lang/Class;Ljava/lang/Object;)Lcom/google/gson/GsonBuilder;",&[component,adapter])?
            }
            (ADAPTER,"serialize")=>{
                let serializer=self.field(this,"serializer");
                self.virtual_call(serializer,"serializeToTree",
                    "(Lnet/kyori/adventure/text/Component;)Lcom/google/gson/JsonElement;",&[first()?])?
            }
            (ADAPTER,"deserialize")=>{
                let serializer=self.field(this,"serializer");
                self.virtual_call(serializer,"deserializeFromTree",
                    "(Lcom/google/gson/JsonElement;)Lnet/kyori/adventure/text/Component;",&[first()?])?
            }
            (GSON,"serializeToTree")=>{
                let message=self.message(first()?)?;
                let json=self.string(message.json())?;
                let data=self.component_data(json)?;
                self.json_element(data,0)?
            }
            (GSON,"deserializeFromTree")=>{
                let data=self.encode_data(first()?)?;
                self.component(Message::from_tag(&json_to_tag(&data)))?
            }
            (GSON|JSON,"serialize")|(SERIALIZER,"toString")=>{
                let message=self.join_messages(args)?;
                self.string(message.json())?
            }
            (GSON|JSON,"deserialize")|(SERIALIZER,"parse"|"deserialize")=>{
                let data=self.component_data(first()?)?;
                if m.result().starts_with('['){
                    let values=if let Some(items)=data.as_array(){items.as_slice()}else{std::slice::from_ref(&data)};
                    let mut components=Vec::with_capacity(values.len());
                    for value in values{
                        let message=Message::from_tag(&json_to_tag(value));
                        components.push(self.allocate(B_TEXT,Data::Rich(Box::new(message)))?);
                    }
                    self.allocate("[Lnet/md_5/bungee/api/chat/BaseComponent;",Data::Values(components))?
                }else{
                    let message=Message::from_tag(&json_to_tag(&data));
                    if m.class==SERIALIZER{self.allocate(B_TEXT,Data::Rich(Box::new(message)))?}else{self.component(message)?}
                }
            }
            (BASE|B_TEXT,"<init>"|"setText"|"addExtra")=>{
                let mut message=if m.name=="addExtra"{self.message(this)?}else{Message::default()};
                if !args.is_empty(){
                    let input=self.join_messages(args)?;
                    message.append(&input,&Style::default());
                }
                self.vm.heap.reserve(message.size())?;
                self.object_mut(this)?.data=Data::Rich(Box::new(message));
                Null
            }
            (B_TEXT,"fromArray"|"fromLegacy"|"fromLegacyText")=>{
                let message=if m.name=="fromArray"{self.join_messages(args)?}else{Message::legacy(self.text(first()?)?,'§')};
                let value=self.allocate(B_TEXT,Data::Rich(Box::new(message)))?;
                if m.result().starts_with('['){
                    self.allocate("[Lnet/md_5/bungee/api/chat/BaseComponent;",Data::Values(vec![value]))?
                }else{value}
            }
            (B_TEXT|BASE,"getText"|"toPlainText"|"toLegacyText")=>{
                let message=if this==Null{self.join_messages(args)?}else{self.message(this)?};
                if m.name=="toLegacyText"{self.string(message.serialize_legacy('§',true,true))?}else{self.string(message.text())?}
            }
            (B_TEXT|BASE,"duplicate")=>self.copy_object(this,B_TEXT)?,
            (B_CLICK,"<init>")=>{
                self.put(this,"action",first()?)?;
                self.put(this,"value",arg(args,1)?)?;
                Null
            }
            (B_HOVER,"<init>")=>{
                self.put(this,"action",first()?)?;
                let contents=self.resolver_inputs(&args[1..]);
                let contents=self.list(contents)?;
                self.put(this,"contents",contents)?;
                Null
            }
            (B_HOVER,"getAction"|"getContents")=>self.field(this,if m.name=="getAction"{"action"}else{"contents"}),
            (B_HOVER_TEXT,"<init>")=>{
                let message=if self.vm.heap.class(first()?)?=="java/lang/String"{Message::literal(self.text(first()?)?)}else{self.join_messages(args)?};
                self.vm.heap.reserve(message.size())?;
                self.object_mut(this)?.data=Data::Rich(Box::new(message));
                Null
            }
            (B_HOVER_TEXT,"getValue")=>self.copy_object(this,B_TEXT)?,
            (B_TEXT|BASE,"setHoverEvent")=>{
                let event=first()?;
                let hover=if event==Null{None}else{
                    if self.text(self.field(self.field(event,"action"),"name"))?!="SHOW_TEXT"{return Ok(None);}
                    let contents=self.iterable_items(self.field(event,"contents"))?;
                    Some(Hover::Text(Arc::new(self.join_messages(&contents)?)))
                };
                let mut message=self.message(this)?;
                message.style(|s|s.hover=hover.clone());
                self.object_mut(this)?.data=Data::Rich(Box::new(message));
                Null
            }
            (B_BUILDER,"<init>")=>{
                let message=match args.first(){
                    Some(&text) if self.vm.heap.class(text)?=="java/lang/String"=>Message::literal(self.text(text)?),
                    Some(_)=>self.join_messages(args)?,
                    None=>Message::default(),
                };
                self.vm.heap.reserve(message.size())?;
                self.object_mut(this)?.data=Data::Rich(Box::new(message));
                Null
            }
            (B_BUILDER,"create"|"build")=>{
                let value=self.copy_object(this,B_TEXT)?;
                if m.name=="create"{self.allocate("[Lnet/md_5/bungee/api/chat/BaseComponent;",Data::Values(vec![value]))?}else{value}
            }
            (B_CLICK,"getAction"|"getValue")=>self.field(this,if m.name=="getAction"{"action"}else{"value"}),
            (B_TEXT|BASE,"setClickEvent")=>{
                let event=first()?;
                let click=if event==Null{None}else{
                    let action=self.text(self.field(self.field(event,"action"),"name"))?.to_ascii_lowercase();
                    Some((action,self.text(self.field(event,"value"))?.to_owned()))
                };
                let mut message=self.message(this)?;
                message.style(|s|s.click=click.clone());
                self.object_mut(this)?.data=Data::Rich(Box::new(message));
                Null
            }
            (B_TEXT|BASE,name) if let Some(value)=self.bungee_style(name,this,args)?=>value,
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    fn bungee_style(&mut self,name:&str,this:Value,args:&[Value])->Result<Option<Value>>{
        let decoration=|key:&str|match key{
            "Bold"=>Some("bold"),"Italic"=>Some("italic"),"Underlined"=>Some("underlined"),
            "Strikethrough"=>Some("strikethrough"),"Obfuscated"=>Some("obfuscated"),_=>None
        };
        let mut message=self.message(this)?;
        let style=message.appearance();
        let value=if let Some(key)=name.strip_prefix("set").and_then(decoration){
            let state=arg(args,0)?;
            let state=if state==Value::Null{None}else{Some(self.field(state,"value").truth())};
            message.style(|s|match state{Some(on)=>{s.decorate(key,on);},None=>s.unset_decoration(key)});
            None
        }else if let Some(key)=name.strip_prefix("is").map(|n|n.trim_end_matches("Raw")).and_then(decoration){
            let state=style.decoration(key);
            return Ok(Some(if name.ends_with("Raw"){
                match state{Some(on)=>self.boxed("java/lang/Boolean",on.into())?,None=>Value::Null}
            }else{state.unwrap_or(false).into()}));
        }else{
            match name{
                "setColor"=>{
                    let color=arg(args,0)?;
                    let color=if color==Value::Null{None}else{Some(self.text(self.field(color,"name"))?.to_owned())};
                    message.style(|s|s.color=color.clone());
                    None
                }
                "getColor"|"getColorRaw"=>return Ok(Some(match style.color{
                    Some(color)=>self.bungee_color(&color)?,
                    None if name=="getColorRaw"=>Value::Null,
                    None=>self.bungee_color("white")?,
                })),
                "setInsertion"|"setFont"=>{
                    let input=arg(args,0)?;
                    let text=if input==Value::Null{None}else{Some(self.text(input)?.to_owned())};
                    message.style(|s|if name=="setFont"{s.font=text.clone()}else{s.insertion=text.clone()});
                    None
                }
                "getInsertion"|"getFont"=>{
                    let text=if name=="getFont"{style.font}else{style.insertion};
                    return Ok(Some(match text{Some(text)=>self.string(text)?,None=>Value::Null}));
                }
                _=>return Ok(None)
            }
        };
        self.object_mut(this)?.data=Data::Rich(Box::new(message));
        Ok(Some(value.unwrap_or(Value::Null)))
    }
}
