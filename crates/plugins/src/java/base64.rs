use calcite_java_core::base64;
use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};

impl Execution<'_> {
    pub(super) fn base64(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::Int;
        let first=||arg(args,0);
        let result=match m.name {
            "getEncoder"|"getDecoder"|"getUrlEncoder"|"getUrlDecoder"|"getMimeEncoder"|"getMimeDecoder" if args.is_empty()=>{
                let ty=reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                self.named(ty,m.name)?
            }
            "withoutPadding"=>{
                let encoding=self.text(this)?.to_owned();
                let encoder=self.allocate(m.class,Data::Text(encoding))?;
                self.put(encoder,"unpadded",true.into())?;
                encoder
            }
            "encodeToString"|"encode"|"decode"=>{
                let mode=self.text(this)?;
                let url=mode.contains("Url");
                let mime=mode.contains("Mime");
                let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid Base64 data");
                let data=if m.name=="decode" {
                    let mut text=if self.vm.heap.class(first()?)?=="java/lang/String" {self.text(first()?)?.to_owned()}
                        else{std::str::from_utf8(self.bytes(first()?)?).map_err(|_|invalid())?.to_owned()};
                    if mime {text.retain(|c|c.is_ascii_alphanumeric() || matches!(c,'+'|'/'|'='));}
                    if url {
                        if text.contains(['+','/']) {return Err(invalid());}
                        text=text.replace('-',"+").replace('_',"/");
                    }
                    base64::decode(&text).ok_or_else(invalid)?
                } else {
                    let mut text=base64::encode(self.bytes(first()?)?);
                    if url {text=text.replace('+',"-").replace('/',"_");}
                    if self.field(this,"unpadded").truth(){text.truncate(text.trim_end_matches('=').len());}
                    if mime {
                        text=text.as_bytes().chunks(76).map(|s|std::str::from_utf8(s).unwrap_or_default()).collect::<Vec<_>>().join("\r\n");
                    }
                    if m.name=="encodeToString" {return self.string(text).map(Some);}
                    text.into_bytes()
                };
                self.charge(data.len()/16)?;
                if let Some(&target)=args.get(1) {
                    let Data::Bytes(destination)=&mut self.object_mut(target)?.data else {return Err(invalid());};
                    destination.get_mut(..data.len()).ok_or_else(invalid)?.copy_from_slice(&data);
                    Int(data.len() as i32)
                }else{self.allocate("[B",Data::Bytes(data))?}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
