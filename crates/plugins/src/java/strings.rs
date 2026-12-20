use super::{arg, STRING};
use crate::vm::{Data, EXACT_UNITS, Execution, Fault, Member, Result, Value};

pub(super) const WORDS_LANG:&str="org/apache/commons/lang3/text/WordUtils";
pub(super) const WORDS_LEGACY:&str="org/apache/commons/lang/WordUtils";
pub(super) const WORDS_TEXT:&str="org/apache/commons/text/WordUtils";

pub(super) const TOKENIZER:&str="java/util/StringTokenizer";
const MAX_STRING:usize=32<<20;

fn next_token(text:&str,delimiters:&str,keep:bool)->Option<(usize,usize)>{
    let start=if keep{0}else{text.find(|ch|!delimiters.contains(ch))?};
    let rest=text.get(start..)?;
    let first=rest.chars().next()?;
    let length=if keep&&delimiters.contains(first){first.len_utf8()}
        else{rest.find(|ch|delimiters.contains(ch)).unwrap_or(rest.len())};
    Some((start,start+length))
}

fn index_error() -> Fault {
    Fault::new("java/lang/StringIndexOutOfBoundsException", "index outside string")
}

pub(super) fn compare_strings(left:&str,right:&str)->i32{
    if left.is_ascii()&&right.is_ascii(){
        return match left.bytes().zip(right.bytes()).find(|(a,b)|a!=b){
            Some((a,b))=>i32::from(a)-i32::from(b),
            None=>left.len() as i32-right.len() as i32,
        };
    }
    let mut a=left.encode_utf16();
    let mut b=right.encode_utf16();
    loop{
        match (a.next(),b.next()){
            (Some(x),Some(y)) if x!=y=>return i32::from(x)-i32::from(y),
            (Some(_),None)=>return 1+a.count() as i32,
            (None,Some(_))=>return -1-b.count() as i32,
            (None,None)=>return 0,
            _=>{}
        }
    }
}

fn substring(text:&str,ascii:bool,start:usize,end:Option<usize>)->Result<String>{
    if ascii{
        return text.get(start..end.unwrap_or(text.len())).map(str::to_owned).ok_or_else(index_error);
    }
    let units:Vec<_>=text.encode_utf16().collect();
    Ok(String::from_utf16_lossy(units.get(start..end.unwrap_or(units.len())).ok_or_else(index_error)?))
}

fn locate<T:PartialEq>(haystack:&[T],needle:&[T],forward:bool,from:Option<i32>,end:i32)->Result<Option<usize>>{
    let len=haystack.len() as i32;
    Ok(if forward {
        let start = from.unwrap_or(0).clamp(0, len);
        if end < start || end > len { return Err(index_error()); }
        if needle.is_empty() { Some(start as usize) } else {
            haystack[start as usize..end as usize].windows(needle.len())
                .position(|part| part == needle).map(|i| i + start as usize)
        }
    } else {
        let last = from.unwrap_or(len).min(len);
        if last < 0 { None } else if needle.is_empty() { Some(last as usize) } else {
            let end = haystack.len().min(last as usize + needle.len());
            haystack[..end].windows(needle.len()).rposition(|part| part == needle)
        }
    })
}

