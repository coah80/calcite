pub(super) mod pointers;
use std::collections::HashMap;

use super::COMPONENT;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Message, Style};
use crate::message::{Content,MiniTag,TagGroup};

pub(super) mod render;
mod traversal;
mod join;
mod index;
mod translation;
use translation::{TRANSLATION,TRANSLATION_BUILDER,ARGUMENT};
pub(super) mod json;
mod options;
mod replacement;
mod hover;
pub(super) mod translator;
use crate::message::Hover;
pub(super) const ORDER:&str="net/kyori/adventure/text/ComponentIteratorType";
pub(super) const FLATTENER:&str="net/kyori/adventure/text/flattener/ComponentFlattener";
pub(super) const TAG:&str="net/kyori/adventure/text/minimessage/tag/Tag";
const STANDARD:&str="net/kyori/adventure/text/minimessage/tag/standard/StandardTags";
pub(super) const DECORATION:&str="net/kyori/adventure/text/format/TextDecoration";
pub(super) const DECORATION_STATE:&str="net/kyori/adventure/text/format/TextDecorationAndState";
const STATE:&str="net/kyori/adventure/text/format/TextDecoration$State";
const STYLE:&str="net/kyori/adventure/text/format/Style";
const STYLE_BUILDER:&str="net/kyori/adventure/text/format/Style$Builder";
const GETTER:&str="net/kyori/adventure/text/format/StyleGetter";
const MERGE_STRATEGY:&str="net/kyori/adventure/text/format/Style$Merge$Strategy";
pub(super) const MERGE:&str="net/kyori/adventure/text/format/Style$Merge";
pub(super) const MERGES:[&str;6]=["COLOR","SHADOW_COLOR","DECORATIONS","EVENTS","INSERTION","FONT"];
const TEXT: &str = "net/kyori/adventure/text/TextComponent";
const BUILDER: &str = "net/kyori/adventure/text/TextComponent$Builder";
const MINI_BUILDER:&str="net/kyori/adventure/text/minimessage/MiniMessage$Builder";
pub(super) const MINI: &str = "net/kyori/adventure/text/minimessage/MiniMessage";
const RESOLVER: &str = "net/kyori/adventure/text/minimessage/tag/resolver/TagResolver";
const SINGLE: &str = "net/kyori/adventure/text/minimessage/tag/resolver/TagResolver$Single";
const RESOLVER_BUILDER: &str = "net/kyori/adventure/text/minimessage/tag/resolver/TagResolver$Builder";
const PLACEHOLDER: &str = "net/kyori/adventure/text/minimessage/tag/resolver/Placeholder";
pub(super) const LEGACY: &str = "net/kyori/adventure/text/serializer/legacy/LegacyComponentSerializer";
const LEGACY_BUILDER: &str = "net/kyori/adventure/text/serializer/legacy/LegacyComponentSerializer$Builder";
pub(super) const PACK_INFO:&str="net/kyori/adventure/resource/ResourcePackInfo";
const PACK_BUILDER:&str="net/kyori/adventure/resource/ResourcePackInfo$Builder";
pub(super) const PACK_REQUEST:&str="net/kyori/adventure/resource/ResourcePackRequest";
const REQUEST_BUILDER:&str="net/kyori/adventure/resource/ResourcePackRequest$Builder";
pub(super) const ANSI:&str="net/kyori/adventure/text/serializer/ansi/ANSIComponentSerializer";
pub(super) const PLAIN_BUILDER:&str="net/kyori/adventure/text/serializer/plain/PlainTextComponentSerializer$Builder";
pub(super) const PLAIN: &str = "net/kyori/adventure/text/serializer/plain/PlainTextComponentSerializer";
pub(super) const CLICK_PAYLOAD: &str = "net/kyori/adventure/text/event/ClickEvent$Payload";
pub(super) const CLICK_TEXT: &str = "net/kyori/adventure/text/event/ClickEvent$Payload$Text";
const CLICK: &str = "net/kyori/adventure/text/event/ClickEvent";
const HOVER: &str = "net/kyori/adventure/text/event/HoverEvent";
pub(super) const NAMED_COLOR:&str="net/kyori/adventure/text/format/NamedTextColor";
pub(super) const INDEX:&str="net/kyori/adventure/util/Index";
const COLOR: &str = "net/kyori/adventure/text/format/TextColor";
pub(super) const OBJECT_CONTENTS:&str="net/kyori/adventure/text/object/ObjectContents";
pub(super) const SPRITE:&str="net/kyori/adventure/text/object/SpriteObjectContents";
const OBJECT:&str="net/kyori/adventure/text/ObjectComponent";
const OBJECT_BUILDER:&str="net/kyori/adventure/text/ObjectComponent$Builder";
const KEYBIND_BUILDER:&str="net/kyori/adventure/text/KeybindComponent$Builder";
const SHADOW: &str = "net/kyori/adventure/text/format/ShadowColor";

fn ansi_text(message:&Message)->String{
    const CODES:[(&str,u8);5]=[("bold",1),("italic",3),("underlined",4),("obfuscated",5),("strikethrough",9)];
    let mut result=String::new();
    for (text,style) in message.parts(){
        if text.is_empty(){continue;}
        result.push_str("\u{1b}[0m");
        if let Some(rgb)=style.color.as_deref().and_then(crate::message::rgb){
            result.push_str(&format!("\u{1b}[38;2;{};{};{}m",rgb>>16&255,rgb>>8&255,rgb&255));
        }
        for (key,code) in CODES{
            if style.decoration(key)==Some(true){result.push_str(&format!("\u{1b}[{code}m"));}
        }
        result.push_str(text);
    }
    if !result.is_empty(){result.push_str("\u{1b}[0m");}
    result
}

fn merge_style(target:&mut Style,source:&Style,strategy:&str,merges:&[String]){
    if strategy=="NEVER"{return;}
    let always=strategy=="ALWAYS";
    let wanted=|name:&str|merges.iter().any(|merge|merge==name);
    fn take<T:Clone>(target:&mut Option<T>,source:&Option<T>,always:bool){
        if source.is_some()&&(always||target.is_none()){target.clone_from(source);}
    }
    if wanted("COLOR"){take(&mut target.color,&source.color,always);}
    if wanted("SHADOW_COLOR"){take(&mut target.shadow_color,&source.shadow_color,always);}
    if wanted("EVENTS"){
        take(&mut target.click,&source.click,always);
        take(&mut target.hover,&source.hover,always);
    }
    if wanted("INSERTION"){take(&mut target.insertion,&source.insertion,always);}
    if wanted("FONT"){take(&mut target.font,&source.font,always);}
    if wanted("DECORATIONS"){
        for key in crate::message::DECORATIONS{
            if let Some(state)=source.decoration(key)&&(always||target.decoration(key).is_none()){target.decorate(key,state);}
        }
    }
}

