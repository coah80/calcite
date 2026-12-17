use calcite_nbt::{Compound, Tag, text::{Text, compound}};

use super::{Message, Style, message_tag};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    Keybind(String),
    Head { profile:String, outer_layer:bool },
    Sprite { atlas:String, sprite:String },
    Language { key: String, fallback: Option<String>, arguments: Vec<Message> },
    Selector { pattern: String, separator: Option<Message> },
    Score { name: String, objective: String },
    Nbt { source: &'static str, id: String, path: String, separator: Option<Message>, interpret: bool, plain: bool },
}

pub(super) fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn separated(text: Text, separator: &Option<Message>) -> Text {
    if let Some(value) = separator { text.with("separator", message_tag(value)) } else { text }
}

impl super::Style {
    pub(crate) fn arguments(&self)->&[Message]{
        if let Some(Content::Language{arguments,..})=self.content.as_deref(){arguments}else{&[]}
    }
}

impl Content {
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>() + match self {
            Self::Head{profile,..}=>profile.len(),
            Self::Sprite{atlas,sprite}=>atlas.len()+sprite.len(),
            Self::Keybind(key) => key.len(),
            Self::Language { key, fallback, arguments } => key.len() + fallback.as_ref().map_or(0, String::len)
                + arguments.capacity() * size_of::<Message>() + arguments.iter().map(Message::size).sum::<usize>(),
            Self::Score { name, objective } => name.len() + objective.len(),
            Self::Selector { pattern, separator } => pattern.len() + separator.as_ref().map_or(0, Message::size),
            Self::Nbt { id, path, separator, .. } => id.len() + path.len() + separator.as_ref().map_or(0, Message::size),
        }
    }

    pub(super) fn depth(&self) -> usize {
        1 + match self {
            Self::Language { arguments, .. } => arguments.iter().map(Message::depth).max().unwrap_or(0),
            Self::Selector { separator, .. } | Self::Nbt { separator, .. } => separator.as_ref().map_or(0, Message::depth),
            _ => 0,
        }
    }

    fn plain(&self) -> &str {
        match self {
            Self::Head{..}|Self::Sprite{..}=>"",
            Self::Keybind(key) => key,
            Self::Language { key, fallback, .. } => fallback.as_deref().unwrap_or(key),
            Self::Score { name, .. } => name,
            Self::Selector { pattern, .. } => pattern,
            Self::Nbt { path, .. } => path,
        }
    }

    pub(super) fn text(&self) -> Text {
        match self {
            Self::Head{profile,outer_layer}=>{
                let value=if let Some(uuid)=calcite_java_core::uuid::uuid_from_string(profile){
                    compound(vec![("id",Tag::from_uuid(uuid))])
                }else if profile.contains(':')||profile.contains('/')||profile.len()>16{
                    compound(vec![("texture",Tag::String(profile.clone()))])
                }else{Tag::String(profile.clone())};
                let text=Text::content("player",value);
                if *outer_layer{text}else{text.with("hat",Tag::Byte(0))}
            }
            Self::Sprite{atlas,sprite}=>{
                let text=Text::content("sprite",Tag::String(sprite.clone()));
                if atlas=="minecraft:blocks"{text}else{text.with("atlas",Tag::String(atlas.clone()))}
            }
            Self::Keybind(key) => Text::content("keybind", Tag::String(key.clone())),
            Self::Language { key, fallback, arguments } => {
                let text = Text::translatable(key, arguments.iter().map(message_tag).collect());
                if let Some(fallback) = fallback { text.with("fallback", Tag::String(fallback.clone())) } else { text }
            }
            Self::Score { name, objective } => Text::content("score", compound(vec![
                ("name", Tag::String(name.clone())), ("objective", Tag::String(objective.clone())),
            ])),
            Self::Selector { pattern, separator } => separated(Text::content("selector", Tag::String(pattern.clone())), separator),
            Self::Nbt { source, id, path, separator, interpret, plain } => {
                let mut text = Text::content("nbt", Tag::String(path.clone())).with(source, Tag::String(id.clone()));
                if *interpret { text = text.with("interpret", Tag::Byte(1)); }
                if *plain { text = text.with("plain", Tag::Byte(1)); }
                separated(text, separator)
            }
        }
    }

    pub(super) fn from_tag(fields: &Compound, depth: usize) -> Option<Self> {
        let nested = |tag| Message::from_tag_at(tag, depth + 1);
        if let Some(sprite)=fields.string("sprite"){
            let atlas=fields.string("atlas").unwrap_or("minecraft:blocks");
            return Some(Self::Sprite{atlas:atlas.into(),sprite:sprite.into()});
        }
        let profile=fields.string("player").map(str::to_owned).or_else(||{
            let player=fields.compound("player")?;
            if let Some(value)=player.string("texture").or_else(||player.string("name")){return Some(value.to_owned());}
            let parts=player.int_array("id")?;
            if parts.len()!=4{return None;}
            let id=parts.iter().fold(0u128,|id,p|(id<<32)|u128::from(*p as u32));
            Some(calcite_java_core::uuid::uuid_to_string(id))
        });
        if let Some(profile)=profile{return Some(Self::Head{profile,outer_layer:fields.boolean("hat").unwrap_or(true)});}
        if let Some(key) = fields.string("keybind") { return Some(Self::Keybind(key.into())); }
        if let Some(key) = fields.string("translate") {
            let mut arguments = Vec::new();
            let mut bytes = 0;
            for tag in fields.list("with").unwrap_or_default().iter().take(1024) {
                let argument = match tag {
                    Tag::Int(value) => Message::literal(&value.to_string()),
                    Tag::Long(value) => Message::literal(&value.to_string()),
                    _ => nested(tag),
                };
                bytes += argument.size();
                if bytes > super::LIMIT { break; }
                arguments.push(argument);
            }
            return Some(Self::Language {
                key: key.into(), fallback: fields.string("fallback").map(str::to_owned), arguments,
            });
        }
        if let Some(score) = fields.compound("score") {
            return Some(Self::Score { name: score.string("name")?.into(), objective: score.string("objective")?.into() });
        }
        let separator = || fields.get("separator").map(nested);
        if let Some(pattern) = fields.string("selector") {
            return Some(Self::Selector { pattern: pattern.into(), separator: separator() });
        }
        let path = fields.string("nbt")?;
        let source = ["block", "entity", "storage"].into_iter().find(|key| fields.string(key).is_some())?;
        Some(Self::Nbt {
            source, id: fields.string(source)?.into(), path: path.into(), separator: separator(),
            interpret: fields.boolean("interpret").unwrap_or(false), plain: fields.boolean("plain").unwrap_or(false),
        })
    }

    pub(super) fn mini(&self) -> String {
        let split = |sep: &Option<Message>| sep.as_ref().map_or(String::new(), |value| format!(":{}", quote(&value.serialize_mini())));
        match self {
            Self::Head{profile,outer_layer}=>format!("<head:{}{}>",quote(profile),if *outer_layer{""}else{":false"}),
            Self::Sprite{atlas,sprite}=>format!("<sprite:{}:{}>",quote(atlas),quote(sprite)),
            Self::Keybind(key) => format!("<key:{}>", quote(key)),
            Self::Language { key, fallback, arguments } => {
                let mut tag = if let Some(fallback) = fallback { format!("<lang_or:{}:{}", quote(key), quote(fallback)) }
                    else { format!("<lang:{}", quote(key)) };
                for argument in arguments {
                    tag.push(':');
                    tag.push_str(&quote(&argument.serialize_mini()));
                }
                tag.push('>');
                tag
            }
            Self::Selector { pattern, separator } => format!("<selector:{}{}>", quote(pattern), split(separator)),
            Self::Score { name, objective } => format!("<score:{}:{}>", quote(name), quote(objective)),
            Self::Nbt { source, id, path, separator, interpret, .. } => format!(
                "<nbt:{source}:{}:{}{}{}>", quote(id), quote(path), split(separator), if *interpret { ":interpret" } else { "" }
            ),
        }
    }
}

