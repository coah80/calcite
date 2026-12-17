use super::{ARRAY, NULL, OBJECT, PRIMITIVE, arg};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const READER: &str = "com/google/gson/stream/JsonReader";
const TOKEN: &str = "com/google/gson/stream/JsonToken";
const STRICTNESS: &str = "com/google/gson/Strictness";

fn state(token: &str) -> Fault {
    Fault::new("java/lang/IllegalStateException", format!("Unexpected token {token}"))
}

fn numeric_error(text: &str) -> Fault {
    Fault::new("java/lang/NumberFormatException", text)
}

impl Execution<'_> {
    fn json_head(&mut self, reader: Value) -> Result<(&'static str, Value)> {
        if self.field(reader,"closed").truth() { return Err(state("reader closed")); }
        let mut current=self.field(reader,"current");
        if current==Value::Null {
            if self.field(reader,"done").truth() { return Ok(("END_DOCUMENT",Value::Null)); }
            let source=self.field(reader,"source");
            let json=self.read_json(source,self.field(reader,"lenient").truth())?;
            current=self.json_element(json,0)?;
            self.put(reader,"current",current)?;
        }
        let frame=self.field(reader,"frame");
        let index=self.field(frame,"index").int().unwrap_or_default() as usize;
        let element=match &self.object(current)?.data {
            Data::Map(entries) if frame!=Value::Null=>{
                let Some(&(key,value))=entries.get(index) else{return Ok(("END_OBJECT",Value::Null));};
                if self.field(frame,"key")==Value::Null {return Ok(("NAME",key));}
                value
            }
            Data::Values(items) if frame!=Value::Null=>{
                let Some(&value)=items.get(index) else{return Ok(("END_ARRAY",Value::Null));};
                value
            }
            _=>current
        };
        let token=match self.vm.heap.class(element)?{
            ARRAY=>"BEGIN_ARRAY",
            OBJECT=>"BEGIN_OBJECT",
            NULL=>"NULL",
            PRIMITIVE=>match self.vm.heap.class(self.field(element,"value"))?{
                "java/lang/String"=>"STRING",
                "java/lang/Boolean"=>"BOOLEAN",
                _=>"NUMBER",
            },
            _=>return Err(state("JSON element"))
        };
        Ok((token,element))
    }

    fn json_path(&self,reader:Value)->Result<String>{
        let mut frames=Vec::new();
        let mut frame=self.field(reader,"frame");
        while frame!=Value::Null {
            if frames.len()>64 {return Err(state("nesting limit"));}
            frames.push(frame);
            frame=self.field(frame,"parent");
        }
        let mut path=String::from("$");
        for frame in frames.into_iter().rev(){
            if self.field(frame,"object").truth(){
                path.push('.');
                if let Ok(name)=self.text(self.field(frame,"key")){path.push_str(name);}
            }else{
                let index=self.field(frame,"index").int().unwrap_or_default();
                path.push_str(&format!("[{index}]"));
            }
        }
        Ok(path)
    }

    fn next_json_element(&mut self,reader:Value)->Result<()>{
        let frame=self.field(reader,"frame");
        if frame==Value::Null{
            self.put(reader,"current",Value::Null)?;
            self.put(reader,"done",true.into())?;
        }else{
            let index=self.field(frame,"index").int().unwrap_or_default();
            self.put(frame,"index",Value::Int(index+1))?;
            self.put(frame,"key",Value::Null)?;
        }
        Ok(())
    }

    pub(super) fn take_json_value(&mut self,reader:Value)->Result<Value>{
        let (token,item)=self.json_head(reader)?;
        if token.starts_with("END_")||token=="NAME"{return Err(state(token));}
        self.next_json_element(reader)?;
        Ok(item)
    }

    pub(super) fn json_reader(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match m.name {
            "<init>"=>{self.put(this,"source",arg(args,0)?)?;Null}
            "setLenient"|"setStrictness"=>{
                let value=arg(args,0)?;
                let strict=m.name=="setStrictness";
                let lenient=if strict{(self.text(value)?=="LENIENT").into()}else{value};
                self.put(this,"strictness",if strict{value}else{Null})?;
                self.put(this,"lenient",lenient)?;
                Null
            }
            "isLenient"=>self.field(this,"lenient").truth().into(),
            "getStrictness"=>{
                let stored=self.field(this,"strictness");
                if stored!=Null{stored}else{
                    let name=if self.field(this,"lenient").truth(){"LENIENT"}else{"LEGACY_STRICT"};
                    self.enum_value(STRICTNESS,name)?
                }
            }
            "close"=>{
                if !self.field(this,"closed").truth(){
                    self.put(this,"closed",true.into())?;
                    self.put(this,"current",Null)?;
                    self.put(this,"frame",Null)?;
                    self.virtual_call(self.field(this,"source"),"close","()V",&[])?;
                }
                Null
            }
            "getPath"=>self.string(self.json_path(this)?)?,
            "getPreviousPath"=>{
                let previous=self.field(this,"previous");
                if previous==Null{self.string("$")?}else{previous}
            }
            _=>{
                let (token,item)=self.json_head(this)?;
                let frame=self.field(this,"frame");
                if m.name=="peek"{return self.enum_value(TOKEN,token).map(Some);}
                if m.name=="hasNext"{return Ok(Some((!token.starts_with("END_")).into()));}
                let previous=self.string(self.json_path(this)?)?;
                let value=match (m.name,token){
                    ("beginArray","BEGIN_ARRAY")|("beginObject","BEGIN_OBJECT")=>{
                        let child=self.new_object("java/lang/Object")?;
                        self.put(child,"parent",frame)?;
                        self.put(child,"previous",self.field(this,"current"))?;
                        self.put(child,"object",(token=="BEGIN_OBJECT").into())?;
                        self.put(this,"current",item)?;
                        self.put(this,"frame",child)?;
                        Null
                    }
                    ("endArray","END_ARRAY")|("endObject","END_OBJECT")=>{
                        self.put(this,"current",self.field(frame,"previous"))?;
                        self.put(this,"frame",self.field(frame,"parent"))?;
                        self.next_json_element(this)?;
                        Null
                    }
                    ("nextName"|"skipValue","NAME")=>{
                        self.put(frame,"key",item)?;
                        if m.name=="nextName"{item}else{Null}
                    }
                    ("skipValue",_) if !token.starts_with("END_")=>{self.next_json_element(this)?;Null}
                    ("nextNull","NULL")=>{self.next_json_element(this)?;Null}
                    ("nextBoolean","BOOLEAN")=>{
                        let value=self.field(self.field(item,"value"),"value");
                        self.next_json_element(this)?;
                        value
                    }
                    ("nextString"|"nextDouble"|"nextLong"|"nextInt","NUMBER"|"STRING")=>{
                        let text=self.describe(self.field(item,"value"),"Ljava/lang/Object;")?;
                        let value=match m.name{
                            "nextString"=>self.string(text)?,
                            "nextDouble"=>Value::Double(text.parse().map_err(|_|numeric_error(&text))?),
                            _=>{
                                let n=if let Ok(n)=text.parse::<i64>(){n}else{
                                    let double=text.parse::<f64>().map_err(|_|numeric_error(&text))?;
                                    if double.fract()!=0.0||double<i64::MIN as f64||double>=-(i64::MIN as f64){return Err(numeric_error(&text));}
                                    double as i64
                                };
                                if m.name=="nextInt"{Value::Int(i32::try_from(n).map_err(|_|numeric_error(&text))?)}else{Value::Long(n)}
                            }
                        };
                        self.next_json_element(this)?;
                        value
                    }
                    _=>return Err(state(token))
                };
                self.put(this,"previous",previous)?;
                value
            }
        };
        Ok(Some(result))
    }
}
