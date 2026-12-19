use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const CHARSET: &str = "java/nio/charset/Charset";
const DECODER: &str = "java/nio/charset/CharsetDecoder";
const ENCODER: &str = "java/nio/charset/CharsetEncoder";

fn canonical(name: &str) -> Result<&'static str> {
    Ok(match name.to_ascii_uppercase().replace('_', "-").as_str() {
        "UTF8" | "UTF-8" => "UTF-8",
        "UTF16" | "UTF-16" => "UTF-16",
        "UTF16LE" | "UTF-16LE" => "UTF-16LE",
        "UTF16BE" | "UTF-16BE" => "UTF-16BE",
        "UTF32" | "UTF-32" => "UTF-32",
        "UTF32LE" | "UTF-32LE" => "UTF-32LE",
        "UTF32BE" | "UTF-32BE" => "UTF-32BE",
        "LATIN1" | "ISO8859-1" | "ISO-8859-1" => "ISO-8859-1",
        "ASCII" | "US-ASCII" => "US-ASCII",
        _ => return Err(Fault::new("java/nio/charset/UnsupportedCharsetException", name)),
    })
}

pub(super) fn decode(input: &[u8], name: &str) -> Result<String> {
    Ok(match canonical(name)? {
        "UTF-8" => String::from_utf8_lossy(input).into_owned(),
        "US-ASCII" => input.iter().map(|&b| if b < 128 { b as char } else { char::REPLACEMENT_CHARACTER }).collect(),
        "ISO-8859-1" => input.iter().map(|&b| b as char).collect(),
        name @ ("UTF-32" | "UTF-32LE" | "UTF-32BE") => {
            let (little, bytes) = match (name,input) {
                ("UTF-32", [0xff, 0xfe, 0, 0, rest @ ..]) => (true, rest),
                ("UTF-32", [0, 0, 0xfe, 0xff, rest @ ..]) => (false, rest),
                _ => (name == "UTF-32LE",input),
            };
            let mut result: String = bytes.chunks_exact(4).map(|chunk| {
                let word = [chunk[0],chunk[1],chunk[2],chunk[3]];
                char::from_u32(if little { u32::from_le_bytes(word) } else { u32::from_be_bytes(word) })
                    .unwrap_or(char::REPLACEMENT_CHARACTER)
            }).collect();
            if bytes.len() % 4 != 0 { result.push(char::REPLACEMENT_CHARACTER); }
            result
        }
        name => {
            let (little, bytes) = match (name, input) {
                ("UTF-16", [0xff, 0xfe, rest @ ..]) => (true, rest),
                ("UTF-16", [0xfe, 0xff, rest @ ..]) => (false, rest),
                _ => (name == "UTF-16LE", input),
            };
            let units = bytes.chunks_exact(2).map(|s| if little { u16::from_le_bytes([s[0],s[1]]) }
                else { u16::from_be_bytes([s[0],s[1]]) });
            let mut result: String = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
            if bytes.len() % 2 != 0 { result.push(char::REPLACEMENT_CHARACTER); }
            result
        }
    })
}

pub(super) fn encode(text: &str, name: &str) -> Result<Vec<u8>> {
    Ok(match canonical(name)? {
        "UTF-8" => text.as_bytes().to_vec(),
        "US-ASCII" => text.chars().map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect(),
        "ISO-8859-1" => text.chars().map(|c| u8::try_from(c as u32).unwrap_or(b'?')).collect(),
        "UTF-32" | "UTF-32BE" => text.chars().flat_map(|c| (c as u32).to_be_bytes()).collect(),
        "UTF-32LE" => text.chars().flat_map(|c| (c as u32).to_le_bytes()).collect(),
        "UTF-16LE" => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        "UTF-16BE" => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        _ => std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(u16::to_be_bytes).collect(),
    })
}

