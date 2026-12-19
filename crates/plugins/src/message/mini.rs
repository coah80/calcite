use std::collections::HashMap;
use std::sync::Arc;

use super::gradient::Gradient;
use super::{Content, LIMIT, Message, MiniTag, Style, TagGroup, color_name};

struct Parser<'a> {
    placeholders: &'a HashMap<String, MiniTag>,
    groups: i32,
    strict: bool,
}

struct Token<'a> {
    raw: &'a str,
    rest: &'a str,
    name: String,
    arguments: Vec<String>,
    closed: bool,
}

fn tokenize(input: &str) -> Option<Token<'_>> {
    let mut quote = None;
    let mut escaped = false;
    let mut value = String::new();
    let mut arguments = Vec::new();
    for (i, ch) in input.char_indices() {
        if escaped { escaped = false; value.push(ch); continue; }
        if ch == '\\' { escaped = true; continue; }
        if let Some(delimiter) = quote {
            if ch == delimiter { quote = None; } else { value.push(ch); }
        } else {
            match ch {
                '"' | '\'' => quote = Some(ch),
                '<' => return None,
                ':' => {
                    if arguments.len() >= 1024 { return None; }
                    arguments.push(std::mem::take(&mut value));
                }
                '>' => {
                    let raw = &input[..i];
                    let closed = raw.ends_with('/') && value.ends_with('/');
                    if closed { value.pop(); }
                    arguments.push(value);
                    let name = arguments.remove(0).to_ascii_lowercase();
                    return Some(Token { raw, rest: &input[i+1..], name, arguments, closed });
                }
                _ => value.push(ch),
            }
        }
    }
    None
}

fn canonical(name: &str) -> &str {
    match name {
        "b" => "bold",
        "i" | "em" => "italic",
        "u" | "underline" => "underlined",
        "st" => "strikethrough",
        "obf" => "obfuscated",
        "c" | "colour" => "color",
        name => name,
    }
}