impl Message {
    pub(crate) fn root_content(&self)->Option<&Content>{
        self.parts.first()?.1.content.as_deref()
    }

    pub(crate) fn with_root(&self,content:Content)->Self{
        self.replace_root(|result,style|result.push_content(content,style))
    }

    pub(crate) fn with_text_root(&self,text:&str)->Self{
        self.replace_root(|result,style|{
            if text.is_empty(){*result=Self::style_only(style.clone());}else{result.push(text,style);}
        })
    }

    fn replace_root(&self,write:impl FnOnce(&mut Self,&Style))->Self{
        let mut result=Self::default();
        let mut parts=self.parts();
        let mut style=parts.next().map(|(_,style)|style.clone()).unwrap_or_default();
        style.content=None;
        write(&mut result,&style);
        for (text,style) in parts{result.push(text,style);}
        result
    }

    pub(crate) fn content(content: Content) -> Self {
        let mut result = Self::default();
        result.push_content(content, &Style::default());
        result
    }

    pub(super) fn push_content(&mut self, content: Content, parent: &Style) {
        if content.depth() > 32 { return; }
        let plain = content.plain().to_owned();
        let mut style = parent.clone();
        style.content = Some(std::sync::Arc::new(content));
        self.push(&plain, &style);
    }

    pub(crate) fn depth(&self) -> usize {
        self.parts.iter().map(|(_, style)| {
            let content = style.content.as_ref().map_or(0, |c| c.depth());
            let hover = style.hover.as_ref().map_or(0, |h| 1 + h.depth());
            content.max(hover)
        }).max().unwrap_or(0)
    }
}