impl Execution<'_> {
    pub(super) fn component(&mut self, message: Message) -> Result<Value> {
        let class=match message.root_content(){
            Some(Content::Sprite{..}|Content::Head{..})=>OBJECT,
            Some(Content::Language{..})=>TRANSLATION,
            Some(Content::Keybind(_))=>"net/kyori/adventure/text/KeybindComponent",
            Some(Content::Selector{..})=>"net/kyori/adventure/text/SelectorComponent",
            Some(Content::Score{..})=>"net/kyori/adventure/text/ScoreComponent",
            _=>TEXT
        };
        self.allocate(class, Data::Rich(Box::new(message)))
    }

    pub(super) fn message(&mut self, value: Value) -> Result<Message> {
        if let Value::Ref(_) = value {
            match &self.object(value)?.data {
                Data::Rich(message) => return Ok(message.as_ref().clone()),
                Data::Text(text) => return Ok(Message::legacy(text, '§')),
                _ => {}
            }
            if self.is_instance(value, "net/kyori/adventure/text/ComponentLike")? {
                let component = self.virtual_call(value, "asComponent", "()Lnet/kyori/adventure/text/Component;", &[])?;
                if component != value { return self.message(component); }
            }
        }
        Ok(Message::literal(&self.describe(value, "")?))
    }

    fn merge_resolvers(&mut self, map: Value, values: &[Value]) -> Result<()> {
        for &item in values {
            let groups=self.field(item,"groups").int().unwrap_or_default()|self.field(map,"groups").int().unwrap_or_default();
            self.put(map,"groups",Value::Int(groups))?;
            if let Ok(pairs) = self.pairs(item) {
                for (key, val) in pairs.to_vec() {
                    self.map_put(map, key, val)?;
                }
            }
        }
        Ok(())
    }

    fn resolver_inputs(&self, args: &[Value]) -> Vec<Value> {
        if let [array] = args && let Ok(items) = self.vm.heap.values(*array) { items.to_vec() }
        else { args.to_vec() }
    }

    pub(super) fn mini_message(&mut self, text: &str, resolvers: &[Value]) -> Result<Message> {
        self.mini_with(Value::Null,text,resolvers)
    }

    fn mini_with(&mut self,instance:Value,text:&str,resolvers:&[Value])->Result<Message>{
        let tags=self.field(instance,"tags");
        let mut groups=if tags==Value::Null{-1}else{0};
        let mut placeholders=HashMap::new();
        for resolver in std::iter::once(tags).chain(self.resolver_inputs(resolvers)) {
            groups|=self.field(resolver,"groups").int().unwrap_or_default();
            if let Ok(pairs) = self.pairs(resolver) {
                for (key, value) in pairs.to_vec() {
                    let key = self.text(key)?.to_ascii_lowercase();
                    let tag=if self.vm.heap.class(value)?==TAG{
                        self.style_tag(value)?
                    }else if matches!(self.object(value)?.data,Data::Lambda(_,_)){continue;}
                    else{MiniTag::Insert(self.message(value)?)};
                    placeholders.insert(key,tag);
                }
            }
        }
        self.charge(text.len())?;
        Message::mini(text,&placeholders,groups,self.field(instance,"strict").truth())
            .map_err(|message|Fault::new("net/kyori/adventure/text/minimessage/ParsingException",message))
    }

    fn style_tag(&mut self,tag:Value)->Result<MiniTag>{
        if self.text(tag).ok()==Some("reset"){return Ok(MiniTag::Reset);}
        let inserted=self.field(tag,"component");
        if inserted!=Value::Null{return Ok(MiniTag::Insert(self.message(inserted)?));}
        let mut message=Message::style_only(Style::default());
        for value in self.vm.heap.values(tag)?.to_vec() {
            self.styled(&mut message,value)?;
        }
        Ok(MiniTag::Style(message.appearance()))
    }

    fn extract_urls(&mut self,message:Message,pattern:Value)->Result<Message>{
        let re=self.find_pattern(pattern,r"(?i)\b(?:https?://)?[a-z0-9_-]+(?:\.[a-z0-9_-]+)+(?:/[^\s]*)?")?;
        let mut result=Message::default();
        for (text,style) in message.parts(){
            let mut start=0;
            self.charge(text.len())?;
            for entry in re.find_iter(text){
                let entry=entry.map_err(|error|Fault::invalid(error.to_string()))?;
                if entry.start()==entry.end(){continue;}
                let url=entry.as_str();
                let target=if url.contains("://"){url.to_owned()}else{format!("http://{url}")};
                let mut link=style.clone();
                link.click=Some(("open_url".to_owned(),target));
                result.push(&text[start..entry.start()],style);
                result.push(url,&link);
                start=entry.end();
            }
            result.push(&text[start..],style);
        }
        Ok(result)
    }

    fn pack_infos(&mut self,args:&[Value])->Result<Value>{
        let mut inputs=Vec::new();
        match args{
            [iterable]=>inputs=self.iterable_items(*iterable)?,
            [first,rest]=>{
                inputs.push(*first);
                inputs.extend(self.vm.heap.values(*rest).unwrap_or_default().iter().copied());
            }
            _=>{}
        }
        let mut packs=Vec::with_capacity(inputs.len());
        for input in inputs{
            if input==Value::Null{return Err(Fault::null());}
            let pack=if self.vm.heap.class(input)?==PACK_INFO{input}else{
                self.virtual_call(input,"asResourcePackInfo","()Lnet/kyori/adventure/resource/ResourcePackInfo;",&[])?
            };
            packs.push(pack);
        }
        self.list(packs)
    }

    fn legacy_marker(&self,value:Value)->char{
        self.field(value,"hexCharacter").int().ok().and_then(|v|char::from_u32(v as u32)).unwrap_or('#')
    }

    fn build_component(&mut self, this: Value, message: Message) -> Result<Value> {
        let class=self.vm.heap.class(this)?;
        if matches!(class,BUILDER|STYLE_BUILDER|TRANSLATION_BUILDER|OBJECT_BUILDER|KEYBIND_BUILDER) {
            self.vm.heap.reserve(message.size())?;
            self.object_mut(this)?.data = Data::Rich(Box::new(message));
            Ok(this)
        } else {
            if class==STYLE{self.allocate(STYLE,Data::Rich(Box::new(message)))}else{self.component(message)}
        }
    }

    fn style_value(&mut self,style:Style,builder:bool)->Result<Value>{
        self.allocate(if builder{STYLE_BUILDER}else{STYLE},Data::Rich(Box::new(Message::style_only(style))))
    }

    fn shadow_argb(&mut self,color:Value)->Result<i32>{
        if self.vm.heap.class(color)?==SHADOW{return self.field(color,"value").int();}
        let mut channels=[Value::Int(0);4];
        for (value,name) in channels.iter_mut().zip(["alpha","red","green","blue"]){
            *value=self.virtual_call(color,name,"()I",&[])?;
        }
        super::color::decode("fromARGB",&channels)
    }

    fn text_rgb(&mut self,color:Value)->Result<u32>{
        if let Ok(name)=self.text(color)&&let Some(rgb)=crate::message::rgb(&name.to_ascii_lowercase()){return Ok(rgb);}
        if let Some(value)=self.override_call(color,"value","()I",&[])?{return Ok(value.int()? as u32&0xffffff);}
        let mut rgb=0;
        for component in ["red","green","blue"]{
            let value=self.override_call(color,component,"()I",&[])?.ok_or_else(||Fault::invalid("invalid text color"))?;
            rgb=(rgb<<8)|(value.int()? as u32&255);
        }
        Ok(rgb)
    }

    fn apply_hover(&mut self,message:&mut Message,source:Value)->Result<()>{
        let hover=if source==Value::Null{None}else{
            let event=self.override_call(source,"asHoverEvent","()Lnet/kyori/adventure/text/event/HoverEvent;",&[])?.unwrap_or(source);
            Some(self.hover_value(event)?)
        };
        message.style(|style|style.hover=hover.clone());
        Ok(())
    }

    fn styled(&mut self, message: &mut Message, argument: Value) -> Result<()> {
        self.style_input(message,argument,0)
    }

    fn style_input(&mut self, message:&mut Message,argument:Value,depth:usize)->Result<()>{
        if depth>32{return Err(Fault::invalid("too many nested style arguments"));}
        self.charge(1)?;
        let class=self.object(argument)?.class.clone();
        let ty=class.as_ref();
        if ty.starts_with('[') {
            for value in self.vm.heap.values(argument)?.to_vec() { self.style_input(message,value,depth+1)?; }
        } else if matches!(ty,STYLE|STYLE_BUILDER) {
            message.apply_style(&self.message(argument)?.appearance());
        } else if ty==HOVER {
            self.apply_hover(message,argument)?;
        } else if ty==CLICK {
            let event=(self.text(argument)?.to_owned(),self.text(self.field(argument,"input"))?.to_owned());
            message.style(|s|s.click=Some(event.clone()));
        } else if matches!(ty,COLOR|NAMED_COLOR)||self.is_instance(argument,COLOR)? {
            let color=if ty==NAMED_COLOR{self.text(argument)?.to_ascii_lowercase()}else{format!("#{:06x}",self.text_rgb(argument)?)};
            message.style(|s| s.color = Some(color.clone()));
        } else if ty==DECORATION_STATE{
            let key=self.text(self.field(argument,"decoration"))?.to_ascii_lowercase();
            let state=self.text(self.field(argument,"state"))?;
            message.style(|style|if state=="NOT_SET"{style.unset_decoration(&key)}else{style.decorate(&key,state=="TRUE");});
        } else if ty==DECORATION {
            let style = self.text(argument)?.to_ascii_lowercase();
            message.style(|s| { s.decorate(&style, true); });
        } else {
            return Err(Fault::invalid(format!("unsupported text style {ty}")));
        }
        Ok(())
    }

    pub(super) fn adventure(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        if join::applies(m){return self.join_api(m,this,args);}
        if translator::native(m.class)&&let Some(value)=self.translator_api(m,this,args)?{return Ok(Some(value));}
        if pointers::native(m.class){return self.pointer_method(m,this,args);}
        if let Some(value)=self.replacement_method(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.hover_method(m,this,args)?{return Ok(Some(value));}
        let result = match (m.class, m.name) {
            ("net/kyori/adventure/text/serializer/ComponentSerializer"|LEGACY|ANSI,"deserializeOrNull"|"deserializeOr"|"serializeOrNull"|"serializeOr")=>{
                let input=first()?;
                if input==Null{args.get(1).copied().unwrap_or(Null)}
                else if m.name.starts_with("deserialize"){
                    self.virtual_call(this,"deserialize","(Ljava/lang/Object;)Lnet/kyori/adventure/text/Component;",&[input])?
                }else{
                    self.virtual_call(this,"serialize","(Lnet/kyori/adventure/text/Component;)Ljava/lang/Object;",&[input])?
                }
            }
            (STYLE,"empty"|"style") if this==Null=>{
                if args.is_empty(){self.style_value(Style::default(),m.name=="style")?}
                else if m.descriptor.starts_with("(Ljava/util/function/Consumer;"){
                    let builder=self.style_value(Style::default(),true)?;
                    self.virtual_call(first()?,"accept","(Ljava/lang/Object;)V",&[builder])?;
                    self.copy_object(builder,STYLE)?
                }else{
                    let mut message=Message::style_only(Style::default());
                    for value in self.resolver_inputs(args){if value!=Null{self.styled(&mut message,value)?;}}
                    self.style_value(message.appearance(),false)?
                }
            }
            (STYLE,"isEmpty")=>self.message(this)?.is_plain().into(),
            (STYLE,"toBuilder")=>self.copy_object(this,STYLE_BUILDER)?,
            (_,"toBuilder") if matches!(self.vm.heap.class(this).ok(),Some(TEXT|OBJECT|TRANSLATION|"net/kyori/adventure/text/KeybindComponent"))=>{
                let builder=match self.vm.heap.class(this)?{TEXT=>BUILDER,OBJECT=>OBJECT_BUILDER,TRANSLATION=>TRANSLATION_BUILDER,_=>KEYBIND_BUILDER};
                self.copy_object(this,builder)?
            }
            (_,"build") if self.vm.heap.class(this).ok()==Some(STYLE_BUILDER)=>self.copy_object(this,STYLE)?,
            (_,"applyFallbackStyle")=>{
                let mut fallback=Message::style_only(Style::default());
                for &arg in args{self.styled(&mut fallback,arg)?;}
                let style=fallback.appearance();
                let mut message=self.message(this)?;
                message.style(|s|s.inherit(&style));
                self.build_component(this,message)?
            }
            (_,"style") if matches!(m.class,COMPONENT|TEXT|BUILDER|TRANSLATION|TRANSLATION_BUILDER|OBJECT_BUILDER|KEYBIND_BUILDER|"net/kyori/adventure/text/ComponentBuilder")=>{
                let mut message=self.message(this)?;
                let style=message.appearance();
                if args.is_empty(){self.style_value(style,false)?}else{
                    let mut target=first()?;
                    if m.descriptor.starts_with("(Ljava/util/function/Consumer;"){
                        let builder=self.style_value(style,true)?;
                        self.virtual_call(target,"accept","(Ljava/lang/Object;)V",&[builder])?;
                        target=builder;
                    }
                    message.apply_style(&self.message(target)?.appearance());
                    self.build_component(this,message)?
                }
            }
            (COMPONENT|TEXT, "compact")=>{
                let message=self.message(this)?;
                let mut compact=Message::default();
                compact.append(&message,&Default::default());
                self.component(compact)?
            }
            (_,"children") if matches!(m.class,COMPONENT|TEXT|TRANSLATION|BUILDER)&&!args.is_empty()=>{
                let current=self.message(this)?;
                let mut root=if current.parts().nth(1).is_some(){Message::default()}else{current};
                let children=self.iterable_items(first()?)?;
                let style=root.appearance();
                for child in children{
                    let value=self.message(child)?;
                    self.charge(1+value.size()/16)?;
                    root.append(&value,&style);
                }
                self.build_component(this,root)?
            }
            (_, "iterable"|"iterator"|"children") if matches!(m.class,COMPONENT|TEXT) && (m.name!="children"||args.is_empty())=>{
                let message=self.message(this)?;
                self.traverse_components(message,m.name,args)?
            }
            (SHADOW,"shadowColor")=>{
                let color=match args{
                    [Value::Int(packed)]=>*packed,
                    [r,g,b,a]=>super::color::decode("fromARGB",&[*a,*r,*g,*b])?,
                    [value]=>self.shadow_argb(*value)?,
                    _=>return Ok(None),
                };
                self.boxed(SHADOW,Value::Int(color))?
            }
            (SHADOW|"net/kyori/adventure/util/ARGBLike"|"net/kyori/adventure/util/RGBLike","value"|"alpha"|"red"|"green"|"blue")
                if self.vm.heap.class(this).ok()==Some(SHADOW)=>{
                let packed=self.field(this,"value").int()?;
                let [a,r,g,b]=packed.to_be_bytes();
                Value::Int(match m.name{"red"=>r.into(),"green"=>g.into(),"blue"=>b.into(),"alpha"=>a.into(),_=>packed})
            }
            (_,"clickEvent"|"hoverEvent"|"color"|"shadowColor"|"insertion"|"font") if args.is_empty()&&matches!(m.class,COMPONENT|TEXT|TRANSLATION|BUILDER|TRANSLATION_BUILDER|STYLE|STYLE_BUILDER|GETTER)=>{
                let message=self.message(this)?;
                let mut parts=message.parts();
                let Some((_,style))=parts.next() else{return Ok(Some(Null));};
                if parts.next().is_some(){return Ok(Some(Null));}
                match m.name{
                    "shadowColor"=>if let Some(color)=style.shadow_color{self.boxed(SHADOW,Value::Int(color))?}else{Null},
                    "insertion"=>if let Some(value)=&style.insertion{self.string(value)?}else{Null},
                    "font"=>if let Some(value)=&style.font{self.key(value)?}else{Null},
                    "clickEvent"=>if let Some((action,input))=&style.click{
                        let value=self.string(input)?;
                        self.click_event(action,value)?
                    }else{Null},
                    "hoverEvent"=>if let Some(value)=&style.hover{self.hover_object(value)?}else{Null},
                    _=>if let Some(color)=&style.color{
                        if color.starts_with('#'){self.named(COLOR,color)?}
                        else{self.named(NAMED_COLOR,&color.to_ascii_lowercase())?}
                    }else{Null},
                }
            }
            (DECORATION,"withState"|"as")=>{
                let input=first()?;
                let state=if input==Null||matches!(input,Value::Int(_))||self.vm.heap.class(input)?=="java/lang/Boolean"{
                    let name=if input==Null{"NOT_SET"}else if self.adapt(input,"Z")?.truth(){"TRUE"}else{"FALSE"};
                    self.enum_value(STATE,name)?
                }else{input};
                let pair=self.new_object(DECORATION_STATE)?;
                self.put(pair,"decoration",this)?;
                self.put(pair,"state",state)?;
                pair
            }
            (DECORATION_STATE,"decoration"|"state")=>self.field(this,m.name),
            (CLICK_PAYLOAD,"string")|(CLICK,"payload")=>{
                let value=if m.class==CLICK { self.field(this,"input") } else { first()? };
                let payload=self.new_object(CLICK_TEXT)?;
                self.put(payload,"value",value)?;
                payload
            }
            (CLICK_TEXT,"value")=>self.field(this,"value"),
            (CLICK,"action")=>self.enum_value("net/kyori/adventure/text/event/ClickEvent$Action",&self.text(this)?.to_ascii_uppercase())?,
            (CLICK,"value")=>self.field(this,"input"),
            (CLICK,"clickEvent")=>{
                let input=arg(args,1)?;
                let value=if self.vm.heap.class(input)?==CLICK_TEXT { self.field(input,"value") } else { input };
                self.click_event(&self.text(first()?)?.to_ascii_lowercase(),value)?
            }
            ("net/kyori/adventure/util/TriState"|STATE,"byBoolean")=>{
                let value=first()?;
                let name=if value==Null{"NOT_SET"}else if self.adapt(value,"Z")?.truth(){"TRUE"}else{"FALSE"};
                self.enum_value(m.class,name)?
            }
            ("net/kyori/adventure/util/TriState"|STATE,"toBoolean"|"toBooleanOrElse"|"toBooleanOrElseGet")=>{
                let name=self.text(this)?;
                if m.name=="toBoolean"{
                    if name=="NOT_SET"{Null}else{self.boxed("java/lang/Boolean",(name=="TRUE").into())?}
                }else if name!="NOT_SET"{(name=="TRUE").into()}
                else if m.name=="toBooleanOrElse"{first()?}
                else{self.virtual_call(first()?,"getAsBoolean","()Z",&[])?}
            }
            (INDEX,_)=>return self.adventure_index(m,this,args),
            (FLATTENER,"basic"|"textOnly")=>self.named(FLATTENER,m.name)?,
            (FLATTENER,"toBuilder")=>self.copy_object(this,render::BUILDER)?,
            (render::BUILDER,"nestingLimit")=>{
                if first()?.int()?<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative nesting limit"));}
                self.put(this,m.name,first()?)?;
                this
            }
            (render::BUILDER,"complexMapper")=>{
                let class=self.text(first()?)?.to_owned();
                self.put(this,&class,arg(args,1)?)?;
                this
            }
            (render::BUILDER,"build")=>self.copy_object(this,FLATTENER)?,
            (FLATTENER,"flatten")=>self.visit_flattened(this,first()?,arg(args,1)?)?,
            (render::FORMAT,"defaults")=>self.default_formats()?,
            (render::FORMAT,"characterAndFormat")=>self.legacy_pair(first()?,arg(args,1)?)?,
            (render::FORMAT,"character"|"format")=>self.field(this,m.name),
            (render::RENDERER,"<init>")=>{self.object(this)?;Null}
            ("net/kyori/adventure/translation/GlobalTranslator","render")=>{
                let locale=arg(args,1)?;
                if locale==Null{return Err(Fault::null());}
                let message=self.message(first()?)?;
                let mut rendered=Message::default();
                for (text,style) in message.parts(){
                    let mut part=Message::default();
                    part.push(text,style);
                    if matches!(part.root_content(),Some(Content::Language{..})){
                        let text=calcite_protocol::plain_text(&crate::message_tag(&part));
                        rendered.push(&text,&part.appearance());
                    }else{rendered.push(text,style);}
                }
                self.component(rendered)?
            }
            (render::RENDERER,"render")=>{
                let message=self.message(first()?)?;
                let rendered=self.render_translation(this,&message,arg(args,1)?)?;
                self.component(rendered)?
            }
            (STYLE|STYLE_BUILDER,"merge")=>{
                let mut target=self.message(this)?.appearance();
                let source=self.message(first()?)?.appearance();
                let mut strategy="ALWAYS".to_owned();
                let mut merges=None::<Vec<String>>;
                for &option in &args[1..]{
                    if option==Null{continue;}
                    if self.vm.heap.class(option)?==MERGE_STRATEGY{strategy=self.text(option)?.to_owned();continue;}
                    let mut names=Vec::new();
                    for item in self.iterable_items(option)?{names.push(self.text(item)?.to_owned());}
                    merges.get_or_insert_with(Vec::new).extend(names);
                }
                let merges=merges.unwrap_or_else(||MERGES.map(str::to_owned).to_vec());
                merge_style(&mut target,&source,&strategy,&merges);
                if self.vm.heap.class(this)?==STYLE_BUILDER{
                    self.object_mut(this)?.data=Data::Rich(Box::new(Message::style_only(target)));
                    this
                }else{self.style_value(target,false)?}
            }
            (COLOR,"nearestColorTo")=>{
                let candidates=self.iterable_items(first()?)?;
                self.nearest_color(candidates,arg(args,1)?)?
            }
            (NAMED_COLOR,"nearestTo")=>self.nearest_named_color(first()?)?,
            (MERGE,"all"|"colorAndDecorations"|"merges"|"of")=>{
                let names:&[&str]=match m.name{
                    "all"=>&MERGES,
                    "colorAndDecorations"=>&["COLOR","DECORATIONS"],
                    _=>&[],
                };
                let mut merges=names.iter().map(|name|self.enum_value(MERGE,name)).collect::<Result<Vec<_>>>()?;
                for &value in args{merges.extend(self.iterable_items(value)?);}
                merges.dedup();
                self.set(merges)?
            }
            (LEGACY,"toBuilder")=>self.copy_object(this,LEGACY_BUILDER)?,
            (LEGACY_BUILDER,"formats")=>{
                let formats=self.iterable_items(first()?)?;
                let list=self.list(formats)?;
                self.put(this,"formats",list)?;
                this
            }
            (LEGACY_BUILDER|PLAIN_BUILDER,"flattener")=>{self.put(this,"flattener",first()?)?;this}
            (LEGACY_BUILDER,"extractUrls")=>{
                self.put(this,"extractUrls",true.into())?;
                if let Some(pattern)=args.first().copied()&&self.vm.heap.class(pattern).ok()==Some("java/util/regex/Pattern"){
                    self.put(this,"urlPattern",pattern)?;
                }
                this
            }
            (LEGACY, "builder") => self.allocate(LEGACY_BUILDER, Data::Text("§".into()))?,
            (LEGACY_BUILDER,"hexCharacter")=>{self.put(this,"hexCharacter",first()?)?;this}
            (LEGACY_BUILDER, "character") | (LEGACY, "legacy") => {
                let ch = char::from_u32(first()?.int()? as u32).ok_or_else(|| Fault::missing(&m))?;
                if m.class==LEGACY{self.named(LEGACY,&ch.to_string())?}
                else{
                    self.object_mut(this)?.data = Data::Text(ch.to_string());
                    this
                }
            }
            (LEGACY_BUILDER, "hexColors" | "useUnusualXRepeatedCharacterHexFormat") => {
                self.put(this,m.name,true.into())?;
                this
            }
            (LEGACY_BUILDER, "build") => self.copy_object(this,LEGACY)?,
            (LEGACY, "legacySection" | "legacyAmpersand") => self.named(LEGACY, if m.name == "legacySection" { "§" } else { "&" })?,
            (MINI, "miniMessage") | (PLAIN, "plainText") =>
                self.named(m.class, m.name)?,
            (PACK_INFO,"resourcePackInfo") if args.len()==3=>{
                let pack=self.new_object(PACK_INFO)?;
                for (name,&value) in ["id","uri","hash"].into_iter().zip(args){self.put(pack,name,value)?;}
                pack
            }
            (PACK_INFO,"id"|"uri"|"hash")=>self.field(this,m.name),
            (PACK_INFO,"resourcePackInfo") if args.is_empty()=>self.new_object(PACK_BUILDER)?,
            (PACK_INFO,"toBuilder")=>self.copy_object(this,PACK_BUILDER)?,
            (PACK_BUILDER,"id"|"uri"|"hash")=>{
                if first()?==Null{return Err(Fault::null());}
                self.put(this,m.name,first()?)?;
                this
            }
            (PACK_BUILDER,"build")=>{
                let uri=self.field(this,"uri");
                if uri==Null{return Err(Fault::null());}
                if self.field(this,"id")==Null{
                    let text=self.describe(uri,"")?;
                    let bytes=self.allocate("[B",Data::Bytes(text.into_bytes()))?;
                    let id=self.invoke(Member::new("java/util/UUID","nameUUIDFromBytes","([B)Ljava/util/UUID;"),None,&[bytes],true)?;
                    self.put(this,"id",id)?;
                }
                if self.field(this,"hash")==Null{
                    let hash=self.string("")?;
                    self.put(this,"hash",hash)?;
                }
                self.copy_object(this,PACK_INFO)?
            }
            ("net/kyori/adventure/util/UTF8ResourceBundleControl","get")=>{
                let format=self.string("java.properties")?;
                let formats=self.list(vec![format])?;
                let control=self.new_object("java/util/ResourceBundle$Control")?;
                self.put(control,"formats",formats)?;
                self.put(control,"fallback",true.into())?;
                control
            }
            (PACK_INFO,"asResourcePackInfo")|(PACK_REQUEST,"asResourcePackRequest")=>this,
            (PACK_REQUEST,"resourcePackRequest") if args.is_empty()=>{
                let builder=self.new_object(REQUEST_BUILDER)?;
                let packs=self.list(Vec::new())?;
                self.put(builder,"packs",packs)?;
                self.put(builder,"replace",true.into())?;
                builder
            }
            (PACK_REQUEST,"resourcePackRequest")=>self.copy_object(first()?,REQUEST_BUILDER)?,
            (PACK_REQUEST,"addingRequest")=>{
                let request=self.new_object(PACK_REQUEST)?;
                let packs=self.pack_infos(args)?;
                self.put(request,"packs",packs)?;
                request
            }
            (REQUEST_BUILDER,"packs")=>{
                let packs=self.pack_infos(args)?;
                self.put(this,"packs",packs)?;
                this
            }
            (REQUEST_BUILDER,"callback"|"replace"|"required"|"prompt")=>{
                self.put(this,m.name,first()?)?;
                this
            }
            (REQUEST_BUILDER,"build")=>self.copy_object(this,PACK_REQUEST)?,
            (PACK_REQUEST,"packs"|"callback"|"prompt") if args.is_empty()=>self.field(this,m.name),
            (PACK_REQUEST,"replace"|"required") if args.is_empty()=>self.field(this,m.name).truth().into(),
            (PACK_REQUEST,"packs"|"callback"|"replace")=>{
                let request=self.copy_object(this,PACK_REQUEST)?;
                let value=if m.name=="packs"{self.pack_infos(args)?}else{first()?};
                self.put(request,m.name,value)?;
                request
            }
            (ANSI,"ansi")=>self.named(ANSI,"ansi")?,
            (ANSI,"serialize")=>{
                let message=self.message(first()?)?;
                self.charge(message.size())?;
                self.string(ansi_text(&message))?
            }
            (PLAIN,"builder")=>self.new_object(PLAIN_BUILDER)?,
            (PLAIN_BUILDER,"build")=>self.copy_object(this,PLAIN)?,
            (MINI,"builder")=>self.new_object(MINI_BUILDER)?,
            (MINI,"toBuilder")=>self.copy_object(this,MINI_BUILDER)?,
            (MINI_BUILDER,"editTags")=>{
                let builder=self.allocate(RESOLVER_BUILDER, Data::Map(Vec::new()))?;
                let previous=self.field(this,"tags");
                if previous==Null {self.put(builder,"groups",Value::Int(-1))?;}
                else {self.merge_resolvers(builder,&[previous])?;}
                self.virtual_call(first()?,"accept","(Ljava/lang/Object;)V",&[builder])?;
                let tags=self.copy_object(builder,RESOLVER)?;
                self.put(this,"tags",tags)?;
                this
            }
            (MINI_BUILDER,"tags"|"preProcessor"|"postProcessor"|"strict")=>{
                self.put(this,m.name,first()?)?;
                this
            }
            (MINI_BUILDER,"build")=>self.copy_object(this,MINI)?,
            (MINI,"strict")=>self.field(this,"strict").truth().into(),
            (MINI,"deserialize"|"deserializeOrNull"|"deserializeOr")=>{
                if first()?==Null&&m.name!="deserialize"{return Ok(Some(args.get(1).copied().unwrap_or_default()));}
                let pre=self.field(this,"preProcessor");
                let post=self.field(this,"postProcessor");
                let input=if pre==Null{first()?}else{self.virtual_call(pre,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?};
                let text=self.text(input)?.to_owned();
                let message=self.mini_with(this,&text,&args[1..])?;
                let component=self.component(message)?;
                if post==Null{component}else{self.virtual_call(post,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[component])?}
            }
            (LEGACY, "deserialize") => {
                let prefix = self.text(this)?.chars().next().ok_or_else(|| Fault::missing(&m))?;
                let message=Message::legacy_with_hex(self.text(first()?)?,prefix,self.legacy_marker(this));
                let message=if self.field(this,"extractUrls").truth(){self.extract_urls(message,self.field(this,"urlPattern"))?}else{message};
                self.component(message)?
            }
            (LEGACY, "serialize") => {
                let prefix = self.text(this)?.chars().next().ok_or_else(|| Fault::missing(&m))?;
                let message = self.message(first()?)?;
                let flattener=self.field(this,"flattener");
                let message=if flattener==Null{message}else{self.flatten_message(flattener,&message,0)?};
                let formats=self.field(this,"formats");
                let text=if formats==Null{message.legacy_string(prefix,self.legacy_marker(this),self.field(this,"hexColors").truth(),self.field(this,"useUnusualXRepeatedCharacterHexFormat").truth())}
                    else{self.custom_legacy(formats,&message,prefix)?};
                self.string(text)?
            }
            (PLAIN | MINI, "serialize" | "serializeOrNull") => {
                if first()? == Null { Null } else if m.class == MINI {
                    let message = self.message(first()?)?;
                    self.string(message.serialize_mini())?
                } else {
                    let flattener=self.field(this,"flattener");
                    let message=self.message(first()?)?;
                    let message=if flattener==Null{message}else{self.flatten_message(flattener,&message,0)?};
                    self.string(message.text())?
                }
            }
            (MINI, "stripTags") => {
                let message = self.mini_with(this,&self.text(first()?)?.to_owned(), &args[1..])?;
                self.string(message.text())?
            }
            (MINI, "escapeTags") => self.string(self.text(first()?)?.replace('<', "\\<"))?,
            (RESOLVER, "builder") => self.allocate(RESOLVER_BUILDER, Data::Map(Vec::new()))?,
            (RESOLVER_BUILDER, "resolver" | "resolvers") => {
                self.merge_resolvers(this, &self.resolver_inputs(args))?;
                this
            }
            (RESOLVER_BUILDER, "build") => self.copy_object(this,RESOLVER)?,
            (RESOLVER_BUILDER, "tag") => {
                let names=if self.vm.heap.class(first()?)?=="java/lang/String"{vec![first()?]}else{self.iterable_items(first()?)?};
                for name in names{self.map_put(this,name,arg(args,1)?)?;}
                this
            }
            (SINGLE|RESOLVER, "key"|"tag"|"has") if this!=Null => {
                let entries=self.pairs(this)?.to_vec();
                if m.name=="has"{
                    let name=self.text(first()?)?.to_ascii_lowercase();
                    let mut found=false;
                    for (key,_) in entries{found|=self.text(key)?.eq_ignore_ascii_case(&name);}
                    found.into()
                }else{
                    let &(key,value)=entries.first().ok_or_else(||Fault::invalid("empty tag resolver"))?;
                    if m.name=="key"{key}
                    else if self.vm.heap.class(value)?==TAG{value}
                    else{
                        let tag=self.new_object(TAG)?;
                        self.put(tag,"component",value)?;
                        tag
                    }
                }
            }
            (TAG,"styling")=>self.allocate(TAG,Data::Values(self.resolver_inputs(args)))?,
            (TAG,"inserting"|"selfClosingInserting")=>{
                let tag=self.new_object(TAG)?;
                self.put(tag,"component",first()?)?;
                tag
            }
            (RESOLVER,"standard") | (STANDARD,_)=>{
                let groups=match m.name{
                    "defaults"|"standard"=>-1,
                    "color"=>TagGroup::Color as i32,
                    "shadowColor"=>TagGroup::Shadow as i32,
                    "decorations"|"decoration"=>TagGroup::Decoration as i32,
                    "newline"=>TagGroup::Newline as i32,
                    "reset"=>TagGroup::Reset as i32,
                    "clickEvent"=>TagGroup::Click as i32,
                    "hoverEvent"=>TagGroup::Hover as i32,
                    "insertion"=>TagGroup::Insertion as i32,
                    "font"=>TagGroup::Font as i32,
                    "keybind"=>TagGroup::Keybind as i32,
                    "translatable"=>TagGroup::Language as i32,
                    "translatableFallback"=>TagGroup::Fallback as i32,
                    "selector"=>TagGroup::Selector as i32,
                    "score"=>TagGroup::Score as i32,
                    "nbt"=>TagGroup::Nbt as i32,
                    "gradient"=>TagGroup::Gradient as i32,
                    "rainbow"=>TagGroup::Rainbow as i32,
                    "transition"=>TagGroup::Transition as i32,
                    "pride"=>TagGroup::Pride as i32,
                    "head"=>TagGroup::Head as i32,
                    "sprite"=>TagGroup::Sprite as i32,
                    _=>return Ok(None),
                };
                let resolver=self.allocate(RESOLVER,Data::Map(Vec::new()))?;
                self.put(resolver,"groups",Value::Int(groups))?;
                resolver
            }
            (RESOLVER, "empty" | "resolver") | (PLACEHOLDER, "parsed" | "unparsed" | "component") => {
                let single = args.len() == 2 && self.vm.heap.class(first()?)? == "java/lang/String";
                let ty = if single { SINGLE } else { RESOLVER };
                let resolver = self.allocate(ty, Data::Map(Vec::new()))?;
                if single {
                    let value = if m.name == "parsed" {
                        let text = self.text(args[1])?.to_owned();
                        let message = self.mini_message(&text, &[])?;
                        self.component(message)?
                    } else { args[1] };
                    self.map_put(resolver, args[0], value)?;
                } else {
                    self.merge_resolvers(resolver, &self.resolver_inputs(args))?;
                }
                resolver
            }
            ("net/kyori/adventure/util/Ticks","duration")=>self.duration(i128::from(first()?.long()?)*50_000_000)?,
            (COLOR|NAMED_COLOR|"net/kyori/adventure/util/RGBLike","asHexString"|"value"|"red"|"green"|"blue") if this!=Null=>{
                let rgb=self.text_rgb(this)?;
                match m.name{
                    "asHexString"=>self.string(format!("#{rgb:06x}"))?,
                    "red"=>Value::Int((rgb>>16) as i32),
                    "green"=>Value::Int(((rgb>>8)&255) as i32),
                    "blue"=>Value::Int((rgb&255) as i32),
                    _=>Value::Int(rgb as i32),
                }
            }
            ("net/kyori/adventure/util/HSVLike","fromRGB"|"hsvLike")|(COLOR|NAMED_COLOR|"net/kyori/adventure/util/RGBLike","asHSV")=>{
                let components=if m.name!="hsvLike"{
                    let channels=if m.name=="asHSV"{
                        render::channels(self.text_rgb(this)?)
                    }else{[arg(args,0)?.int()?,arg(args,1)?.int()?,arg(args,2)?.int()?]};
                    render::hsv(channels)
                }else{[arg(args,0)?.float()?,arg(args,1)?.float()?,arg(args,2)?.float()?]};
                let color=self.new_object("net/kyori/adventure/util/HSVLike")?;
                for (key,value) in ["h","s","v"].into_iter().zip(components){self.put(color,key,Value::Float(value))?;}
                color
            }
            ("net/kyori/adventure/util/HSVLike","h"|"s"|"v")=>self.field(this,m.name),
            (COLOR, "color" | "fromHexString"|"fromCSSHexString")=>{
                let number=match first()?{
                    Value::Int(n) if args.len()==1=>n&0xffffff,
                    Value::Int(_)|Value::Float(_) if args.len()==3=>{
                        let mut rgb=0;
                        for &channel in args{
                            let n=if let Value::Float(f)=channel{(f*255.0)as i32}else{channel.int()?};
                            rgb=(rgb<<8)|(n&255);
                        }
                        rgb
                    }
                    value if m.name=="color"=>self.text_rgb(value)? as i32,
                    value=>{
                        let Some(hex)=self.text(value)?.strip_prefix('#')else{return Ok(Some(Null))};
                        if !hex.as_bytes().iter().all(u8::is_ascii_hexdigit){return Ok(Some(Null));}
                        if m.name=="fromCSSHexString"&&hex.len()==3{
                            hex.bytes().fold(0,|c,h|(c<<8)|(h as char).to_digit(16).unwrap_or_default() as i32*17)
                        }else if hex.len()==6{i32::from_str_radix(hex,16).unwrap_or_default()}else{return Ok(Some(Null));}
                    }
                };
                if let Some(name)=crate::message::COLORS.iter().find(|n|crate::message::rgb(n)==Some(number as u32)){
                    self.named(NAMED_COLOR,&name.to_ascii_lowercase())?
                }else{self.named(COLOR,&format!("#{number:06x}"))?}
            }
            (CLICK, "openUrl" | "openFile" | "runCommand" | "suggestCommand" | "copyToClipboard" | "changePage") => {
                let name = match m.name {
                    "openUrl" => "open_url",
                    "openFile" => "open_file",
                    "changePage" => "change_page",
                    "runCommand" => "run_command",
                    "suggestCommand" => "suggest_command",
                    _ => "copy_to_clipboard",
                };
                let value=if let Value::Int(page)=first()?{self.string(page.to_string())?}else{first()?};
                self.click_event(name,value)?
            }
            (HOVER, "showText") => {
                let message = self.message(first()?)?;
                self.allocate(HOVER, Data::Rich(Box::new(message)))?
            }
            (OBJECT_CONTENTS,"sprite")=>{
                let (atlas,sprite)=match args{
                    [sprite]=>("minecraft:blocks".to_owned(),self.text(*sprite)?.to_owned()),
                    [atlas,sprite]=>(self.text(*atlas)?.to_owned(),self.text(*sprite)?.to_owned()),
                    _=>return Ok(None),
                };
                let message=Message::content(Content::Sprite{atlas,sprite});
                self.allocate(SPRITE,Data::Rich(Box::new(message)))?
            }
            (SPRITE,"atlas"|"sprite")=>{
                let message=self.message(this)?;
                let Some(Content::Sprite{atlas,sprite})=message.root_content() else{return Err(Fault::invalid("expected sprite"));};
                self.key_class(if m.name=="atlas"{atlas}else{sprite},super::keys::ADVENTURE_KEY)?
            }
            (OBJECT_BUILDER|OBJECT,"contents")=>{
                if args.is_empty(){self.field(this,"contents")}else{
                    let value=first()?;
                    let content=self.message(value)?.root_content().cloned().ok_or_else(||Fault::invalid("invalid object contents"))?;
                    let message=self.message(this)?.with_root(content);
                    let result=self.build_component(this,message)?;
                    self.put(result,"contents",value)?;
                    result
                }
            }
            (KEYBIND_BUILDER,"keybind")=>{
                let key=Content::Keybind(self.text(first()?)?.to_owned());
                let message=self.message(this)?.with_root(key);
                self.build_component(this,message)?
            }
            (COMPONENT,"text"|"translatable"|"keybind"|"object") if args.is_empty()||m.descriptor.starts_with("(Ljava/util/function/Consumer;")=>{
                let builder=match m.name{
                    "translatable"=>self.translation_builder()?,
                    name=>{
                        let ty=match name{"object"=>OBJECT_BUILDER,"keybind"=>KEYBIND_BUILDER,_=>BUILDER};
                        self.allocate(ty,Data::Rich(Box::new(Message::style_only(Style::default()))))?
                    }
                };
                if args.is_empty(){builder}else{
                    self.virtual_call(first()?,"accept","(Ljava/lang/Object;)V",&[builder])?;
                    let message=self.message(builder)?;
                    self.component(message)?
                }
            }
            (ARGUMENT,_)| (TRANSLATION|TRANSLATION_BUILDER,"key"|"fallback"|"arguments"|"args"|"toBuilder")=>return self.translation_api(m,this,args),
            (COMPONENT, "keybind" | "selector" | "score" | "translatable") if !args.is_empty() => {
                let key = if m.descriptor.starts_with("(Lnet/kyori/adventure/translation/Translatable;") {
                    let source = first()?;
                    if source == Null { return Err(Fault::null()); }
                    let key = self.virtual_call(source, "translationKey", "()Ljava/lang/String;", &[])?;
                    self.text(key)?.to_owned()
                } else { self.text(first()?)?.to_owned() };
                let mut styles = Vec::new();
                let content = match m.name {
                    "keybind" => { styles.extend_from_slice(&args[1..]); Content::Keybind(key) }
                    "selector" => Content::Selector {
                        pattern:key, separator:args.get(1).copied().filter(|v|*v!=Null).map(|v|self.message(v)).transpose()?,
                    },
                    "score" => Content::Score { name:key, objective:self.text(arg(args,1)?)?.to_owned() },
                    _ => {
                        let mut fallback = None;
                        let mut arguments = Vec::new();
                        let mut bytes = 0;
                        for &item in &args[1..] {
                            if item==Null {continue;}
                            let ty=self.vm.heap.class(item)?;
                            if ty=="java/lang/String"{fallback=Some(self.text(item)?.to_owned());}
                            else if ty.ends_with("TextColor") || matches!(ty,DECORATION|DECORATION_STATE) || ty.ends_with("TextDecoration;") {
                                styles.push(item);
                            }else{
                                self.add_arguments(&mut arguments,&mut bytes,&[item])?;
                            }
                        }
                        Content::Language { key, fallback, arguments }
                    }
                };
                let mut message=Message::content(content);
                for style in styles {if style!=Null {self.styled(&mut message,style)?;}}
                self.component(message)?
            }
            (COMPONENT,"textOfChildren")=>{
                let message=self.join_messages(args)?;
                self.component(message)?
            }
            (COMPONENT, "text" | "empty" | "newline" | "space") => {
                let text = match m.name {
                    "text" => self.describe(first()?, m.arguments().next().unwrap_or_default())?,
                    "newline" => "\n".into(),
                    "space" => " ".into(),
                    _ => String::new(),
                };
                let mut message = Message::literal(&text);
                for &style in args.iter().skip(1) {
                    if style != Null { self.styled(&mut message, style)?; }
                }
                self.component(message)?
            }
            (_, "build" | "asComponent") if matches!(self.vm.heap.class(this)?,BUILDER|TRANSLATION_BUILDER|OBJECT_BUILDER|KEYBIND_BUILDER) => {
                let message = self.message(this)?;
                let value=self.component(message)?;
                if self.vm.heap.class(this)?==OBJECT_BUILDER{
                    let contents=self.field(this,"contents");
                    if contents==Null{return Err(Fault::new("java/lang/IllegalStateException","missing object contents"));}
                    self.put(value,"contents",contents)?;
                }
                value
            }
            (_, "asComponent") => this,
            (_, "append" | "appendNewline" | "appendSpace") if this != Null => {
                let mut message = self.message(this)?;
                if m.name == "append" {
                    for value in self.resolver_inputs(args) {
                        message.append(&self.message(value)?, &Style::default());
                    }
                } else {
                    message.append(&Message::literal(if m.name == "appendSpace" { " " } else { "\n" }), &Style::default());
                }
                self.build_component(this, message)?
            }
            (_,"decorations") if args.is_empty()=>{
                let style=self.message(this)?.appearance();
                let mut entries=Vec::new();
                for key in crate::message::DECORATIONS{
                    let decoration=self.enum_value("net/kyori/adventure/text/format/TextDecoration",&key.to_ascii_uppercase())?;
                    let name=match style.decoration(key){Some(true)=>"TRUE",Some(false)=>"FALSE",None=>"NOT_SET"};
                    let state=self.enum_value(STATE,name)?;
                    entries.push((decoration,state));
                }
                let result=self.allocate("java/util/EnumMap",Data::Map(entries))?;
                self.put(result,"immutable",true.into())?;
                result
            }
            (_,"decorations") if m.descriptor.starts_with("(Ljava/util/Set;Z)")=>{
                let mut message=self.message(this)?;
                let enabled=arg(args,1)?.truth();
                for decoration in self.iterable_items(first()?)?{
                    let key=self.text(decoration)?.to_ascii_lowercase();
                    message.style(|style|{style.decorate(&key,enabled);});
                }
                self.build_component(this,message)?
            }
            (_,"decorations")=>{
                let mut message=self.message(this)?;
                for &(decoration,state) in self.pairs(first()?)?{
                    let key=self.text(decoration)?.to_ascii_lowercase();
                    let value=self.text(state)?;
                    message.style(|style|if value=="NOT_SET"{style.unset_decoration(&key)}else{style.decorate(&key,value=="TRUE");});
                }
                self.build_component(this,message)?
            }
            (_, "content") if args.is_empty() => self.string(self.text(this)?.to_owned())?,
            (_, "content") => {
                let message=self.message(this)?.with_text_root(self.text(first()?)?);
                self.build_component(this,message)?
            }
            (_, "color" | "shadowColor" | "colorIfAbsent" | "decorate" | "decoration" | "decorationIfAbsent" | "hasDecoration" | "clickEvent" | "hoverEvent" | "insertion" | "font")
                if this != Null && !args.is_empty() =>
            {
                let mut message = self.message(this)?;
                let item = first()?;
                match m.name {
                    "shadowColor"=>{
                        let color=if item==Null{None}else{Some(self.shadow_argb(item)?)};
                        message.style(|style|style.shadow_color=color);
                    }
                    "insertion"|"font"=>{
                        let value=if item==Null{None}else{Some(self.text(item)?.to_owned())};
                        message.style(|style|if m.name=="font"{style.font=value.clone()}else{style.insertion=value.clone()});
                    }
                    "clickEvent" if item==Null=>message.style(|s|s.click=None),
                    "hoverEvent"=>self.apply_hover(&mut message,item)?,
                    "color" if item==Null=>message.style(|s|s.color=None),
                    "colorIfAbsent"=>{
                        if item!=Null{
                            let color=if self.vm.heap.class(item)?==NAMED_COLOR{self.text(item)?.to_ascii_lowercase()}else{format!("#{:06x}",self.text_rgb(item)?)};
                            message.style(|s|{if s.color.is_none(){s.color=Some(color.clone());}});
                        }
                    }
                    "decoration" | "decorationIfAbsent" | "hasDecoration" => {
                        let key = self.text(item)?.to_ascii_lowercase();
                        if args.len()==1 {
                            let state=message.parts().next().and_then(|(_,style)|style.decoration(&key));
                            if m.name=="hasDecoration" {return Ok(Some((state==Some(true)).into()));}
                            let name=match state{Some(true)=>"TRUE",Some(false)=>"FALSE",None=>"NOT_SET"};
                            return self.enum_value(STATE,name).map(Some);
                        }
                        let value=arg(args,1)?;
                        let state=match self.text(value).ok(){
                            Some("NOT_SET")=>None,Some("TRUE")=>Some(true),Some("FALSE")=>Some(false),
                            _=>Some(value.truth()),
                        };
                        message.style(|style| {
                            if m.name=="decorationIfAbsent" && style.decoration(&key).is_some(){return;}
                            if let Some(state)=state {style.decorate(&key,state);} else {style.unset_decoration(&key);}
                        });
                    }
                    _ => self.styled(&mut message, item)?,
                }
                self.build_component(this, message)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
#[test]
fn shadow_color_survives_component_storage_and_clearing() -> Result<()> {
    let mut plugins = crate::vm::test_plugins();
    let mut vm = Execution::new(&mut plugins, None, 0);
    let shadow = vm.adventure(
        Member::new(SHADOW, "shadowColor", "(IIII)Lnet/kyori/adventure/text/format/ShadowColor;"),
        Value::Null, &[1, 2, 3, 128].map(Value::Int),
    )?.unwrap();
    let component = vm.component(Message::literal("test"))?;
    let descriptor = "(Lnet/kyori/adventure/util/ARGBLike;)Lnet/kyori/adventure/text/Component;";
    let setter = Member::new(COMPONENT, "shadowColor", descriptor);
    let colored = vm.adventure(setter, component, &[shadow])?.unwrap();
    let tag = crate::message_tag(&vm.message(colored)?);
    let message = Message::from_tag(&tag);
    assert_eq!(message.appearance().shadow_color, Some(i32::from_be_bytes([128, 1, 2, 3])));
    let plain = vm.adventure(setter, colored, &[Value::Null])?.unwrap();
    assert_eq!(vm.message(plain)?.appearance().shadow_color, None);
    Ok(())
}

#[cfg(test)]
#[test]
fn object_builders_keep_sprites_before_their_children() -> Result<()> {
    let mut plugins = crate::vm::test_plugins();
    let mut vm = Execution::new(&mut plugins, None, 0);
    let builder = vm.adventure(Member::new(COMPONENT,"object","()Lnet/kyori/adventure/text/ObjectComponent$Builder;"),Value::Null,&[])?.unwrap();
    let sprite = vm.string("minecraft:item/diamond")?;
    let contents = vm.adventure(Member::new(OBJECT_CONTENTS,"sprite","(Lnet/kyori/adventure/key/Key;)Lnet/kyori/adventure/text/object/SpriteObjectContents;"),Value::Null,&[sprite])?.unwrap();
    let child = vm.component(Message::literal("Diamond"))?;
    vm.adventure(Member::new(OBJECT_BUILDER,"append","(Lnet/kyori/adventure/text/Component;)Lnet/kyori/adventure/text/ComponentBuilder;"),builder,&[child])?.unwrap();
    vm.adventure(Member::new(OBJECT_BUILDER,"contents","(Lnet/kyori/adventure/text/object/ObjectContents;)Lnet/kyori/adventure/text/ObjectComponent$Builder;"),builder,&[contents])?.unwrap();
    let object = vm.adventure(Member::new(OBJECT_BUILDER,"build","()Lnet/kyori/adventure/text/BuildableComponent;"),builder,&[])?.unwrap();
    let message = vm.message(object)?;
    assert!(matches!(message.root_content(),Some(Content::Sprite{atlas,sprite}) if atlas=="minecraft:blocks" && sprite=="minecraft:item/diamond"));
    assert_eq!(message.parts().last().unwrap().0, "Diamond");
    Ok(())
}
