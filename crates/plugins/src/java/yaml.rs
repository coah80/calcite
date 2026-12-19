use serde_json::Value as Json;
use crate::vm::{Execution,Fault,Member,Result,Value};
use super::arg;

const BASE:&str="org/yaml/snakeyaml/";

pub(super) fn native(class:&str)->bool{
    class.strip_prefix(BASE).is_some_and(|kind|matches!(kind,
        "Yaml"|"reader/UnicodeReader"|"DumperOptions$LineBreak"|"DumperOptions"|"LoaderOptions"|"DumperOptions$FlowStyle"|"DumperOptions$ScalarStyle"
        |"representer/Representer"|"representer/BaseRepresenter"|"representer/SafeRepresenter"
        |"constructor/Construct"|"constructor/SafeConstructor"|"constructor/BaseConstructor"|"constructor/Constructor"
        |"inspector/TagInspector"|"resolver/Resolver"|"nodes/Tag"|"error/YAMLException"))
}

pub(crate) fn parse_yaml(bytes:&[u8])->std::result::Result<Json,String>{
    let text=std::str::from_utf8(bytes).map_err(|e|e.to_string())?.trim_start_matches('\u{feff}');
    if text.trim().is_empty(){Ok(Json::Null)}
    else{
        let mut source=std::borrow::Cow::Borrowed(text);
        let mut repairs=0;
        loop{
            let options=serde_saphyr::options!{duplicate_keys:serde_saphyr::DuplicateKeyPolicy::LastWins};
            let error=match serde_saphyr::from_str_with_options(&source,options){
                Ok(value)=>return Ok(value),
                Err(error)=>error,
            };
            let message=error.to_string();
            if repairs>=16||!message.contains("comments must be separated from other tokens by whitespace"){return Err(message);}
            let Some(location)=error.location()else{return Err(message)};
            let offset=source.split_inclusive('\n').take(location.line().saturating_sub(1) as usize).map(str::len).sum::<usize>();
            let Some((column,'#'))=source[offset..].char_indices().nth(location.column().saturating_sub(1) as usize)else{return Err(message)};
            let index=offset+column;
            if !source[..index].ends_with(['\'','"']){return Err(message);}
            source.to_mut().insert(index,' ');
            repairs+=1;
        }
    }
}

impl Execution<'_>{
    pub(crate) fn yaml_document(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if !m.class.ends_with("/snakeyaml/Yaml"){return Ok(None);}
        let prefix=m.class.trim_end_matches("Yaml");
        let component=if m.name.starts_with("load"){"constructor"}else{"representer"};
        let handler=self.field(this,&format!("{}.{component}",m.class));
        if handler!=Value::Null&&!self.vm.heap.class(handler)?.starts_with(prefix){return Ok(None);}
        let first=||arg(args,0);
        let error=|msg:String|Fault::new(&m.class.replace("/snakeyaml/Yaml","/snakeyaml/error/YAMLException"),msg);
        let result=match m.name{
            "load"|"loadAs"|"loadAll"=>{
                if m.name=="loadAs" && !matches!(self.text(arg(args,1)?)?,
                    "java/lang/Object"|"java/util/Map"|"java/util/List"|"java/util/LinkedHashMap"|"java/util/HashMap"|"java/lang/String"){
                    return Ok(None);
                }
                let input=first()?;
                let bytes=if self.vm.heap.class(input)?=="java/lang/String"{self.bytes(input)?.to_vec()}
                    else{self.remaining_bytes(input)?};
                self.charge(bytes.len())?;
                if m.name=="loadAll"{
                    let source=std::str::from_utf8(&bytes).map_err(|e|error(e.to_string()))?;
                    let docs:Vec<Json>=serde_saphyr::from_str_multiple(source).map_err(|e|error(e.to_string()))?;
                    let values=docs.into_iter().map(|item|self.decode_data(item,"java/util/LinkedHashMap")).collect::<Result<_>>()?;
                    self.list(values)?
                }else{
                    let json=parse_yaml(&bytes).map_err(error)?;
                    self.decode_data(json,"java/util/LinkedHashMap")?
                }
            }
            "dump"|"dumpAsMap"=>{
                let data=self.encode_data(first()?)?;
                let options=self.field(this,"DumperOptions");
                let mut settings=serde_saphyr::SerializerOptions::default();
                settings.prefer_block_scalars=false;
                if let Value::Int(indent)=self.field(options,"Indent"){settings.indent_step=indent.clamp(1,10) as usize;}
                let mut text=serde_saphyr::to_string_with_options(&data,settings).map_err(|e|error(e.to_string()))?;
                if !text.ends_with('\n'){text.push('\n');}
                self.charge(text.len())?;
                if let Some(&writer)=args.get(1){
                    self.stream_write(writer,text.as_bytes())?;
                    Value::Null
                }else{self.string(text)?}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(super) fn yaml_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if m.class.ends_with("/reader/UnicodeReader"){
            if m.name=="<init>"{
                let bytes=self.remaining_bytes(first()?)?;
                let (charset,data)=match bytes.as_slice(){
                    [0xef,0xbb,0xbf,rest @ ..]=>("UTF-8",rest),
                    [0xff,0xfe,rest @ ..]=>("UTF-16LE",rest),
                    [0xfe,0xff,rest @ ..]=>("UTF-16BE",rest),
                    data=>("UTF-8",data),
                };
                let text=super::charset::decode(data,charset)?;
                let encoding=self.string(charset)?;
                self.put(this,"encoding",encoding)?;
                self.vm.heap.reserve(text.len())?;
                self.object_mut(this)?.data=crate::vm::Data::Bytes(text.into_bytes());
                return Ok(Some(Null));
            }
            if m.name=="getEncoding"{return Ok(Some(self.field(this,"encoding")));}
            return self.io(Member::new("java/io/Reader",m.name,m.descriptor),this,args);
        }
        let value=match m.name{
            "<init>" if m.class.ends_with("/nodes/Tag")=>{
                let tag=self.text(first()?)?.to_owned();
                self.object_mut(this)?.data=crate::vm::Data::Text(tag);
                Null
            }
            "<init>"=>{
                for &arg in args{
                    if let Ok(class)=self.vm.heap.class(arg)&&let Some(key)=class.strip_prefix(BASE){
                        let key=key.to_owned();
                        self.put(this,&key,arg)?;
                    }
                }
                Null
            }
            "getIndent" if self.field(this,"Indent")==Null=>Value::Int(2),
            "getPlatformLineBreak" if m.class.ends_with("$LineBreak")=>self.named(m.class,if cfg!(windows){"WIN"}else{"UNIX"})?,
            "getString" if m.class.ends_with("$LineBreak")=>self.string(match self.text(this)?{"WIN"=>"\r\n","MAC"=>"\r",_=>"\n"})?,
            "getDefaultFlowStyle" if self.field(this,"DefaultFlowStyle")==Null=>self.named("org/yaml/snakeyaml/DumperOptions$FlowStyle","AUTO")?,
            name if name.starts_with("set")&&args.len()==1=>{
                self.put(this,&name[3..],first()?)?;
                Null
            }
            name if name.starts_with("get")||name.starts_with("is")=>{
                let property=name.strip_prefix("get").unwrap_or(&name[2..]);
                self.object(this)?.get(property).unwrap_or_else(||Value::zero(m.result()))
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
