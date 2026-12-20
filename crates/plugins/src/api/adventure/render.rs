use super::{Execution,Result,Value,Data,Message,Content,Fault,DECORATION,NAMED_COLOR,COLOR};
use crate::message::{COLORS,DECORATIONS,color_code,rgb};

pub(in crate::api) const FORMAT:&str="net/kyori/adventure/text/serializer/legacy/CharacterAndFormat";
pub(super) const BUILDER:&str="net/kyori/adventure/text/flattener/ComponentFlattener$Builder";
pub(super) const RENDERER:&str="net/kyori/adventure/text/renderer/TranslatableComponentRenderer";
pub(in crate::api) const PAPER_FLATTENER:&str="paper";

pub(super) fn vanilla_translation(part:&Message)->Option<String>{
    matches!(part.root_content(),Some(Content::Language{..})).then(||calcite_protocol::plain_text(&crate::message_tag(part)))
}

pub(super) fn hsv([r,g,b]:[i32;3])->[f32;3]{
    let [r,g,b]=[r,g,b].map(|x|x as f32/255.0);
    let max=r.max(g).max(b);
    let delta=max-r.min(g).min(b);
    let h=if delta==0.0{0.0}else if r==max{(g-b)/delta}else if g==max{2.0+(b-r)/delta}else{4.0+(r-g)/delta};
    [(h/6.0).rem_euclid(1.0),if max==0.0{0.0}else{delta/max},max]
}

pub(super) fn channels(rgb:u32)->[i32;3]{
    [16,8,0].map(|n|((rgb>>n)&255) as i32)
}

fn distance(a:u32,b:u32)->f32{
    let [h,s,v]=hsv(channels(a));
    let [other,s2,v2]=hsv(channels(b));
    let hue=(h-other).abs();
    (3.0*hue.min(1.0-hue)).powi(2)+(s-s2).powi(2)+(v-v2).powi(2)
}

