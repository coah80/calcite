mod content;
mod mini;
mod gradient;
pub(crate) use gradient::rgb;
pub(crate) use content::Content;

use std::sync::Arc;
use std::ops::Range;
use calcite_nbt::{Tag,text::{Text,compound}};

pub(crate) const COLORS: [&str; 16] = [
    "black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray",
    "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white",
];
pub(crate) const DECORATIONS: [&str; 5] = ["obfuscated", "bold", "strikethrough", "underlined", "italic"];
const CODES: &str = "0123456789abcdefklmnor";
const LIMIT: usize = 1 << 20;

#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) enum Hover {
    Text(Arc<Message>),
    Item(Arc<crate::Item>),
    Entity{kind:String,id:u128,name:Option<Arc<Message>>},
}

impl Hover{
    fn size(&self)->usize{
        match self{
            Self::Text(text)=>text.size(),
            Self::Entity{kind,name,..}=>kind.len()+name.as_ref().map_or(0,|n|n.size()),
            Self::Item(item)=>size_of::<crate::Item>()+item.kind.len()+item.encoded.len(),
        }
    }

    fn depth(&self)->usize{
        match self{Self::Text(text)|Self::Entity{name:Some(text),..}=>text.depth(),_=>0}
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Style {
    pub color: Option<String>,
    pub shadow_color: Option<i32>,
    pub click: Option<(String, String)>,
    pub(crate) hover: Option<Hover>,
    content: Option<Arc<Content>>,
    gradient: Option<usize>,
    pub insertion: Option<String>,
    pub font:Option<String>,
    flags: u8,
    specified: u8,
}

pub(crate) enum MiniTag {
    Reset,
    Insert(Message),
    Style(Style),
}

pub(crate) enum TagGroup {
    Color=1,
    Decoration=2,
    Newline=4,
    Reset=8,
    Click=16,
    Hover=32,
    Insertion=64,
    Font=128,
    Keybind=256,
    Language=512,
    Fallback=1024,
    Selector=2048,
    Score=4096,
    Nbt=8192,
    Gradient=16384,
    Rainbow=32768,
    Transition=65536,
    Head=131072,
    Sprite=262144,
    Shadow=524288,
    Pride=1048576,
}

impl Style {
    pub fn decorations(&self) -> impl Iterator<Item = &'static str> + '_ {
        DECORATIONS.into_iter().enumerate().filter_map(|(index, key)| (self.flags & (1 << index) != 0).then_some(key))
    }

    pub(crate) fn decorate(&mut self, key: &str, state: bool) -> bool {
        let Some(index) = DECORATIONS.iter().position(|s| *s == key) else { return false };
        self.specified |= 1 << index;
        if state { self.flags |= 1 << index; } else { self.flags &= !(1 << index); }
        true
    }

    pub(crate) fn decoration(&self, key: &str) -> Option<bool> {
        let index = DECORATIONS.iter().position(|s| *s == key)?;
        (self.specified & (1 << index) != 0).then_some(self.flags & (1 << index) != 0)
    }

    pub(crate) fn unset_decoration(&mut self, key: &str) {
        if let Some(index) = DECORATIONS.iter().position(|s| *s == key) {
            self.flags &= !(1 << index);
            self.specified &= !(1 << index);
        }
    }

    pub(crate) fn inherit(&mut self, parent: &Self) {
        self.flags |= parent.flags & !self.specified;
        self.specified |= parent.specified;
        if self.color.is_none() && self.gradient.is_none() { self.color.clone_from(&parent.color); self.gradient=parent.gradient; }
        if self.click.is_none() { self.click.clone_from(&parent.click); }
        if self.hover.is_none() { self.hover.clone_from(&parent.hover); }
        if self.shadow_color.is_none(){self.shadow_color=parent.shadow_color;}
        if self.insertion.is_none(){self.insertion.clone_from(&parent.insertion);}
        if self.font.is_none(){self.font.clone_from(&parent.font);}
    }

    fn bytes(&self) -> usize {
        self.color.as_ref().map_or(0, String::len) + self.hover.as_ref().map_or(0, |value| value.size())
            + self.content.as_ref().map_or(0, |content| content.bytes())
            + self.insertion.as_ref().map_or(0,String::len) + self.font.as_ref().map_or(0,String::len)
            + self.click.as_ref().map_or(0, |(a, b)| a.len() + b.len())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    plain: String,
    parts: Vec<(Range<usize>, Style)>,
    style_bytes: usize,
}

pub(crate) fn color_code(name: &str) -> Option<char> {
    let name = name.to_ascii_lowercase();
    let index = match name.as_str() {
        "reset" => 21,
        "magic" => 16,
        "underline" => 19,
        _ => COLORS.iter().chain(&DECORATIONS).position(|&c| c == name)?,
    };
    CODES.chars().nth(index)
}

pub(crate) fn legacy_hex(hex:&str,prefix:char)->String{
    let mut value=String::with_capacity(21);
    value.extend([prefix,'x']);
    for digit in hex.chars(){value.extend([prefix,digit]);}
    value
}

pub(crate) fn color_name(name: &str) -> Option<&str> {
    let color = match name {
        "grey" => "gray",
        "dark_grey" => "dark_gray",
        "purple" => "dark_purple",
        _ => name,
    };
    (COLORS.contains(&color) || color.len() == 7 && color.starts_with('#')
        && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)).then_some(color)
}

impl Message {
    pub fn json(&self)->String{
        use calcite_java_core::gson;
        let component=calcite_nbt::text::component_json(&message_tag(self));
        gson::to_string(&component,gson::Style{pretty:false,html_safe:false})
    }

    pub fn from_tag(tag:&Tag)->Self { Self::from_tag_at(tag,0) }

    fn from_tag_at(tag:&Tag,start:usize)->Self {
        fn visit(message:&mut Message,tag:&Tag,parent:&Style,depth:usize) {
            if depth>32||message.plain.len()>=LIMIT{return;}
            match tag {
                Tag::String(text)=>message.push(text,parent),
                Tag::List(parts)=>for part in parts {visit(message,part,parent,depth+1);},
                Tag::Compound(fields)=>{
                    let mut style=parent.clone();
                    if let Some(v)=fields.int("shadow_color"){style.shadow_color=Some(v);}
                    if let Some(v)=fields.string("insertion"){style.insertion=Some(v.into());}
                    if let Some(v)=fields.string("font"){style.font=Some(v.into());}
                    if let Some(color)=fields.string("color"){style.color=color_name(color).map(str::to_owned);}
                    for key in DECORATIONS {
                        if let Some(flag)=fields.boolean(key){style.decorate(key,flag);}
                    }
                    if let Some(click)=fields.compound("click_event").or_else(||fields.compound("clickEvent")) && let Some(action)=click.string("action")
                        &&let Some(value)=click.string(match action{"open_url"=>"url","copy_to_clipboard"=>"value",_=>"command"}).or_else(||click.string("value")){
                        style.click=Some((action.into(),value.into()));
                    }
                    let hover_event=fields.compound("hover_event").or_else(||fields.compound("hoverEvent"));
                    if let Some(hover)=hover_event && hover.string("action")==Some("show_text") {
                        style.hover=hover.get("value").or_else(||hover.get("contents")).map(|value|Hover::Text(Arc::new(Message::from_tag_at(value,depth+1))));
                    } else if let Some(hover)=hover_event && hover.string("action")==Some("show_entity")
                        &&let Some(kind)=hover.string("id")&&let Some(id)=hover.get("uuid").and_then(|uuid|match uuid{
                            Tag::IntArray(values) if values.len()==4=>Some(values.iter().fold(0u128,|v,&part|(v<<32)|u128::from(part as u32))),
                            Tag::String(value)=>calcite_java_core::uuid::uuid_from_string(value),
                            _=>None,
                        }){
                        let name=hover.get("name").map(|tag|Arc::new(Message::from_tag_at(tag,depth+1)));
                        style.hover=Some(Hover::Entity{kind:kind.to_owned(),id,name});
                    } else if let Some(hover)=hover_event && hover.string("action")==Some("show_item") {
                        style.hover=crate::Item::from_nbt(hover).ok().map(|item|Hover::Item(Arc::new(item)));
                    }
                    if let Some(text) = fields.string("text") {
                        message.push(text,&style);
                    } else if let Some(content)=Content::from_tag(fields,depth) {
                        message.push_content(content,&style);
                    }
                    if let Some(extra)=fields.list("extra"){for part in extra {visit(message,part,&style,depth+1);}}
                }
                _=>(),
            }
        }
        let mut message=Message::default();
        visit(&mut message,tag,&Style::default(),start);
        message
    }

    pub fn text(&self) -> &str {
        &self.plain
    }

    pub fn parts(&self) -> impl Iterator<Item = (&str, &Style)> {
        self.parts.iter().map(|(r, style)| (&self.plain[r.clone()], style))
    }

    pub fn is_plain(&self) -> bool {
        self.parts.iter().all(|(_, style)| style == &Style::default())
    }

    pub(crate) fn size(&self) -> usize {
        self.plain.capacity() + self.parts.capacity() * size_of::<(Range<usize>, Style)>() + self.style_bytes
    }

    pub(crate) fn style(&mut self, mut f: impl FnMut(&mut Style)) {
        for (_, style) in &mut self.parts {
            self.style_bytes -= style.bytes();
            f(style);
            self.style_bytes += style.bytes();
        }
    }

    pub(crate) fn appearance(&self)->Style{
        let mut style=if let [(_,style)]=self.parts.as_slice(){style.clone()}else{Style::default()};
        style.content=None;
        style
    }

    pub(crate) fn style_only(style:Style)->Self{
        Self{plain:String::new(),style_bytes:style.bytes(),parts:vec![(0..0,style)]}
    }

    pub(crate) fn apply_style(&mut self,style:&Style){
        self.style(|current|{
            let content=current.content.take();
            current.clone_from(style);
            current.content=content;
        });
    }

    pub(crate) fn literal(text: &str) -> Self {
        let mut result = Self::default();
        result.push(text, &Style::default());
        result
    }

    pub(crate) fn push(&mut self, text: &str, style: &Style) {
        if text.is_empty() && style.content.is_none() || self.size().saturating_add(style.bytes()).saturating_add(text.len()) > LIMIT {
            return;
        }
        let start = self.plain.len();
        self.plain.push_str(text);
        if let Some((range, prev)) = self.parts.last_mut() && range.start != range.end && style.content.is_none() && prev == style {
            range.end = self.plain.len();
        } else {
            self.parts.push((start..self.plain.len(), style.clone()));
            self.style_bytes += style.bytes();
        }
    }

    pub(crate) fn append(&mut self, other: &Self, parent: &Style) {
        for (text, style) in other.parts() {
            let mut style = style.clone();
            style.inherit(parent);
            self.push(text, &style);
        }
    }

    pub fn legacy(input: &str, prefix: char) -> Self {
        Self::legacy_with_hex(input,prefix,'#')
    }
    pub(crate) fn legacy_with_hex(input:&str,prefix:char,marker:char)->Self{
        let mut result = Self::default();
        let mut style = Style::default();
        let mut text = String::new();
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == prefix && chars.peek().is_some_and(|&ch|ch==marker||ch.eq_ignore_ascii_case(&'x')) {
                let mut remaining = chars.clone();
                let short = remaining.next() == Some(marker);
                let mut color = String::from("#");
                for _ in 0..6 {
                    if !short && remaining.next() != Some(prefix) { break; }
                    let Some(digit) = remaining.next().filter(|ch| ch.is_ascii_hexdigit()) else { break };
                    color.push(digit.to_ascii_lowercase());
                }
                if color.len() == 7 {
                    chars = remaining;
                    result.push(&text, &style);
                    text.clear();
                    style = Style { color: Some(color), ..Style::default() };
                    continue;
                }
            }
            if ch == prefix && let Some(code) = chars.peek().map(char::to_ascii_lowercase)
                && let Some(index) = CODES.find(code)
            {
                chars.next();
                result.push(&text, &style);
                text.clear();
                if let Some(color) = COLORS.get(index) {
                    style = Style { color: Some((*color).into()), ..Style::default() };
                } else if let Some(decoration) = DECORATIONS.get(index - COLORS.len()) {
                    style.decorate(decoration, true);
                } else {
                    style = Style::default();
                }
            } else {
                text.push(ch);
            }
        }
        result.push(&text, &style);
        result
    }

    pub(crate) fn serialize_mini(&self) -> String {
        let mut result = String::new();
        for (text, style) in self.parts() {
            if !result.is_empty() { result.push_str("<reset>"); }
            if let Some(color) = &style.color { result.push_str(&format!("<{color}>")); }
            if let Some(shadow)=style.shadow_color {
                let alpha=(shadow as u32 >> 24) as f32 / 255.;
                result.push_str(&format!("<shadow:#{:06x}:{alpha}>",shadow&0xffffff));
            }
            for name in DECORATIONS {
                if let Some(state) = style.decoration(name) {
                    let negation = if state { "" } else { "!" };
                    result.push_str(&format!("<{negation}{name}>"));
                }
            }
            if let Some((action,target)) = &style.click {
                result.push_str(&format!("<click:{action}:'{}'>", target.replace('\'', "\\'")));
            }
            if let Some(font)=&style.font{result.push_str(&format!("<font:{font}>"));}
            if let Some(value)=&style.insertion{result.push_str(&format!("<insert:'{}'>",value.replace('\'',"\\'")));}
            match &style.hover{
                Some(Hover::Text(hover))=>result.push_str(&format!("<hover:show_text:{}>",content::quote(&hover.serialize_mini()))),
                Some(Hover::Entity{kind,id,name})=>{
                    let name=name.as_ref().map(|n|format!(":{}",content::quote(&n.serialize_mini()))).unwrap_or_default();
                    result.push_str(&format!("<hover:show_entity:{}:{}{}>",content::quote(kind),calcite_java_core::uuid::uuid_to_string(*id),name));
                }
                Some(Hover::Item(item))=>result.push_str(&format!("<hover:show_item:{}:{}>",content::quote(&item.kind),item.amount)),
                None=>{}
            }
            if let Some(content) = &style.content {
                result.push_str(&content.mini());
            } else {
                result.push_str(&text.replace('\\', "\\\\").replace('<', "\\<"));
            }
            if result.len() > LIMIT { return String::new(); }
        }
        result
    }

    pub(crate) fn serialize_legacy(&self, prefix: char, hex: bool, repeated: bool) -> String {
        self.legacy_string(prefix,'#',hex,repeated)
    }
    pub(crate) fn legacy_string(&self,prefix:char,marker:char,hex:bool,repeated:bool)->String{
        let mut result = String::new();
        for (text, style) in self.parts() {
            if !result.is_empty() && style.color.is_none() { result.extend([prefix, 'r']); }
            if let Some(code) = style.color.as_deref().and_then(color_code) { result.extend([prefix, code]); }
            else if hex && let Some(color) = style.color.as_ref().and_then(|v| v.strip_prefix('#')) {
                if repeated {
                    result.push_str(&legacy_hex(color,prefix));
                } else { result.extend([prefix, marker]); result.push_str(color); }
            }
            for name in style.decorations() {
                if let Some(code) = color_code(name) { result.extend([prefix, code]); }
            }
            result.push_str(text);
        }
        result
    }


}

pub fn message_tag(text: &Message) -> Tag {
    if text.is_plain() { return Tag::String(text.text().to_owned()); }
    let mut output = Text::empty();
    for (content, style) in text.parts() {
        let mut part = style.content.as_ref().map_or_else(|| Text::literal(content),|value|value.text());
        if let Some(color) = &style.color { part = part.color(color); }
        for key in DECORATIONS {
            if let Some(state) = style.decoration(key) { part = part.with(key, Tag::Byte(i8::from(state))); }
        }
        if let Some((action, value)) = &style.click {
            part = match action.as_str() {
                "open_url" => part.open_url(value),
                "copy_to_clipboard" => part.copy_to_clipboard(value),
                "suggest_command" => part.suggest_command(value),
                "run_command" => part.with("click_event", compound(vec![
                    ("action", Tag::String(action.clone())),
                    ("command", Tag::String(value.clone())),
                ])),
                _ => part,
            };
        }
        if let Some(value)=style.shadow_color{part=part.with("shadow_color",Tag::Int(value));}
        if let Some(value)=&style.insertion{part=part.with("insertion",Tag::String(value.clone()));}
        if let Some(font)=&style.font{part=part.with("font",Tag::String(font.clone()));}
        match &style.hover{
            Some(Hover::Text(text))=>part=part.hover_text(message_tag(text)),
            Some(Hover::Entity{kind,id,name})=>{
                let mut fields=vec![("action",Tag::String("show_entity".into())),("id",Tag::String(kind.clone())),("uuid",Tag::from_uuid(*id))];
                if let Some(name)=name{fields.push(("name",message_tag(name)));}
                part=part.hover_event(compound(fields));
            }
            Some(Hover::Item(item))=>{
                if let Ok(mut data)=item.to_nbt(){
                    data.insert("action".into(),Tag::String("show_item".into()));
                    part=part.hover_event(Tag::Compound(data.into_java_order()));
                }
            }
            None=>{}
        }
        output = output.append(part.into_tag());
    }
    output.into_tag()
}
