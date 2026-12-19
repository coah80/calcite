use calcite_java_core::character;
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

pub(super) const STRING_UTILS:&str="org/apache/commons/lang3/StringUtils";
pub(super) const ENUM_UTILS:&str="org/apache/commons/lang3/EnumUtils";
pub(super) const OBJECT_UTILS:&str="org/apache/commons/lang3/ObjectUtils";

fn utf16_len(text:&str)->usize{text.encode_utf16().count()}

fn blank(text:&str)->bool{text.chars().all(character::is_whitespace)}

fn pad(text:&str,size:i32,filler:&str,left:bool)->String{
    let missing=usize::try_from(size).unwrap_or(0).saturating_sub(utf16_len(text));
    if missing==0||filler.is_empty(){return text.to_owned();}
    let padding:String=filler.chars().cycle().take(missing).collect();
    if left{padding+text}else{text.to_owned()+&padding}
}

fn replace(text:&str,search:&str,with:&str,limit:Option<usize>,ignore_case:bool)->String{
    if search.is_empty(){return text.to_owned();}
    let haystack=if ignore_case{text.to_lowercase()}else{text.to_owned()};
    let needle=if ignore_case{search.to_lowercase()}else{search.to_owned()};
    if haystack.len()!=text.len(){return text.to_owned();}
    let mut out=String::with_capacity(text.len());
    let mut start=0;
    let mut count=0;
    while limit.is_none_or(|n|count<n)&&let Some(found)=haystack[start..].find(&needle){
        out.push_str(&text[start..start+found]);
        out.push_str(with);
        start+=found+needle.len();
        count+=1;
    }
    out.push_str(&text[start..]);
    out
}

