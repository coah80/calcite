use serde_json::Value as Json;
use crate::vm::{Execution,Fault,Member,Result,Value};
use super::arg;

pub(super) const COMMENT:&str="org/yaml/snakeyaml/comments/CommentType";
const BASE:&str="org/yaml/snakeyaml/";

pub(super) fn native(class:&str)->bool{
    class.strip_prefix(BASE).is_some_and(|kind|matches!(kind,
        "comments/CommentLine"|"comments/CommentType"|"external/biz/base64Coder/Base64Coder"|"representer/SafeRepresenter$RepresentMap"|"Yaml"|"nodes/Node"|"nodes/ScalarNode"|"nodes/MappingNode"|"nodes/SequenceNode"|"nodes/NodeTuple"|"constructor/SafeConstructor$ConstructYamlMap"|"reader/UnicodeReader"|"DumperOptions$LineBreak"|"DumperOptions"|"LoaderOptions"|"DumperOptions$FlowStyle"|"DumperOptions$ScalarStyle"
        |"representer/Representer"|"representer/BaseRepresenter"|"representer/SafeRepresenter"
        |"constructor/Construct"|"constructor/SafeConstructor"|"constructor/BaseConstructor"|"constructor/Constructor"
        |"inspector/TagInspector"|"resolver/Resolver"|"nodes/Tag"|"error/YAMLException"))
}

struct Document(Json);

impl<'de> serde::Deserialize<'de> for Document{
    fn deserialize<D:serde::Deserializer<'de>>(deserializer:D)->std::result::Result<Self,D::Error>{
        struct YamlValue;
        impl<'de> serde::de::Visitor<'de> for YamlValue{
            type Value=Document;
            fn expecting(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("a YAML value")}
            fn visit_unit<E>(self)->std::result::Result<Document,E>{Ok(Document(Json::Null))}
            fn visit_bool<E>(self,v:bool)->std::result::Result<Document,E>{Ok(Document(v.into()))}
            fn visit_str<E>(self,v:&str)->std::result::Result<Document,E>{Ok(Document(v.into()))}
            fn visit_string<E>(self,v:String)->std::result::Result<Document,E>{Ok(Document(v.into()))}
            fn visit_i64<E>(self,v:i64)->std::result::Result<Document,E>{Ok(Document(v.into()))}
            fn visit_u64<E>(self,v:u64)->std::result::Result<Document,E>{Ok(Document(v.into()))}
            fn visit_i128<E>(self,v:i128)->std::result::Result<Document,E>{Ok(Document(v.to_string().into()))}
            fn visit_u128<E>(self,v:u128)->std::result::Result<Document,E>{Ok(Document(v.to_string().into()))}
            fn visit_f64<E>(self,v:f64)->std::result::Result<Document,E>{Ok(Document(v.into()))}
            fn visit_seq<A:serde::de::SeqAccess<'de>>(self,mut seq:A)->std::result::Result<Document,A::Error>{
                let mut values=Vec::new();
                while let Some(Document(value))=seq.next_element()?{values.push(value);}
                Ok(Document(Json::Array(values)))
            }
            fn visit_map<A:serde::de::MapAccess<'de>>(self,mut map:A)->std::result::Result<Document,A::Error>{
                let mut values=serde_json::Map::new();
                while let Some((key,Document(value)))=map.next_entry::<String,Document>()?{
                    let key=if key.eq_ignore_ascii_case("true")||key.eq_ignore_ascii_case("false"){key.to_ascii_lowercase()}else{key};
                    values.insert(key,value);
                }
                Ok(Document(Json::Object(values)))
            }
        }
        deserializer.deserialize_any(YamlValue)
    }
}