impl Execution<'_> {
    pub(super) fn charset(&mut self, name: &str) -> Result<Value> {
        self.named(CHARSET, canonical(name)?)
    }

    pub(super) fn charset_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (CHARSET,"availableCharsets")=>{
                let map=self.allocate("java/util/TreeMap",Data::Map(Vec::new()))?;
                for name in ["ISO-8859-1","US-ASCII","UTF-16","UTF-16BE","UTF-16LE","UTF-32","UTF-32BE","UTF-32LE","UTF-8"]{
                    let key=self.string(name)?;
                    let value=self.charset(name)?;
                    self.map_put(map,key,value)?;
                }
                self.put(map,"immutable",true.into())?;
                map
            }
            (CHARSET, "forName") => self.charset(&self.text(first()?)?.to_owned())?,
            (CHARSET, "isSupported") => canonical(self.text(first()?)?).is_ok().into(),
            (CHARSET, "defaultCharset") => self.charset("UTF-8")?,
            (CHARSET, "name" | "displayName") => self.string(self.text(this)?.to_owned())?,
            (CHARSET, "newDecoder" | "newEncoder") => {
                let ty = if m.name == "newDecoder" { DECODER } else { ENCODER };
                let obj = self.allocate(ty, Data::Text(self.text(this)?.to_owned()))?;
                self.put(obj, "charset", this)?;
                obj
            }
            (DECODER|CHARSET,"decode") if args.len()==1=>{
                let src=first()?;
                let bytes=self.buffer_segment(src)?;
                let name=self.text(this)?;
                let malformed=match canonical(name)?{
                    "UTF-8"=>std::str::from_utf8(bytes).is_err(),
                    "US-ASCII"=>!bytes.is_ascii(),
                    "UTF-16"|"UTF-16BE"|"UTF-16LE"=>bytes.len()%2!=0,
                    "UTF-32"|"UTF-32BE"|"UTF-32LE"=>bytes.len()%4!=0,
                    _=>false
                };
                let mode=self.text(self.field(this,"onMalformedInput")).unwrap_or(if m.class==DECODER{"REPORT"}else{"REPLACE"});
                if malformed&&mode=="REPORT"{return Err(Fault::new("java/nio/charset/MalformedInputException","invalid character data"));}
                let mut text=decode(bytes,name)?;
                if malformed {
                    let replacement=if mode=="IGNORE"{""}else{self.text(self.field(this,"replaceWith")).unwrap_or("�")};
                    if replacement.len()>1&&replacement!="�"{return Err(Fault::new("java/lang/IllegalArgumentException","invalid decoder replacement"));}
                    text=text.replace('�',replacement);
                }
                let buffer=self.utf16_buffer(&text,0,None)?;
                self.put(src,"position",self.field(src,"limit"))?;
                buffer
            }
            (ENCODER|CHARSET,"encode") if args.len()==1=>{
                let src=first()?;
                let text=self.describe(src,"")?;
                let bytes=encode(&text,self.text(this)?)?;
                if m.class==ENCODER&&decode(&bytes,self.text(this)?)?!=text&&self.text(self.field(this,"onUnmappableCharacter")).unwrap_or("REPORT")=="REPORT"{
                    return Err(Fault::new("java/nio/charset/UnmappableCharacterException","unencodable character"));
                }
                let n=bytes.len() as i32;
                self.charge(n as usize)?;
                let data=self.allocate("[B",Data::Bytes(bytes))?;
                if self.vm.heap.class(src)?=="java/nio/CharBuffer"{self.put(src,"position",self.field(src,"limit"))?;}
                self.new_buffer("java/nio/ByteBuffer",data,0,n,n)?
            }
            (DECODER | ENCODER, "charset") => self.field(this, "charset"),
            (DECODER | ENCODER, "onMalformedInput" | "onUnmappableCharacter" | "replaceWith") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (ENCODER, "averageBytesPerChar" | "maxBytesPerChar") => {
                let (average, max) = match canonical(self.text(this)?)? {
                    "UTF-8" => (1.1, 3.0),
                    "UTF-16" => (2.0, 4.0),
                    "UTF-16BE" | "UTF-16LE" => (2.0, 2.0),
                    "UTF-32" | "UTF-32BE" | "UTF-32LE" => (4.0, 4.0),
                    _ => (1.0, 1.0),
                };
                Value::Float(if m.name == "maxBytesPerChar" { max } else { average })
            }
            (DECODER, "averageCharsPerByte" | "maxCharsPerByte") => {
                let average = match canonical(self.text(this)?)? {
                    "UTF-16" | "UTF-16BE" | "UTF-16LE" => 0.5,
                    "UTF-32" | "UTF-32BE" | "UTF-32LE" => 0.25,
                    _ => 1.0,
                };
                Value::Float(if m.name == "maxCharsPerByte" { 1.0 } else { average })
            }
            (ENCODER, "canEncode") => {
                let input = first()?;
                let text = self.describe(input, if matches!(input, Value::Int(_)) { "C" } else { "" })?;
                let name = self.text(this)?;
                (decode(&encode(&text, name)?, name)? == text).into()
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