impl Execution<'_>{
    pub(super) fn enum_utils(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let class=arg(args,0)?;
        let constants=self.virtual_call(class,"getEnumConstants","()[Ljava/lang/Object;",&[])?;
        let values=if constants==Value::Null{Vec::new()}else{self.vm.heap.values(constants)?.into_owned()};
        Ok(Some(match m.name{
            "getEnumList"=>self.list(values)?,
            "getEnumMap"=>{
                let mut entries=Vec::with_capacity(values.len());
                for value in values{
                    let key=if let Some(&mapper)=args.get(1){
                        self.virtual_call(mapper,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[value])?
                    }else{self.virtual_call(value,"name","()Ljava/lang/String;",&[])?};
                    entries.push((key,value));
                }
                self.allocate("java/util/LinkedHashMap",Data::Map(entries))?
            }
            "getEnum"|"isValidEnum"=>{
                let name=arg(args,1)?;
                let mut found=None;
                if name!=Value::Null{
                    for value in values{
                        let key=self.virtual_call(value,"name","()Ljava/lang/String;",&[])?;
                        if self.text(key)?==self.text(name)?{found=Some(value);break;}
                    }
                }
                if m.name=="isValidEnum"{found.is_some().into()}else{found.or_else(||args.get(2).copied()).unwrap_or_default()}
            }
            _=>return Ok(None),
        }))
    }

    fn nullable_text(&self,value:Value)->Result<Option<String>>{
        if value==Value::Null{Ok(None)}else{Ok(Some(self.text(value)?.to_owned()))}
    }

    fn text_or_char(&self,m:&Member<'_>,index:usize,args:&[Value])->Result<Option<String>>{
        let value=arg(args,index)?;
        if m.arguments().nth(index)==Some("C"){
            return Ok(char::from_u32(value.int()? as u32).map(String::from));
        }
        self.nullable_text(value)
    }

    pub(super) fn lang3_empty(&mut self,value:Value)->Result<bool>{
        if value==Value::Null{return Ok(true);}
        let class=self.vm.heap.class(value)?.to_owned();
        if class.starts_with('['){return Ok(self.object(value)?.data.array_len()?==0);}
        if class=="java/util/Optional"{return Ok(self.field(value,"value")==Value::Null);}
        if self.is_instance(value,"java/lang/CharSequence")?{return Ok(self.virtual_call(value,"length","()I",&[])?.int()?==0);}
        for collection in ["java/util/Collection","java/util/Map"]{
            if self.is_instance(value,collection)?{return Ok(self.virtual_call(value,"isEmpty","()Z",&[])?.truth());}
        }
        Ok(false)
    }

    pub(super) fn object_utils(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let values=|exec:&Self|->Result<Vec<Value>>{
            let array=first()?;
            Ok(if array==Null{Vec::new()}else{exec.vm.heap.values(array)?.into_owned()})
        };
        Ok(Some(match m.name{
            "equals"|"notEqual"=>(self.java_equals(first()?,arg(args,1)?)?==(m.name=="equals")).into(),
            "defaultIfNull"=>if first()?==Null{arg(args,1)?}else{first()?},
            "getIfNull"=>if first()?==Null{
                let supplier=arg(args,1)?;
                if supplier==Null{Null}else{self.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?}
            }else{first()?},
            "firstNonNull"=>values(self)?.into_iter().find(|v|*v!=Null).unwrap_or(Null),
            "allNotNull"|"anyNull"=>{
                let all=values(self)?;
                let present=first()?!=Null&&all.iter().all(|v|*v!=Null);
                (present==(m.name=="allNotNull")).into()
            }
            "anyNotNull"|"allNull"=>{
                let any=values(self)?.iter().any(|v|*v!=Null);
                (any==(m.name=="anyNotNull")).into()
            }
            "isEmpty"|"isNotEmpty"=>(self.lang3_empty(first()?)?==(m.name=="isEmpty")).into(),
            "toString" if first()?==Null=>match args.get(1){
                Some(fallback) if m.descriptor.contains("Ljava/util/function/Supplier;")=>{
                    if *fallback==Null{Null}else{self.virtual_call(*fallback,"get","()Ljava/lang/Object;",&[])?}
                }
                Some(fallback)=>*fallback,
                None=>self.string(String::new())?,
            },
            "toString"=>{
                let text=self.describe(first()?,"")?;
                self.string(text)?
            }
            _=>return Ok(None),
        }))
    }

    pub(super) fn string_utils(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let text=|exec:&Self,i:usize|exec.nullable_text(arg(args,i)?);
        let input=if args.is_empty(){None}else if m.arguments().next()==Some("Ljava/lang/CharSequence;")||m.arguments().next()==Some("Ljava/lang/String;"){text(self,0)?}else{None};
        let result=|exec:&mut Self,value:Option<String>|match value{Some(s)=>exec.string(s),None=>Ok(Null)};
        let value=match m.name{
            "isEmpty"=>input.is_none_or(|s|s.is_empty()).into(),
            "isNotEmpty"=>input.is_some_and(|s|!s.is_empty()).into(),
            "isBlank"=>input.is_none_or(|s|blank(&s)).into(),
            "isNotBlank"=>input.is_some_and(|s|!blank(&s)).into(),
            "isAnyEmpty"|"isAnyBlank"|"isNoneEmpty"|"isNoneBlank"|"isAllEmpty"|"isAllBlank"=>{
                let values=self.vm.heap.values(arg(args,0)?)?.into_owned();
                let mut tests=Vec::with_capacity(values.len());
                for v in values{
                    let s=self.nullable_text(v)?;
                    tests.push(if m.name.ends_with("Empty"){s.is_none_or(|s|s.is_empty())}else{s.is_none_or(|s|blank(&s))});
                }
                match &m.name[..5]{"isAny"=>tests.iter().any(|t|*t),"isNon"=>!tests.iter().any(|t|*t),_=>tests.iter().all(|t|*t)}.into()
            }
            "equals"|"equalsIgnoreCase"=>{
                let (a,b)=(text(self,0)?,text(self,1)?);
                match (a,b){
                    (Some(a),Some(b))=>if m.name=="equals"{a==b}else{a.to_lowercase()==b.to_lowercase()},
                    (a,b)=>a.is_none()&&b.is_none(),
                }.into()
            }
            "contains"|"containsIgnoreCase"|"startsWith"|"endsWith"|"startsWithIgnoreCase"|"endsWithIgnoreCase"=>{
                let (Some(a),Some(b))=(input,self.text_or_char(&m,1,args)?)else{return Ok(Some(false.into()))};
                let fold=m.name.ends_with("IgnoreCase");
                let (a,b)=if fold{(a.to_lowercase(),b.to_lowercase())}else{(a,b)};
                (if m.name.starts_with("contains"){a.contains(&b)}else if m.name.starts_with("starts"){a.starts_with(&b)}else{a.ends_with(&b)}).into()
            }
            "replace"|"replaceOnce"|"replaceIgnoreCase"|"replaceOnceIgnoreCase" if args.len()>=3=>{
                let (Some(s),Some(search),Some(with))=(input.clone(),text(self,1)?,text(self,2)?)else{return Ok(Some(arg(args,0)?))};
                let limit=if m.name.contains("Once"){Some(1)}else if args.len()==4{usize::try_from(arg(args,3)?.int()?).ok()}else{None};
                let replaced=replace(&s,&search,&with,limit,m.name.ends_with("IgnoreCase"));
                self.string(replaced)?
            }
            "remove"|"removeIgnoreCase"=>{
                let (Some(s),Some(search))=(input,self.text_or_char(&m,1,args)?)else{return Ok(Some(arg(args,0)?))};
                self.string(replace(&s,&search,"",None,m.name=="removeIgnoreCase"))?
            }
            "capitalize"|"uncapitalize"=>{
                let Some(s)=input else{return Ok(Some(Null))};
                let mut chars=s.chars();
                let out=match chars.next(){
                    Some(c)=>(if m.name=="capitalize"{character::title(c)}else{character::lower(c)}).to_string()+chars.as_str(),
                    None=>s,
                };
                self.string(out)?
            }
            "upperCase"|"lowerCase"|"swapCase"|"reverse"|"trim"|"strip"|"deleteWhitespace"|"chop"|"chomp"|"normalizeSpace"=>{
                let out=input.map(|s|match m.name{
                    "upperCase"=>s.to_uppercase(),
                    "lowerCase"=>s.to_lowercase(),
                    "swapCase"=>s.chars().map(|c|if c.is_uppercase(){character::lower(c)}else{character::upper(c)}).collect(),
                    "reverse"=>s.chars().rev().collect(),
                    "trim"=>s.trim_matches(|c:char|c<=' ').to_owned(),
                    "deleteWhitespace"=>s.chars().filter(|c|!character::is_whitespace(*c)).collect(),
                    "chop"=>{let mut s=s;if s.ends_with("\r\n"){s.truncate(s.len()-2);}else{s.pop();}s}
                    "chomp"=>s.strip_suffix("\r\n").or_else(||s.strip_suffix('\n')).or_else(||s.strip_suffix('\r')).unwrap_or(&s).to_owned(),
                    "normalizeSpace"=>s.split(character::is_whitespace).filter(|p|!p.is_empty()).collect::<Vec<_>>().join(" "),
                    _=>s.trim_matches(character::is_whitespace).to_owned(),
                });
                result(self,out)?
            }
            "trimToEmpty"|"stripToEmpty"|"defaultString" if args.len()==1=>{
                let s=input.unwrap_or_default();
                self.string(if m.name=="defaultString"{s}else{s.trim_matches(|c:char|c<=' '||character::is_whitespace(c)).to_owned()})?
            }
            "trimToNull"|"stripToNull"=>{
                let s=input.map(|s|s.trim_matches(|c:char|c<=' '||character::is_whitespace(c)).to_owned()).filter(|s|!s.is_empty());
                result(self,s)?
            }
            "defaultString"|"defaultIfEmpty"|"defaultIfBlank"=>{
                let keep=match &input{None=>false,Some(s)=>match m.name{"defaultIfEmpty"=>!s.is_empty(),"defaultIfBlank"=>!blank(s),_=>true}};
                if keep{arg(args,0)?}else{arg(args,1)?}
            }
            "repeat"=>{
                let Some(s)=self.text_or_char(&m,0,args)? else{return Ok(Some(Null))};
                let (separator,count)=if args.len()==3{(text(self,1)?.unwrap_or_default(),arg(args,2)?.int()?)}else{(String::new(),arg(args,1)?.int()?)};
                let count=usize::try_from(count).unwrap_or(0);
                self.charge(s.len().saturating_add(separator.len()).saturating_mul(count))?;
                self.string(vec![s;count].join(&separator))?
            }
            "leftPad"|"rightPad"|"center"=>{
                let Some(s)=input else{return Ok(Some(Null))};
                let size=arg(args,1)?.int()?;
                let filler=if args.len()==3{self.text_or_char(&m,2,args)?.filter(|f|!f.is_empty()).unwrap_or_else(||" ".into())}else{" ".into()};
                self.charge(usize::try_from(size).unwrap_or(0))?;
                let out=if m.name=="center"{
                    let missing=usize::try_from(size).unwrap_or(0).saturating_sub(utf16_len(&s));
                    let left=pad(&s,i32::try_from(utf16_len(&s)+missing/2).unwrap_or(size),&filler,true);
                    pad(&left,size,&filler,false)
                }else{pad(&s,size,&filler,m.name=="leftPad")};
                self.string(out)?
            }
            "countMatches"=>{
                let (Some(s),Some(sub))=(input,self.text_or_char(&m,1,args)?)else{return Ok(Some(Int(0)))};
                Int(if sub.is_empty(){0}else{s.matches(&sub).count() as i32})
            }
            "substringBefore"|"substringAfter"|"substringBeforeLast"|"substringAfterLast"=>{
                let Some(s)=input else{return Ok(Some(Null))};
                let Some(sep)=self.text_or_char(&m,1,args)? else{
                    return Ok(Some(if m.name.starts_with("substringBefore"){arg(args,0)?}else{self.string("")?}));
                };
                let found=if m.name.ends_with("Last"){s.rfind(&sep)}else{s.find(&sep)};
                let out=match (m.name.starts_with("substringBefore"),found){
                    (true,Some(i))=>s[..i].to_owned(),
                    (true,None)=>s,
                    (false,Some(i))=>s[i+sep.len()..].to_owned(),
                    (false,None)=>String::new(),
                };
                self.string(out)?
            }
            "substringsBetween"=>{
                let (Some(s),Some(open),Some(close))=(input,text(self,1)?,text(self,2)?)else{return Ok(Some(Null))};
                if open.is_empty()||close.is_empty(){return Ok(Some(Null));}
                let mut rest=s.as_str();
                let mut parts=Vec::new();
                while let Some((_,tail))=rest.split_once(&open)&&let Some((part,next))=tail.split_once(&close){
                    parts.push(self.string(part)?);
                    rest=next;
                }
                if !s.is_empty()&&parts.is_empty(){Null}else{self.allocate(m.result(),Data::Values(parts))?}
            }
            "substringBetween"=>{
                let Some(s)=input else{return Ok(Some(Null))};
                let open=text(self,1)?;
                let close=if args.len()==3{text(self,2)?}else{open.clone()};
                let (Some(open),Some(close))=(open,close)else{return Ok(Some(Null))};
                let out=s.find(&open).and_then(|start|{
                    let from=start+open.len();
                    s[from..].find(&close).map(|end|s[from..from+end].to_owned())
                });
                result(self,out)?
            }
            "abbreviate" if args.len()==2=>{
                let Some(s)=input else{return Ok(Some(Null))};
                let width=usize::try_from(arg(args,1)?.int()?).unwrap_or(0);
                if width<4{return Err(crate::vm::Fault::new("java/lang/IllegalArgumentException","Minimum abbreviation width is 4"));}
                let out=if s.chars().count()<=width{s}else{s.chars().take(width-3).collect::<String>()+"..."};
                self.string(out)?
            }
            "join"=>{
                let source=arg(args,0)?;
                if source==Null{return Ok(Some(Null))}
                let items=if self.vm.heap.class(source)?.starts_with('['){self.vm.heap.values(source)?.into_owned()}else{self.iterable_items(source)?};
                let separator=if args.len()>=2{self.text_or_char(&m,1,args)?.unwrap_or_default()}else{String::new()};
                let mut parts=Vec::with_capacity(items.len());
                for item in items{parts.push(if item==Null{String::new()}else{self.describe(item,"")?});}
                self.string(parts.join(&separator))?
            }
            "split"=>{
                let Some(s)=input else{return Ok(Some(Null))};
                let separators=if args.len()>=2{self.text_or_char(&m,1,args)?}else{None};
                let parts:Vec<String>=match separators{
                    None=>s.split(character::is_whitespace).filter(|p|!p.is_empty()).map(str::to_owned).collect(),
                    Some(chars)=>s.split(|c|chars.contains(c)).filter(|p|!p.is_empty()).map(str::to_owned).collect(),
                };
                let values=parts.into_iter().map(|p|self.string(p)).collect::<Result<Vec<_>>>()?;
                self.allocate("[Ljava/lang/String;",crate::vm::Data::Values(values))?
            }
            "isNumeric"|"isAlpha"|"isAlphanumeric"|"isAlphaSpace"|"isNumericSpace"|"isWhitespace"|"isAllLowerCase"|"isAllUpperCase"=>{
                let Some(s)=input else{return Ok(Some(false.into()))};
                let test=|c:char|match m.name{
                    "isNumeric"=>c.is_numeric(),
                    "isAlpha"=>c.is_alphabetic(),
                    "isAlphanumeric"=>c.is_alphanumeric(),
                    "isAlphaSpace"=>c.is_alphabetic()||c==' ',
                    "isNumericSpace"=>c.is_numeric()||c==' ',
                    "isWhitespace"=>character::is_whitespace(c),
                    "isAllLowerCase"=>c.is_lowercase(),
                    _=>c.is_uppercase(),
                };
                let empty_ok=matches!(m.name,"isAlphaSpace"|"isNumericSpace"|"isWhitespace");
                ((empty_ok||!s.is_empty())&&s.chars().all(test)).into()
            }
            "length"=>Int(input.map_or(0,|s|utf16_len(&s) as i32)),
            "indexOf"|"lastIndexOf"=>{
                let (Some(s),Some(sub))=(input,self.text_or_char(&m,1,args)?)else{return Ok(Some(Int(-1)))};
                let found=if m.name=="indexOf"{s.find(&sub)}else{s.rfind(&sub)};
                Int(found.map_or(-1,|i|utf16_len(&s[..i]) as i32))
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
