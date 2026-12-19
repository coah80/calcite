use super::data::COMPONENT;
use crate::java::arg;
use crate::message::{Hover,Message,Style};
use crate::vm::{Data,Execution,Member,Result,Value};

const FONT: &str = "net/minecraft/network/chat/FontDescription";
const RESOURCE: &str = "net/minecraft/network/chat/FontDescription$Resource";
const COLOR: &str = "net/minecraft/network/chat/TextColor";
const FORMATTING: &str = "net/minecraft/ChatFormatting";
const MUTABLE:&str="net/minecraft/network/chat/MutableComponent";
pub(super) const PLAIN:&str="net/minecraft/network/chat/contents/PlainTextContents";
pub(super) const STYLE:&str="net/minecraft/network/chat/Style";
const CLICK:&str="net/minecraft/network/chat/ClickEvent";
const HOVER:&str="net/minecraft/network/chat/HoverEvent";
const SHOW_TEXT:&str="net/minecraft/network/chat/HoverEvent$ShowText";
const SUGGEST:&str="net/minecraft/network/chat/ClickEvent$SuggestCommand";
const RUN:&str="net/minecraft/network/chat/ClickEvent$RunCommand";
const OPEN:&str="net/minecraft/network/chat/ClickEvent$OpenUrl";
const COPY:&str="net/minecraft/network/chat/ClickEvent$CopyToClipboard";

pub(super) fn native(name:&str)->bool{
    matches!(name,FONT|RESOURCE|COLOR|COMPONENT|MUTABLE|PLAIN|STYLE|CLICK|HOVER|SHOW_TEXT|SUGGEST|RUN|OPEN|COPY)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(RESOURCE,FONT)|(MUTABLE,COMPONENT)|(SUGGEST|RUN|OPEN|COPY,CLICK)|(SHOW_TEXT,HOVER))
}

impl Execution<'_>{
    pub(super) fn native_text_style(&mut self,style:Style)->Result<Value>{
        self.allocate(STYLE,Data::Rich(Box::new(Message::style_only(style))))
    }

    pub(super) fn native_chat_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (RESOURCE,"<init>") => { self.put(this,"id",first()?)?; Null }
            (RESOURCE,"id") => self.field(this,"id"),
            (COLOR,"fromRgb") => self.named(COLOR, &format!("#{:06x}", first()?.int()? & 0xffffff))?,
            (COLOR,"fromLegacyFormat") => {
                let name=self.text(first()?)?.to_ascii_lowercase();
                if crate::message::COLORS.contains(&name.as_str()){self.named(COLOR,&name)?}else{Null}
            }
            (COLOR,"getValue") => Value::Int(crate::message::rgb(self.text(this)?)
                .ok_or_else(|| crate::vm::Fault::invalid("invalid text color"))? as i32),
            (PLAIN,"create"|"of")=>self.allocate(PLAIN,Data::Text(self.text(first()?)?.to_owned()))?,
            (PLAIN,"text")=>self.string(self.text(this)?.to_owned())?,
            (MUTABLE,"create") if self.vm.heap.class(first()?)?==PLAIN=>{
                let text=self.text(first()?)?.to_owned();
                self.allocate(MUTABLE,Data::Rich(Box::new(Message::literal(&text))))?
            }
            (COMPONENT,"literal"|"empty"|"nullToEmpty")=>{
                let text=if m.name=="empty"||m.name=="nullToEmpty"&&first()?==Null{""}else{self.text(first()?)?};
                self.allocate(MUTABLE,Data::Rich(Box::new(Message::literal(text))))?
            }
            (COMPONENT|MUTABLE,"getStyle")=>{
                let text=self.message(this)?;
                self.native_text_style(text.appearance())?
            }
            (COMPONENT|MUTABLE,"copy")=>{let value=self.message(this)?;self.allocate(MUTABLE,Data::Rich(Box::new(value)))?}
            (COMPONENT|MUTABLE,"getString")=>{let text=self.message(this)?;self.string(text.text())?}
            (MUTABLE,"withColor"|"append"|"withStyle"|"setStyle")=>{
                let mut text=self.message(this)?;
                let value=first()?;
                match m.name{
                    "append"=>text.append(&self.message(value)?,&text.appearance()),
                    "withColor"=>{
                        let color=format!("#{:06x}",value.int()?&0xffffff);
                        text.style(|s|s.color=Some(color.clone()));
                    }
                    _=>{
                        let style=if m.descriptor.starts_with("(Ljava/util/function/UnaryOperator;"){
                            let initial=self.native_text_style(text.appearance())?;
                            self.virtual_call(value,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[initial])?
                        }else if self.vm.heap.class(value)?==STYLE{value}else{return Ok(None)};
                        let style=self.message(style)?.appearance();
                        if text.parts().count()==0{text=Message::style_only(style);}
                        else if m.name=="setStyle"||text.parts().count()==1{text.apply_style(&style);}
                        else{text.style(|s|s.inherit(&style));}
                    }
                }
                self.vm.heap.reserve(text.size())?;
                self.object_mut(this)?.data=Data::Rich(Box::new(text));
                this
            }
            (SUGGEST|RUN|OPEN|COPY|SHOW_TEXT,"<init>")=>{self.put(this,"value",first()?)?;Null}
            (SUGGEST|RUN|OPEN|COPY|SHOW_TEXT,"value"|"uri"|"command"|"text")=>self.field(this,"value"),
            (STYLE,"withFont"|"withBold"|"withItalic"|"withUnderlined"|"withStrikethrough"|"withObfuscated"|"withInsertion"|"withClickEvent"|"withHoverEvent"|"withColor")=>{
                let mut style=self.message(this)?.appearance();
                let value=first()?;
                match m.name{
                    "withFont"=>style.font=if value==Null{None}else{Some(self.text(self.field(value,"id"))?.to_owned())},
                    "withInsertion"=>style.insertion=if value==Null{None}else{Some(self.text(value)?.to_owned())},
                    "withColor" if m.descriptor.starts_with("(I")=>style.color=Some(format!("#{:06x}",value.int()?&0xffffff)),
                    "withColor" if value==Null=>style.color=None,
                    "withColor" if self.vm.heap.class(value)?==COLOR=>style.color=Some(self.text(value)?.to_owned()),
                    "withColor" if self.vm.heap.class(value)?==FORMATTING=>{
                        let name=self.text(value)?.to_ascii_lowercase();
                        style.color=crate::message::COLORS.contains(&name.as_str()).then_some(name);
                    }
                    "withColor"=>return Ok(None),
                    "withHoverEvent"=>{
                        style.hover=if value==Null{None}else if self.vm.heap.class(value)?==SHOW_TEXT{
                            Some(Hover::Text(self.message(self.field(value,"value"))?.into()))
                        }else{return Ok(None)};
                    }
                    "withClickEvent"=>{
                        style.click=if value==Null{None}else{
                            let action=match self.vm.heap.class(value)?{
                                SUGGEST=>"suggest_command",RUN=>"run_command",OPEN=>"open_url",COPY=>"copy_to_clipboard",_=>return Ok(None)
                            };
                            Some((action.into(),self.text(self.field(value,"value"))?.to_owned()))
                        };
                    }
                    _=>{
                        let key=m.name[4..].to_ascii_lowercase();
                        if value==Null{style.unset_decoration(&key);}else{style.decorate(&key,self.adapt(value,"Z")?.truth());}
                    }
                }
                self.native_text_style(style)?
            }
            _=>return Ok(None)
        }))
    }
}