fn escape_unpaired_units(line:&str)->Option<String>{
    let code=|s:&str|s.strip_prefix("\\u").and_then(|s|s.get(..4)).and_then(|s|u16::from_str_radix(s,16).ok());
    let mut result=String::new();
    let mut rest=line;
    while let Some((head,tail))=rest.split_once('\\'){
        result.push_str(head);
        rest=&rest[head.len()..];
        if let Some(value @ 0xd800..=0xdfff)=code(rest){
            if value<0xdc00&&matches!(code(&rest[6..]),Some(0xdc00..=0xdfff)){
                result.push_str(&rest[..12]);
                rest=&rest[12..];
            }else{
                result.push('\\');
                result.push_str(&rest[..6]);
                rest=&rest[6..];
            }
        }else if let Some(next)=tail.strip_prefix('\\'){
            result.push_str("\\\\");
            rest=next;
        }else{
            result.push('\\');
            rest=tail;
        }
    }
    result.push_str(rest);
    (result!=line).then_some(result)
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
                Ok(Document(value))=>return Ok(value),
                Err(error)=>error,
            };
            let message=error.to_string();
            if repairs>=16{return Err(message);}
            let Some(location)=error.location()else{return Err(message)};
            let offset=source.split_inclusive('\n').take(location.line().saturating_sub(1) as usize).map(str::len).sum::<usize>();
            if message.contains("surrogate"){
                let line=source[offset..].split('\n').next().unwrap_or_default();
                let Some(repaired)=escape_unpaired_units(line)else{return Err(message)};
                let end=offset+line.len();
                source.to_mut().replace_range(offset..end,&repaired);
                repairs+=1;
                continue;
            }
            if !message.contains("comments must be separated from other tokens by whitespace"){return Err(message);}
            let Some((column,'#'))=source[offset..].char_indices().nth(location.column().saturating_sub(1) as usize)else{return Err(message)};
            let index=offset+column;
            if !source[..index].ends_with(['\'','"']){return Err(message);}
            source.to_mut().insert(index,' ');
            repairs+=1;
        }
    }
}