impl Execution<'_> {
    fn ascii(&mut self,value:Value)->Result<bool>{
        Ok(self.vm.heap.utf16_len(value)?==self.text(value)?.len())
    }

    pub(super) fn tokenizer(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        if m.name=="<init>"{
            let text=arg(args,0)?;
            self.text(text)?;
            let delimiters=if let Some(&value)=args.get(1){value}else{self.string(" \t\n\r\u{c}")?};
            self.put(this,"input",text)?;
            self.put(this,"position",Int(0))?;
            self.put(this,"delimiters",delimiters)?;
            self.put(this,"keep",args.get(2).copied().unwrap_or_default())?;
            return Ok(Some(Null));
        }
        if m.name=="nextToken"&&let Some(&delimiter)=args.first(){self.put(this,"delimiters",delimiter)?;}
        let offset=self.field(this,"position").int()? as usize;
        let keep=self.field(this,"keep").truth();
        let delimiters=self.text(self.field(this,"delimiters"))?;
        let mut input=self.text(self.field(this,"input"))?.get(offset..).ok_or_else(index_error)?;
        let next=next_token(input,delimiters,keep);
        Ok(Some(match m.name{
            "hasMoreTokens"|"hasMoreElements"=>next.is_some().into(),
            "nextToken"|"nextElement"=>{
                let (start,end)=next.ok_or_else(||Fault::new("java/util/NoSuchElementException","no more tokens"))?;
                let text=input[start..end].to_owned();
                self.put(this,"position",Int((offset+end) as i32))?;
                self.string(text)?
            }
            "countTokens"=>{
                let len=input.len();
                let mut count=0;
                while let Some((_,end))=next_token(input,delimiters,keep){input=&input[end..];count+=1;}
                self.charge(len)?;
                Int(count)
            }
            _=>return Ok(None),
        }))
    }

    pub(super) fn word_utils(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use calcite_java_core::character;
        if !matches!(m.name,"capitalize"|"capitalizeFully"|"uncapitalize"|"initials"|"swapCase"){return Ok(None);}
        let input=arg(args,0)?;
        if input==Value::Null{return Ok(Some(input));}
        let separators=if args.get(1).is_some_and(|v|*v!=Value::Null){
            let chars=self.char_array_text(&args[1..])?;
            if chars.is_empty()&&m.class!=WORDS_TEXT {
                return Ok(Some(if m.name=="initials"{self.string("")?}else{input}));
            }
            Some(chars.chars().collect::<std::collections::HashSet<_>>())
        }else{None};
        let source=self.text(input)?;
        let lower;
        let source=if m.name=="capitalizeFully"{lower=source.to_lowercase();lower.as_str()}else{source};
        let mut out=String::with_capacity(source.len());
        let mut start=true;
        for c in source.chars(){
            let delimiter=separators.as_ref().map_or_else(||character::is_whitespace(c),|set|set.contains(&c));
            let converted=match m.name{
                "initials" if delimiter||!start=>None,
                "swapCase" if c.is_uppercase()=>Some(character::lower(c)),
                "swapCase" if c.is_lowercase()=>Some(if start{character::title(c)}else{character::upper(c)}),
                "capitalize"|"capitalizeFully" if start&&!delimiter=>Some(character::title(c)),
                "uncapitalize" if start&&!delimiter=>Some(character::lower(c)),
                _=>Some(c),
            };
            if let Some(value)=converted{out.push(value);}
            start=delimiter;
        }
        self.string(out).map(Some)
    }

    pub(super) fn char_array_text(&self,args:&[Value])->Result<String>{
        let chars=self.vm.heap.values(arg(args,0)?)?;
        let start=args.get(1).map_or(Ok(0),|v|v.int())? as usize;
        let len=args.get(2).map_or(Ok(chars.len() as i32),|v|v.int())? as usize;
        let slice=chars.get(start..start.saturating_add(len)).ok_or_else(index_error)?;
        if self.vm.heap.class(args[0])?=="[I"{
            return slice.iter().map(|v|{
                let n=v.int()? as u32;
                if (0xd800..=0xdfff).contains(&n){return Ok(char::REPLACEMENT_CHARACTER);}
                char::from_u32(n).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid Unicode code point"))
            }).collect();
        }
        let units=slice.iter().map(|v|v.int().map(|n|n as u16)).collect::<Result<Vec<_>>>()?;
        Ok(String::from_utf16_lossy(&units))
    }

    pub(super) fn string_joiner(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match m.name{
            "<init>"=>{
                for (key,&value) in ["delimiter","prefix","suffix"].iter().zip(args){
                    let copy=self.string(self.text(value)?.to_owned())?;
                    self.put(this,key,copy)?;
                }
                self.object_mut(this)?.data=Data::Text(String::new());
                Null
            }
            "setEmptyValue"=>{ self.put(this,"empty",first()?)?;this }
            "add"|"merge"=>{
                let other=first()?;
                if m.name=="merge"&&!self.field(other,"nonempty").truth(){return Ok(Some(this));}
                let part=if m.name=="merge"{self.text(other)?.to_owned()}else{self.describe(other,"")?};
                let delimiter=if self.field(this,"nonempty").truth(){self.text(self.field(this,"delimiter"))?.to_owned()}else{String::new()};
                self.vm.heap.reserve(part.len()+delimiter.len())?;
                let Data::Text(body)=&mut self.object_mut(this)?.data else{return Err(Fault::null())};
                body.push_str(&delimiter);
                body.push_str(&part);
                self.put(this,"nonempty",true.into())?;
                this
            }
            "length"|"toString"=>{
                let text=self.joined_text(this)?;
                if m.name=="length"{Value::Int(text.encode_utf16().count() as i32)}else{self.string(text)?}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn joined_text(&self,this:Value)->Result<String>{
        if !self.field(this,"nonempty").truth() && let Ok(empty)=self.text(self.field(this,"empty")){return Ok(empty.to_owned());}
        let prefix=self.text(self.field(this,"prefix")).unwrap_or_default();
        let suffix=self.text(self.field(this,"suffix")).unwrap_or_default();
        Ok(format!("{prefix}{}{suffix}",self.text(this)?))
    }

    pub fn strings_array(&mut self, strings: impl IntoIterator<Item = impl Into<String>>) -> Result<Value> {
        let list = strings.into_iter().map(|s| self.string(s)).collect::<Result<Vec<_>>>()?;
        self.allocate("[Ljava/lang/String;", Data::Values(list))
    }

    fn grow_builder(&mut self,object:Value,minimum:i32)->Result<()>{
        let previous=self.field(object,"capacity").int().unwrap_or(16);
        if minimum<=previous{return Ok(());}
        let capacity=if previous<0{minimum}else{minimum.max(previous.saturating_mul(2).saturating_add(2))};
        if capacity>16<<20{return Err(Fault::new("java/lang/OutOfMemoryError","string builder limit"));}
        let additional=(capacity as usize).saturating_sub(self.text(object)?.len());
        self.vm.heap.reserve(additional)?;
        if let Data::Text(text)=&mut self.object_mut(object)?.data{text.reserve_exact(additional);}
        self.put(object,"capacity",Value::Int(capacity))
    }

    fn builder_push(&mut self,this:Value,suffix:&str)->Result<()>{
        let current=self.field(this,"unitCount").int().unwrap_or_else(|_|self.text(this).map_or(0,|s|s.encode_utf16().count() as i32));
        let required=current.saturating_add(suffix.encode_utf16().count() as i32);
        self.grow_builder(this,required)?;
        self.put(this,"unitCount",Value::Int(required))?;
        self.vm.heap.reserve(suffix.len())?;
        let Data::Text(s) = &mut self.object_mut(this)?.data else {
            return Err(Fault::invalid("uninitialized string builder"));
        };
        s.push_str(suffix);
        Ok(())
    }

    pub(super) fn strings(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let result = match m.name {
            "<init>" => {
                let text = match args.first() {
                    None | Some(Int(_)) => String::new(),
                    Some(&v) => match &self.object(v)?.data {
                        Data::Bytes(bytes) => {
                            let start = args.get(1).and_then(|v| v.int().ok()).unwrap_or_default() as usize;
                            let count = args.get(2).map_or(Ok(bytes.len() as i32), |v| v.int())? as usize;
                            let charset = args.last().filter(|_| args.len() == 2 || args.len() == 4)
                                .map(|&v| self.text(v)).transpose()?.unwrap_or("UTF-8");
                            super::charset::decode(bytes.get(start..start.saturating_add(count)).ok_or_else(index_error)?,charset)?
                        }
                        Data::Values(_) | Data::PackedArray(_) => self.char_array_text(args)?,
                        _ => self.text(v)?.to_owned(),
                    }
                };
                self.vm.heap.reserve(text.len())?;
                let builder=matches!(m.class,"java/lang/StringBuilder"|"java/lang/StringBuffer");
                let units=text.encode_utf16().count() as i32;
                let capacity=match args.first(){
                    Some(Int(n)) if builder&&*n<0=>return Err(Fault::new("java/lang/NegativeArraySizeException",n.to_string())),
                    Some(Int(n))=>*n,
                    _=>16+units
                };
                self.object_mut(this)?.data = Data::Text(text);
                if builder{
                    self.put(this,"unitCount",Int(units))?;
                    self.put(this,"capacity",Int(-1))?;
                    self.grow_builder(this,capacity)?;
                }
                Null
            }
            "capacity"=>Int(self.field(this,"capacity").int().unwrap_or(16)),
            "ensureCapacity"=>{self.grow_builder(this,first()?.int()?)?;Null}
            "trimToSize"=>{
                let n=self.text(this)?.encode_utf16().count() as i32;
                if let Data::Text(text)=&mut self.object_mut(this)?.data{text.shrink_to_fit();}
                self.put(this,"capacity",Int(n))?;
                Null
            }
            "valueOf" | "copyValueOf" => {
                let text=if m.descriptor.starts_with("([C"){self.char_array_text(args)?}
                    else{self.describe(first()?,m.arguments().next().unwrap_or_default())?};
                self.string(text)?
            }
            "deleteCharAt" | "delete" | "setCharAt" | "insert" | "replace" if m.class!="java/lang/String"=>{
                let start=first()?.int()? as usize;
                let mut units=self.text(this)?.encode_utf16().collect::<Vec<_>>();
                let end=match m.name{
                    "deleteCharAt" | "setCharAt"=>start.checked_add(1).ok_or_else(index_error)?,
                    "insert"=>start,
                    _=>usize::try_from(arg(args,1)?.int()?).map_err(|_|index_error())?.min(units.len()),
                };
                if start>end||end>units.len(){return Err(index_error());}
                let insert=match m.name{
                    "setCharAt"=>vec![arg(args,1)?.int()? as u16],
                    "insert"=>self.describe(arg(args,1)?,m.arguments().nth(1).unwrap_or_default())?.encode_utf16().collect(),
                    "replace"=>self.text(arg(args,2)?)?.encode_utf16().collect(),
                    _=>Vec::new(),
                };
                self.vm.heap.reserve(insert.len()*3)?;
                units.splice(start..end,insert);
                self.grow_builder(this,units.len() as i32)?;
                self.put(this,"unitCount",Int(units.len() as i32))?;
                self.object_mut(this)?.data=Data::Text(String::from_utf16_lossy(&units));
                if m.result()=="V"{Null}else{this}
            }
            "setLength" => {
                let len = first()?.int()?;
                if !(0..=1 << 20).contains(&len) { return Err(index_error()); }
                let mut chars = self.text(this)?.encode_utf16().collect::<Vec<_>>();
                self.vm.heap.reserve((len as usize).saturating_sub(chars.len()))?;
                chars.resize(len as usize, 0);
                self.grow_builder(this,len)?;
                self.put(this,"unitCount",Int(len))?;
                self.object_mut(this)?.data = Data::Text(String::from_utf16_lossy(&chars));
                Null
            }
            "append" | "appendCodePoint" => {
                let suffix = if m.descriptor.starts_with("([C") {
                    self.char_array_text(args)?
                }else if args.len()==3{
                    let text=self.describe(first()?,"")?;
                    substring(&text,text.is_ascii(),args[1].int()? as usize,Some(args[2].int()? as usize))?
                }else if m.name == "appendCodePoint" {
                    char::from_u32(first()?.int()? as u32).ok_or_else(index_error)?.to_string()
                } else {
                    self.describe(first()?, m.arguments().next().unwrap_or_default())?
                };
                self.builder_push(this,&suffix)?;
                this
            }
            "repeat" if m.class!="java/lang/String" => {
                let count=arg(args,1)?.int()?;
                if count<0{return Err(Fault::new("java/lang/IllegalArgumentException",format!("count is negative: {count}")));}
                let unit=if m.descriptor.starts_with("(I"){
                    char::from_u32(first()?.int()? as u32).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid code point"))?.to_string()
                }else{self.describe(first()?,"")?};
                if unit.len().saturating_mul(count as usize)>MAX_STRING{return Err(Fault::invalid("string repetition exceeds 32 MiB"));}
                self.builder_push(this,&unit.repeat(count as usize))?;
                this
            }
            "join" => {
                let values = self.vm.heap.values(arg(args, 1)?)?.to_vec();
                let texts = values.into_iter().map(|v| self.describe(v, "")).collect::<Result<Vec<_>>>()?;
                let separator = self.text(first()?)?;
                if texts.iter().map(String::len).sum::<usize>() + separator.len() * texts.len() > MAX_STRING {
                    return Err(Fault::invalid("string join exceeds 32 MiB"));
                }
                self.string(texts.join(separator))?
            }
            "intern" => self.vm.heap.intern(&self.text(this)?.to_owned())?,
            "length" if matches!(self.field(this,"unitCount"),Int(_))=>self.field(this,"unitCount"),
            "length" => Int(self.vm.heap.utf16_len(this)? as i32),
            "isEmpty" => self.text(this)?.is_empty().into(),
            "isBlank" => self.text(this)?.trim().is_empty().into(),
            "trim" => self.string(self.text(this)?.trim_matches(|c| c <= '\u{20}').to_owned())?,
            "stripIndent"=>{
                let input=self.text(this)?.replace("\r\n","\n").replace('\r',"\n");
                let lines=input.split('\n').collect::<Vec<_>>();
                let space=calcite_java_core::character::is_whitespace;
                let indent=lines.iter().enumerate().filter(|(i,s)|i+1==lines.len()||!s.trim_matches(space).is_empty())
                    .map(|(_,s)|s.chars().take_while(|&c|space(c)).count()).min().unwrap_or(0);
                let output=lines.iter().map(|s|s.trim_end_matches(space).chars().skip(indent).collect::<String>()).collect::<Vec<_>>().join("\n");
                self.string(output)?
            }
            "strip" => self.string(self.text(this)?.trim().to_owned())?,
            "stripLeading" => self.string(self.text(this)?.trim_start().to_owned())?,
            "stripTrailing" => self.string(self.text(this)?.trim_end().to_owned())?,
            "toLowerCase" => self.string(self.text(this)?.to_lowercase())?,
            "toUpperCase" => self.string(self.text(this)?.to_uppercase())?,
            "codePointAt" | "codePointBefore" => {
                let mut values = vec![this];
                values.extend_from_slice(args);
                return self.numbers(Member::new("java/lang/Character",m.name,"(Ljava/lang/CharSequence;I)I"), Null, &values);
            }
            "codePointCount"|"offsetByCodePoints"=>{
                return self.numbers(Member::new("java/lang/Character",m.name,"(Ljava/lang/CharSequence;II)I"),Null,&[this,first()?,arg(args,1)?]);
            }
            "charAt" => {
                let index=usize::try_from(first()?.int()?).map_err(|_|index_error())?;
                let ascii=self.ascii(this)?;
                let text=self.text(this)?;
                Int(i32::from(if ascii{u16::from(*text.as_bytes().get(index).ok_or_else(index_error)?)}
                    else{self.vm.heap.unit_at(this,index)?.ok_or_else(index_error)?}))
            }
            "substring" | "subSequence" => {
                let start=first()?.int()? as usize;
                let end=args.get(1).map(|v|v.int().map(|n|n as usize)).transpose()?;
                if self.field(this,EXACT_UNITS)==Null{
                    let ascii=self.ascii(this)?;
                    self.string(substring(self.text(this)?,ascii,start,end)?)?
                }else{
                    let units=self.vm.heap.units(this)?;
                    self.vm.heap.utf16_string(units.get(start..end.unwrap_or(units.len())).ok_or_else(index_error)?)?
                }
            }
            "getChars" | "getBytes" if args.len()==4=>{
                let start=arg(args,0)?.int()? as usize;
                let end=arg(args,1)?.int()? as usize;
                let offset=arg(args,3)?.int()? as usize;
                let length=end.checked_sub(start).ok_or_else(index_error)?;
                let all=self.vm.heap.units(this)?;
                let units=all.get(start..start.saturating_add(length)).ok_or_else(index_error)?;
                let destination=arg(args,2)?;
                if m.name=="getBytes"{
                    let bytes=units.iter().map(|&unit|unit as u8).collect::<Vec<_>>();
                    self.write_slice(destination,offset,&bytes)?;
                }else{
                    let target=self.vm.heap.values_mut(destination)?.get_mut(offset..offset.saturating_add(length))
                        .ok_or_else(index_error)?;
                    for (slot,&c) in target.iter_mut().zip(units){*slot=Int(i32::from(c));}
                }
                Null
            }
            "toCharArray" => {
                let chars = match self.field(this,EXACT_UNITS){
                    Null=>self.text(this)?.encode_utf16().map(|c| Int(i32::from(c))).collect(),
                    array=>self.vm.heap.values(array)?.into_owned(),
                };
                self.allocate("[C", Data::Values(chars))?
            }
            "getBytes" => {
                let charset = args.first().map(|&v| self.text(v)).transpose()?.unwrap_or("UTF-8");
                let bytes = super::charset::encode(self.text(this)?,charset)?;
                self.allocate("[B", Data::Bytes(bytes))?
            }
            "equalsIgnoreCase" => (first()? != Null &&
                self.text(this)?.to_lowercase() == self.text(first()?)?.to_lowercase()).into(),
            "regionMatches"=>{
                let offset=usize::from(args.len()==5);
                let ignore_case=offset==1&&first()?.truth();
                let start=arg(args,offset)?.int()?;
                let right=self.text(arg(args,offset+1)?)?;
                let from=arg(args,offset+2)?.int()?;
                let count=arg(args,offset+3)?.int()?;
                let left=self.text(this)?;
                let inside=|s:&str,i:i32|i>=0&&i64::from(i)+i64::from(count)<=s.encode_utf16().count() as i64;
                if !inside(left,start)||!inside(right,from){false.into()}
                else if count<=0{true.into()}
                else{
                    let region=|s:&str,i:i32|s.encode_utf16().skip(i as usize).take(count as usize).collect::<Vec<_>>();
                    let left=region(left,start);
                    let right=region(right,from);
                    (left==right||ignore_case&&calcite_java_core::character::equals_ignore_case(&String::from_utf16_lossy(&left),&String::from_utf16_lossy(&right))).into()
                }
            }
            "startsWith" if self.ascii(this)? => {
                let offset = usize::try_from(args.get(1).map_or(Ok(0), |v| v.int())?).ok();
                let prefix = self.text(first()?)?.as_bytes();
                let text = self.text(this)?.as_bytes();
                offset.and_then(|offset|text.get(offset..)).is_some_and(|rest|rest.starts_with(prefix)).into()
            }
            "startsWith" => {
                let units = self.vm.heap.utf16_len(this)?;
                let prefix = self.text(first()?)?;
                let offset = usize::try_from(args.get(1).map_or(Ok(0), |v| v.int())?).ok().filter(|&offset| offset <= units);
                let s = self.text(this)?;
                offset.is_some_and(|offset| s.encode_utf16().skip(offset).take(prefix.encode_utf16().count())
                    .eq(prefix.encode_utf16())).into()
            }
            "endsWith" => self.text(this)?.ends_with(self.text(first()?)?).into(),
            "contains" => self.text(this)?.contains(self.text(first()?)?).into(),
            "compareTo" => Int(compare_strings(self.text(this)?,self.text(first()?)?)),
            "compareToIgnoreCase" => Int(calcite_java_core::character::compare_ignore_case(self.text(this)?,self.text(first()?)?) as i32),
            "concat" => self.string(format!("{}{}", self.text(this)?, self.text(first()?)?))?,
            "indexOf" | "lastIndexOf" => {
                let needle = match first()? {
                    Int(n) if (0..=0xffff).contains(&n) => vec![n as u16],
                    Int(n) => match char::from_u32(n as u32){
                        Some(c)=>c.encode_utf16(&mut [0u16;2]).to_vec(),
                        None=>return Ok(Some(Int(-1)))
                    },
                    value => self.text(value)?.encode_utf16().collect::<Vec<_>>(),
                };
                let len = self.vm.heap.utf16_len(this)? as i32;
                let from = args.get(1).map(|a| a.int()).transpose()?;
                let end = args.get(2).map_or(Ok(len), |v| v.int())?;
                let forward = m.name == "indexOf";
                let text = self.text(this)?;
                let found = if len as usize == text.len() {
                    let narrow = needle.iter().map(|&unit| u8::try_from(unit).ok().filter(u8::is_ascii)).collect::<Option<Vec<_>>>();
                    match narrow {
                        Some(narrow) => locate(text.as_bytes(), &narrow, forward, from, end)?,
                        None => locate(text.as_bytes(), &[], forward, from, end)?.and(None),
                    }
                } else {
                    locate(&text.encode_utf16().collect::<Vec<_>>(), &needle, forward, from, end)?
                };
                Int(found.map_or(-1, |v| v as i32))
            }
            "replace" => {
                let from = self.describe(first()?, m.arguments().next().unwrap_or_default())?;
                let to = self.describe(arg(args, 1)?, m.arguments().nth(1).unwrap_or_default())?;
                let s = self.text(this)?;
                if s.matches(&from).count().saturating_mul(to.len()) > MAX_STRING {
                    return Err(Fault::invalid("string replacement exceeds 32 MiB"));
                }
                self.string(s.replace(&from, &to))?
            }
            "matches" | "replaceAll" | "replaceFirst" | "split" | "splitWithDelimiters" =>
                self.string_regex(m.name, this, first()?, args.get(1).copied())?,
            "format" | "formatted" => {
                let input = if this != Null { this } else { arg(args, args.len().saturating_sub(2))? };
                let format = self.text(input)?.to_owned();
                let values = self.vm.heap.values(*args.last().ok_or_else(|| Fault::missing(&m))?)?.to_vec();
                self.string_format(&format,&values)?
            }
            "repeat" => {
                let n = first()?.int()? as usize;
                let s = self.text(this)?;
                if n > MAX_STRING || s.len().saturating_mul(n) > MAX_STRING {
                    return Err(Fault::invalid("string repetition exceeds 32 MiB"));
                }
                self.string(s.repeat(n))?
            }
            "contentEquals"=>{
                if first()?==Null{return Err(Fault::null());}
                (self.describe(first()?,"")?==self.text(this)?).into()
            }
            "toString" if m.class == STRING => this,
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