impl Parser<'_> {
    fn supports(&self, group: TagGroup) -> bool { self.groups & group as i32 != 0 }

    fn content(&self, name: &str, args: &[String], depth: usize) -> Result<Option<Content>, String> {
        let nested = |input: &String| self.parse(input, depth+1);
        let value = match (name, args) {
            ("head",[profile,rest @ ..]) if rest.len()<=1&&self.supports(TagGroup::Head)=>{
                let outer_layer=match rest.first().map(String::as_str){
                    Some("false"|"off")=>false,None|Some("true"|"on")=>true,_=>return Ok(None)
                };
                if profile.is_empty()||profile.len()>256{return Ok(None);}
                let profile=if calcite_java_core::uuid::uuid_from_string(profile).is_some()||profile.len()<=16&&profile.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'_'){
                    profile.clone()
                }else if let Some(path)=calcite_data::identifier::parse(profile){path}else{return Ok(None)};
                Content::Head{profile,outer_layer}
            }
            ("sprite",[first,..]) if args.len()<=2&&self.supports(TagGroup::Sprite)=>{
                let (atlas,sprite)=if let Some(sprite)=args.get(1){(first.as_str(),sprite)}else{("minecraft:blocks",first)};
                let Some(atlas)=calcite_data::identifier::parse(atlas)else{return Ok(None)};
                let Some(sprite)=calcite_data::identifier::parse(sprite)else{return Ok(None)};
                Content::Sprite{atlas,sprite}
            }
            ("key" | "keybind", [key]) if self.supports(TagGroup::Keybind) => Content::Keybind(key.clone()),
            ("lang" | "tr" | "translate", [key, args @ ..]) if self.supports(TagGroup::Language) =>
                Content::Language { key: key.clone(), fallback: None, arguments: self.arguments(args,depth)? },
            ("lang_or" | "tr_or" | "translate_or", [key, fallback, args @ ..]) if self.supports(TagGroup::Fallback) =>
                Content::Language { key: key.clone(), fallback: Some(fallback.clone()), arguments: self.arguments(args,depth)? },
            ("selector" | "sel", [pattern, rest @ ..]) if rest.len()<=1 && self.supports(TagGroup::Selector) =>
                Content::Selector { pattern:pattern.clone(), separator:rest.first().map(nested).transpose()? },
            ("score", [name, objective]) if self.supports(TagGroup::Score) =>
                Content::Score { name:name.clone(), objective:objective.clone() },
            ("nbt", [source, id, path, rest @ ..]) if self.supports(TagGroup::Nbt) => {
                let source = match source.as_str() {
                    "entity" => "entity",
                    "storage" => "storage",
                    "block" => "block",
                    _ => return Ok(None),
                };
                let interpret = rest.last().is_some_and(|arg|arg=="interpret");
                let rest = &rest[..rest.len()-usize::from(interpret)];
                if rest.len()>1 { return Ok(None); }
                Content::Nbt { source, id:id.clone(), path:path.clone(), separator:rest.first().map(nested).transpose()?,
                    interpret, plain:false }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    fn arguments(&self, values: &[String], depth: usize) -> Result<Vec<Message>,String> {
        let mut result = Vec::new();
        let mut bytes = 0;
        for value in values {
            let argument = self.parse(value, depth+1)?;
            bytes += argument.size();
            if bytes > LIMIT { return Err("translation arguments exceed component limit".into()); }
            result.push(argument);
        }
        Ok(result)
    }

    fn parse(&self, input: &str, depth: usize) -> Result<Message,String> {
        if input.len() > LIMIT || depth > 24 { return Err("MiniMessage component limit exceeded".into()); }
        let mut result = Message::default();
        let mut stack: Vec<(String, Style)> = Vec::new();
        let mut style = Style::default();
        let mut gradients = Vec::new();
        let mut rest = input;
        let mut work = 0;
        while let Some(i) = rest.find(['<','\\']) {
            result.push(&rest[..i],&style);
            rest = &rest[i..];
            if let Some(escaped) = rest.strip_prefix('\\') {
                if escaped.starts_with(['<','\\']) {
                    result.push(&escaped[..1],&style);
                    rest=&escaped[1..];
                } else {
                    result.push("\\",&style);
                    rest=escaped;
                }
                continue;
            }
            let Some(token) = tokenize(&rest[1..]) else {
                work+=rest.len();
                if work>8*LIMIT { return Err("MiniMessage tag limit exceeded".into()); }
                result.push("<",&style);
                rest=&rest[1..];
                continue;
            };
            let literal = &rest[..token.raw.len()+2];
            rest=token.rest;
            let name = token.name.as_str();
            let args = token.arguments.as_slice();
            if let Some(close) = name.strip_prefix('/') {
                if let Some(index) = stack.iter().rposition(|(key,_)| key==canonical(close)) {
                    if self.strict && index+1!=stack.len(){return Err(format!("unclosed tags before </{close}>"));}
                    style = stack[index].1.clone();
                    stack.truncate(index);
                } else if self.strict{return Err(format!("unmatched </{close}>"));}
                else {result.push(literal,&style);}
                continue;
            }
            let key = canonical(name);
            if self.supports(TagGroup::Newline) && matches!(key,"newline"|"br") {
                result.push("\n",&style);
                continue;
            }
            let placeholder=self.placeholders.get(name);
            if self.supports(TagGroup::Reset) && key=="reset" || matches!(placeholder,Some(MiniTag::Reset)){
                if self.strict{return Err("reset tags are disallowed in strict mode".into());}
                style=Style::default();
                stack.clear();
                continue;
            }
            let mut next = style.clone();
            if let Some(value) = placeholder {
                match value {
                    MiniTag::Reset=>continue,
                    MiniTag::Insert(value) => { result.append(value,&style); continue; }
                    MiniTag::Style(tag) => { next=tag.clone(); next.inherit(&style); }
                }
            } else if let Some(content)=self.content(key,args,depth)? {
                result.push_content(content,&style);
                continue;
            } else if let Some(gradient) = Gradient::parse(key,args,self.groups) {
                if gradients.len()>=4096 {return Err("too many gradients".into());}
                next.color=None;
                next.gradient=Some(gradients.len());
                gradients.push(gradient);
            } else if self.supports(TagGroup::Shadow) && key=="!shadow" {
                next.shadow_color=Some(0);
            } else if self.supports(TagGroup::Shadow) && key=="shadow" && (1..=2).contains(&args.len())
                && let Some(rgb)=super::gradient::rgb(&args[0]) {
                let alpha=args.get(1).and_then(|a|a.parse::<f32>().ok()).unwrap_or(0.25).clamp(0.,1.);
                next.shadow_color=Some((((alpha*255.) as u32)<<24 | rgb) as i32);
            } else if self.supports(TagGroup::Color) && let Some(color) =
                color_name(if key=="color" { args.first().map_or("",String::as_str) } else { key }) {
                next.color = Some(color.into());
                next.gradient=None;
            } else if self.supports(TagGroup::Click) && key=="click" && let [action, values @ ..] = args && !values.is_empty() {
                next.click=Some((action.clone(),values.join(":")));
            } else if self.supports(TagGroup::Hover) && key=="hover" && let [action, value] = args && action=="show_text" {
                next.hover=Some(super::Hover::Text(Arc::new(self.parse(value, depth+1)?)));
            } else if self.supports(TagGroup::Hover)&&key=="hover"&&let [action,kind,id,tail @ ..]=args
                &&action=="show_entity"&&tail.len()<=1&&let Some(id)=calcite_java_core::uuid::uuid_from_string(id){
                let name=tail.first().map(|s|self.parse(s,depth+1).map(Arc::new)).transpose()?;
                next.hover=Some(super::Hover::Entity{kind:kind.clone(),id,name});
            } else if self.supports(TagGroup::Hover)&&key=="hover"&&let [action,item,tail @ ..]=args&&action=="show_item"&&tail.len()<=1 {
                let kind=crate::items::material_id(item);
                let amount=tail.first().map_or(Some(1),|s|s.parse::<i32>().ok()).filter(|n|(1..=99).contains(n));
                if let Some(amount)=amount{
                    next.hover=Some(super::Hover::Item(Arc::new(crate::Item{kind,amount,encoded:Vec::new()})));
                }
            } else if self.supports(TagGroup::Insertion) && key=="insert" && !args.is_empty() {
                next.insertion=Some(args.join(":"));
            } else if self.supports(TagGroup::Font) && key=="font" && !args.is_empty() {
                let font=args.join(":");
                next.font=Some(if font.contains(':'){font}else{format!("minecraft:{font}")});
            } else if !self.supports(TagGroup::Decoration) || !next.decorate(canonical(key.trim_start_matches('!')),
                !key.starts_with('!') && !args.first().is_some_and(|arg|arg=="false")) {
                result.push(literal,&style);
                continue;
            }
            if !token.closed {
                if stack.len()>=64 {return Err("too many nested tags".into());}
                stack.push((key.to_owned(),style));
                style=next;
            }
        }
        if self.strict && let Some((tag,_))=stack.last(){return Err(format!("unclosed tag <{tag}>"));}
        result.push(rest,&style);
        result.apply_gradients(gradients)
    }
}

impl Message {
    pub(crate) fn mini(input: &str, placeholders: &HashMap<String, MiniTag>, groups:i32, strict:bool) -> Result<Self,String> {
        Parser { placeholders, groups, strict }.parse(input,0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::message_tag;

    fn parse(input: &str) -> Message {
        Message::mini(input,&HashMap::new(),-1,false).unwrap()
    }

    #[test]
    fn nested_tags_preserve_component_arguments_and_clicks() {
        let message=parse(r#"<hover:show_text:'<green>Sam\'s tools'><click:run_command:'/home house'><lang_or:shop.buy:'Buy':'<yellow>3':'<key:key.jump>'></click></hover>"#);
        assert_eq!(message.text(),"Buy");
        let tag=message_tag(&message);
        let roundtrip=Message::from_tag(&tag);
        assert_eq!(roundtrip,message);
        assert_eq!(parse(&message.serialize_mini()),message);
        let (_,style)=message.parts().next().unwrap();
        let Some(crate::message::Hover::Text(hover))=&style.hover else{panic!()};
        assert_eq!(hover.text(),"Sam's tools");
        assert_eq!(hover.parts().next().unwrap().1.color.as_deref(),Some("green"));
        let Some(Content::Language{arguments,..})=style.content.as_deref() else {panic!()};
        assert_eq!(arguments[0].text(),"3");
        assert_eq!(arguments[1].text(),"key.jump");
    }

    #[test]
    fn entity_hover_preserves_name_and_uuid(){
        let message=parse("<hover:show_entity:'minecraft:player':00000000-0000-0000-0001-000000000001:'<green>Sam'>player</hover>");
        let (_,style)=message.parts().next().unwrap();
        let Some(crate::message::Hover::Entity{kind,id,name:Some(name)})=&style.hover else{panic!()};
        assert_eq!(kind,"minecraft:player");
        assert_eq!(*id,0x1000000000001);
        assert_eq!(name.text(),"Sam");
        assert_eq!(Message::from_tag(&message_tag(&message)),message);
        assert_eq!(parse(&message.serialize_mini()),message);
    }

    #[test]
    fn repeated_nonliteral_components_keep_separate_nodes() {
        let text=parse("<key:key.jump><key:key.jump><score:@s:wins><selector:'@a':', '><nbt:entity:'@s':Health:interpret/>");
        assert_eq!(text.parts().count(),5);
        assert_eq!(Message::from_tag(&message_tag(&text)),text);
        assert_eq!(parse(&text.serialize_mini()),text);
    }

    #[test]
    fn gradients_count_unicode_characters_and_respect_explicit_styles() {
        let text=parse("<gradient:#000000:white>A<bold>😀</bold><red>X</red>B</gradient>");
        let spans=text.parts().map(|(s,style)|(s,style.color.as_deref().unwrap(),style.decoration("bold"))).collect::<Vec<_>>();
        assert_eq!(spans,[("A","#000000",None),("😀","#808080",Some(true)),("X","red",None),("B","#ffffff",None)]);
        let text=parse("<transition:blue:red:0.5>hello</transition>");
        assert_eq!(text.parts().next().unwrap().1.color.as_deref(),Some("#aa55aa"));
        let text=parse("<rainbow>123456</rainbow>");
        assert_eq!(text.parts().count(),6);
    }

    #[test]
    fn restricted_resolvers_and_inheritance_keep_literal_values() {
        let mut placeholders=HashMap::new();
        placeholders.insert("prefix".into(),MiniTag::Insert(parse("<!italic>Hi")));
        let text=Message::mini(r"<italic><prefix></italic> \<x> <key:key.jump>",&placeholders,TagGroup::Decoration as i32,true).unwrap();
        assert_eq!(text.text(),"Hi <x> <key:key.jump>");
        assert_eq!(text.parts().next().unwrap().1.decoration("italic"),Some(false));
        assert_eq!(Message::from_tag(&message_tag(&text)),text);
        assert!(Message::mini("<red><i>x</red>",&placeholders,-1,true).is_err());
    }
}