impl Execution<'_>{
    fn yaml_node(&mut self,data:Json,depth:usize)->Result<Value>{
        if depth>=64{return Err(Fault::invalid("YAML nesting exceeds 64"));}
        self.charge(1)?;
        let (kind,tag,value)=match data{
            Json::Object(map)=>{
                let mut entries=Vec::new();
                for (key,value) in map{
                    let pair=self.new_object("org/yaml/snakeyaml/nodes/NodeTuple")?;
                    let key=self.yaml_node(Json::String(key),depth+1)?;
                    let value=self.yaml_node(value,depth+1)?;
                    self.put(pair,"KeyNode",key)?;
                    self.put(pair,"ValueNode",value)?;
                    entries.push(pair);
                }
                ("MappingNode","MAP",self.list(entries)?)
            }
            Json::Array(seq)=>{
                let entries=seq.into_iter().map(|item|self.yaml_node(item,depth+1)).collect::<Result<_>>()?;
                ("SequenceNode","SEQ",self.list(entries)?)
            }
            Json::String(s)=>("ScalarNode","STR",self.string(s)?),
            scalar=>{
                let tag=match &scalar{Json::Null=>"NULL",Json::Bool(_)=>"BOOL",Json::Number(n) if n.is_f64()=>"FLOAT",_=>"INT"};
                ("ScalarNode",tag,self.string(scalar.to_string())?)
            }
        };
        let node=self.new_object(&format!("org/yaml/snakeyaml/nodes/{kind}"))?;
        let tag=self.named("org/yaml/snakeyaml/nodes/Tag",tag)?;
        self.put(node,"Tag",tag)?;
        self.put(node,"Value",value)?;
        Ok(node)
    }

    fn flatten_mapping(&mut self,node:Value,depth:usize,allow_duplicates:bool)->Result<Vec<Value>>{
        if depth>=64{return Err(Fault::invalid("YAML merge nesting exceeds 64"));}
        if !self.vm.heap.class(node)?.ends_with("/MappingNode"){
            return Err(Fault::new("org/yaml/snakeyaml/constructor/ConstructorException","expected mapping for merge"));
        }
        let pairs=self.vm.heap.values(self.field(node,"Value"))?.into_owned();
        self.charge(pairs.len())?;
        let mut entries=Vec::with_capacity(pairs.len());
        let mut keys=std::collections::HashMap::new();
        let mut add=|vm:&Self,tuple:Value,explicit:bool|->Result<()>{
            let key=vm.field(tuple,"KeyNode");
            let value=vm.field(key,"Value");
            if let Ok(name)=vm.text(value){
                let tag=vm.text(vm.field(key,"Tag")).unwrap_or_default();
                let (index,local)=keys.entry((tag.to_owned(),name.to_owned())).or_insert((entries.len(),false));
                if *index<entries.len(){
                    if !explicit{return Ok(());}
                    if *local&&!allow_duplicates{return Err(Fault::new("org/yaml/snakeyaml/constructor/DuplicateKeyException",name));}
                    entries[*index]=tuple;
                    *local=true;
                    return Ok(());
                }
                *local=explicit;
            }
            entries.push(tuple);
            Ok(())
        };
        for tuple in pairs{
            let key=self.field(tuple,"KeyNode");
            if matches!(self.text(self.field(key,"Tag")),Ok("MERGE"|"tag:yaml.org,2002:merge")){
                let source=self.field(tuple,"ValueNode");
                let maps=if self.vm.heap.class(source)?.ends_with("/SequenceNode"){
                    self.vm.heap.values(self.field(source,"Value"))?.into_owned()
                }else{vec![source]};
                for map in maps{
                    for inherited in self.flatten_mapping(map,depth+1,allow_duplicates)?{add(self,inherited,false)?;}
                }
            }else{add(self,tuple,true)?;}
        }
        Ok(entries)
    }

    fn yaml_value(&mut self,node:Value,depth:usize)->Result<Json>{
        if depth>=64{return Err(Fault::invalid("YAML nesting exceeds 64"));}
        self.charge(1)?;
        let value=self.field(node,"Value");
        let kind=self.vm.heap.class(node)?;
        if kind.ends_with("/MappingNode"){
            let mut map=serde_json::Map::new();
            for tuple in self.vm.heap.values(value)?.into_owned(){
                let key=self.field(tuple,"KeyNode");
                let key=self.text(self.field(key,"Value"))?.to_owned();
                map.insert(key,self.yaml_value(self.field(tuple,"ValueNode"),depth+1)?);
            }
            Ok(Json::Object(map))
        }else if kind.ends_with("/SequenceNode"){
            self.vm.heap.values(value)?.into_owned().into_iter().map(|item|self.yaml_value(item,depth+1))
                .collect::<Result<Vec<_>>>().map(Json::Array)
        }else{
            let tag=self.text(self.field(node,"Tag"))?.rsplit(':').next().unwrap_or_default();
            let text=self.text(value)?;
            match tag{
                "NULL"|"null"=>Ok(Json::Null),
                "BOOL"|"bool"|"INT"|"int"|"FLOAT"|"float"=>parse_yaml(text.as_bytes()).map_err(Fault::invalid),
                _=>Ok(Json::String(text.into())),
            }
        }
    }

    pub(crate) fn yaml_document(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if !m.class.ends_with("/snakeyaml/Yaml"){return Ok(None);}
        let prefix=m.class.trim_end_matches("Yaml");
        let component=if m.name.starts_with("load")||m.name=="compose"{"constructor"}else{"representer"};
        let handler=self.field(this,&format!("{}.{component}",m.class));
        if handler!=Value::Null&&!self.vm.heap.class(handler)?.starts_with(prefix){return Ok(None);}
        let first=||arg(args,0);
        let error=|msg:String|Fault::new(&m.class.replace("/snakeyaml/Yaml","/snakeyaml/error/YAMLException"),msg);
        let result=match m.name{
            "load"|"loadAs"|"loadAll"|"compose"=>{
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
                    let docs:Vec<Document>=serde_saphyr::from_str_multiple(source).map_err(|e|error(e.to_string()))?;
                    let values=docs.into_iter().map(|Document(item)|self.decode_data(item,"java/util/LinkedHashMap")).collect::<Result<_>>()?;
                    self.list(values)?
                }else{
                    let json=parse_yaml(&bytes).map_err(error)?;
                    if m.name=="compose"{
                        if bytes.iter().all(u8::is_ascii_whitespace){Value::Null}else{self.yaml_node(json,0)?}
                    }else{self.decode_data(json,"java/util/LinkedHashMap")?}
                }
            }
            "serialize"|"dump"|"dumpAsMap" if m.name!="serialize"||args.len()==2&&m.class.starts_with(BASE)=>{
                let data=if m.name=="serialize"{self.yaml_value(first()?,0)?}else{self.encode_data(first()?)?};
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
        if m.class.ends_with("/Base64Coder"){
            use calcite_java_core::base64;
            let result=match m.name{
                "encode"|"encodeLines"=>{
                    let encoded=base64::encode(self.bytes(first()?)?);
                    self.charge(encoded.len())?;
                    if m.name=="encodeLines"{
                        let mut text=String::new();
                        for line in encoded.as_bytes().chunks(76){text.push_str(std::str::from_utf8(line).unwrap_or_default());text.push('\n');}
                        self.string(text)?
                    }else{self.allocate("[C",crate::vm::Data::Values(encoded.bytes().map(|b|Value::Int(b.into())).collect()))?}
                }
                "decode"|"decodeLines"=>{
                    let mut text=if self.vm.heap.class(first()?)?=="[C"{self.char_array_text(args)?}else{self.text(first()?)?.to_owned()};
                    if m.name=="decodeLines"{text.retain(|c|!c.is_ascii_whitespace());}
                    let bytes=base64::decode(&text).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid Base64 data"))?;
                    self.allocate("[B",crate::vm::Data::Bytes(bytes))?
                }
                _=>return Ok(None)
            };
            return Ok(Some(result));
        }
        if (m.class.ends_with("Representer")||m.class.ends_with("/SafeRepresenter$RepresentMap")||m.class.ends_with("/Yaml"))
            &&matches!(m.name,"represent"|"representData"){
            let data=self.encode_data(first()?)?;
            return self.yaml_node(data,0).map(Some);
        }
        if m.class.ends_with("/Yaml")&&let Some(value)=self.yaml_document(m,this,args)?{return Ok(Some(value));}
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
            "constructObject" if m.class.contains("/constructor/")=>{
                let data=self.yaml_value(first()?,0)?;
                self.decode_data(data,"java/util/LinkedHashMap")?
            }
            "flattenMapping" if m.class.ends_with("/SafeConstructor")||m.class.ends_with("/Constructor")=>{
                let node=first()?;
                let options=self.field(this,"LoaderOptions");
                let duplicates=self.field(options,"AllowDuplicateKeys")!=Value::Int(0);
                let pairs=self.flatten_mapping(node,0,duplicates)?;
                let value=self.list(pairs)?;
                self.put(node,"Value",value)?;
                self.put(node,"Merged",false.into())?;
                Null
            }
            "<init>" if m.class.ends_with("/nodes/NodeTuple")=>{
                self.put(this,"KeyNode",first()?)?;
                self.put(this,"ValueNode",arg(args,1)?)?;
                Null
            }
            "<init>" if m.class.ends_with("/nodes/MappingNode")||m.class.ends_with("/nodes/SequenceNode")=>{
                self.put(this,"Tag",first()?)?;
                let index=if m.descriptor.contains(";Z"){2}else{1};
                self.put(this,"Value",arg(args,index)?)?;
                self.put(this,"FlowStyle",*args.last().ok_or_else(Fault::null)?)?;
                Null
            }
            "<init>" if m.class.ends_with("/nodes/ScalarNode")=>{
                let offset=usize::from(args.len()==6);
                self.put(this,"Tag",first()?)?;
                for (i,key) in ["Value","StartMark","EndMark","ScalarStyle"].into_iter().enumerate(){
                    self.put(this,key,arg(args,i+1+offset)?)?;
                }
                Null
            }
            "<init>" if m.class.ends_with("/constructor/SafeConstructor$ConstructYamlMap")||m.class.ends_with("/SafeRepresenter$RepresentMap")=>{
                self.put(this,"this$0",first()?)?;
                Null
            }
            "<init>" if m.class.ends_with("/nodes/Tag")=>{
                let tag=self.text(first()?)?.to_owned();
                self.object_mut(this)?.data=crate::vm::Data::Text(tag);
                Null
            }
            "<init>" if m.class.ends_with("/comments/CommentLine")=>{
                for (key,&value) in ["StartMark","EndMark","Value","CommentType"].iter().zip(args){self.put(this,key,value)?;}
                Null
            }
            "<init>"=>{
                if m.class.ends_with("Representer"){
                    for key in ["representers","multiRepresenters","representedObjects"]{
                        let map=self.allocate("java/util/LinkedHashMap",crate::vm::Data::Map(Vec::new()))?;
                        self.put(this,key,map)?;
                    }
                }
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