impl Execution<'_>{
    pub(super) fn nearest_color(&mut self,candidates:Vec<Value>,color:Value)->Result<Value>{
        let target=self.text_rgb(color)?;
        let mut best=(f32::INFINITY,Value::Null);
        for candidate in candidates{
            let d=distance(target,self.text_rgb(candidate)?);
            if d<best.0{best=(d,candidate);}
        }
        Ok(best.1)
    }

    pub(super) fn nearest_named_color(&mut self,color:Value)->Result<Value>{
        if color==Value::Null{return Err(Fault::null());}
        if self.vm.heap.class(color)?==NAMED_COLOR{return Ok(color);}
        let named=COLORS.iter().map(|name|self.named(NAMED_COLOR,name)).collect::<Result<_>>()?;
        self.nearest_color(named,color)
    }

    pub(super) fn legacy_pair(&mut self,code:Value,format:Value)->Result<Value>{
        let pair=self.new_object(FORMAT)?;
        self.put(pair,"character",code)?;
        self.put(pair,"format",format)?;
        Ok(pair)
    }

    pub(in crate::api) fn standard_format(&mut self,name:&str)->Result<Value>{
        let lower=name.to_ascii_lowercase();
        let code=color_code(&lower).ok_or_else(||Fault::new("java/lang/NoSuchFieldError",name))?;
        let value=self.named(FORMAT,&lower)?;
        if self.field(value,"format")==Value::Null{
            let format=if COLORS.contains(&lower.as_str()){self.named(NAMED_COLOR,&lower)?}
                else if lower=="reset"{self.named("net/kyori/adventure/text/serializer/legacy/Reset","RESET")?}
                else{self.enum_value(DECORATION,&lower.to_ascii_uppercase())?};
            self.put(value,"character",Value::Int(code as i32))?;
            self.put(value,"format",format)?;
        }
        Ok(value)
    }

    pub(super) fn default_formats(&mut self)->Result<Value>{
        let mut pairs=Vec::new();
        for name in COLORS.into_iter().chain(DECORATIONS).chain(["reset"]){
            pairs.push(self.standard_format(name)?);
        }
        self.list(pairs)
    }

    pub(super) fn custom_legacy(&mut self,formats:Value,message:&Message,prefix:char)->Result<String>{
        let mut colors=Vec::new();
        let mut decorations=Vec::new();
        let mut reset=None;
        for pair in self.iterable_items(formats)?{
            let format=self.field(pair,"format");
            let code=char::from_u32(self.field(pair,"character").int()? as u32).ok_or_else(||Fault::invalid("invalid format character"))?;
            match self.vm.heap.class(format)?{
                COLOR|NAMED_COLOR=>colors.push((self.text_rgb(format)?,code)),
                DECORATION=>decorations.push((self.text(format)?.to_ascii_lowercase(),code)),
                _=>reset=Some(code),
            }
        }
        let mut output=String::new();
        for (text,style) in message.parts(){
            let color=style.color.as_deref().and_then(rgb).and_then(|target|colors.iter()
                .min_by(|a,b|distance(a.0,target).total_cmp(&distance(b.0,target))).map(|entry|entry.1));
            if let Some(code)=color.or_else(||reset.filter(|_|!output.is_empty())){output.extend([prefix,code]);}
            for (name,code) in &decorations{
                if style.decoration(name)==Some(true){output.extend([prefix,*code]);}
            }
            output.push_str(text);
        }
        Ok(output)
    }

    pub(super) fn flatten_message(&mut self,flattener:Value,message:&Message,depth:i32)->Result<Message>{
        let limit=self.field(flattener,"nestingLimit").int().unwrap_or(32);
        if depth>limit.min(64){return Err(Fault::invalid("component nesting limit exceeded"));}
        let mut output=Message::default();
        for (text,style) in message.parts(){
            let mut part=Message::default();
            part.push(text,style);
            let vanilla=(self.text(flattener).ok()==Some(PAPER_FLATTENER)).then(||vanilla_translation(&part)).flatten();
            let component=self.component(part)?;
            let class=self.vm.heap.class(component)?;
            let mapper=self.field(flattener,class);
            if mapper!=Value::Null{
                let sink=self.allocate("java/util/function/Consumer",Data::Values(Vec::new()))?;
                self.put(sink,"streamSink",true.into())?;
                self.virtual_call(mapper,"accept","(Ljava/lang/Object;Ljava/lang/Object;)V",&[component,sink])?;
                for child in self.vm.heap.values(sink)?.to_vec(){
                    let child=self.message(child)?;
                    output.append(&self.flatten_message(flattener,&child,depth+1)?,style);
                }
            }else if let Some(vanilla)=vanilla{output.push(&vanilla,style);}
            else if class==super::TEXT||self.text(flattener).ok()!=Some("textOnly"){output.push(text,style);}
        }
        Ok(output)
    }

    pub(super) fn visit_flattened(&mut self,flattener:Value,component:Value,listener:Value)->Result<Value>{
        let message=self.message(component)?;
        for (text,style) in self.flatten_message(flattener,&message,0)?.parts(){
            let style=self.style_value(style.clone(),false)?;
            let text=self.string(text)?;
            let desc="(Lnet/kyori/adventure/text/format/Style;)V";
            self.override_call(listener,"pushStyle",desc,&[style])?;
            self.virtual_call(listener,"component","(Ljava/lang/String;)V",&[text])?;
            self.override_call(listener,"popStyle",desc,&[style])?;
        }
        Ok(Value::Null)
    }

    pub(super) fn render_translation(&mut self,renderer:Value,message:&Message,context:Value)->Result<Message>{
        let mut output=Message::default();
        for (text,style) in message.parts(){
            let mut part=Message::default();
            part.push(text,style);
            let Some(Content::Language{key,fallback,arguments})=part.root_content()else{output.push(text,style);continue;};
            let key=self.string(key)?;
            let fallback=match fallback{Some(value)=>self.string(value)?,None=>Value::Null};
            let format=match self.override_call(renderer,"translate","(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)Ljava/text/MessageFormat;",&[key,fallback,context])?{
                Some(format)=>format,
                None=>self.virtual_call(renderer,"translate","(Ljava/lang/String;Ljava/lang/Object;)Ljava/text/MessageFormat;",&[key,context])?,
            };
            if format==Value::Null{output.push(text,style);continue;}
            let mut rendered=Vec::new();
            let mut values=Vec::new();
            for item in arguments{
                let value=self.render_translation(renderer,item,context)?;
                values.push(self.string(value.text())?);
                rendered.push(value);
            }
            let args=self.allocate("[Ljava/lang/Object;",Data::Values(values))?;
            let iter=self.virtual_call(format,"formatToCharacterIterator","(Ljava/lang/Object;)Ljava/text/AttributedCharacterIterator;",&[args])?;
            let units=self.text(self.field(iter,"text"))?.encode_utf16().collect::<Vec<_>>();
            let base=part.appearance();
            let mut cursor=0;
            for run in self.vm.heap.values(iter)?.chunks_exact(3){
                let start=run[0].int()? as usize;
                let end=run[1].int()? as usize;
                let argument=rendered.get(run[2].int()? as usize).ok_or_else(||Fault::invalid("invalid message argument index"))?;
                if start<cursor||start>end||end>units.len(){return Err(Fault::invalid("invalid attributed text range"));}
                if start>cursor{output.push(&String::from_utf16_lossy(&units[cursor..start]),&base);}
                output.append(argument,&base);
                cursor=end;
            }
            if cursor<units.len(){output.push(&String::from_utf16_lossy(&units[cursor..]),&base);}
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn hue_distance_wraps_around_red(){
        assert_eq!(hsv(channels(0)),[0.0,0.0,0.0]);
        assert_eq!(hsv(channels(0xffffff)),[0.0,0.0,1.0]);
        assert_eq!(hsv(channels(0x00ffff)),[0.5,1.0,1.0]);
        assert!(distance(0xff0001,0xff0100)<distance(0xff0001,0x00ffff));
    }
}
