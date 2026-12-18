use super::arg;
use crate::vm::{Data,Execution, Fault, Member,Result, Value};

pub(super) const ITERATOR:&str="java/text/AttributedCharacterIterator";
pub(super) const FIELD:&str="java/text/MessageFormat$Field";

fn invalid() -> Fault {
    Fault::new("java/util/IllegalFormatException","invalid format specifier")
}

fn number(source: &mut &str) -> Result<Option<usize>> {
    let digits = source.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 { return Ok(None); }
    let n = source[..digits].parse().map_err(|_| invalid())?;
    if n > 65_536 { return Err(invalid()); }
    *source = &source[digits..];
    Ok(Some(n))
}

impl Execution<'_> {
    pub(super) fn message_format(&mut self, pattern: Value, args: Value, attributed:bool) -> Result<Value> {
        let mut runs=Vec::new();
        let mut offset=0;
        let mut cursor=0;
        let mut result=String::new();
        let source=self.text(pattern)?.to_owned();
        let values=if args==Value::Null{Vec::new()}else{self.vm.heap.values(args)?.to_vec()};
        let mut rest=source.as_str();
        let mut quoted=false;
        while let Some(c)=rest.chars().next(){
            rest=&rest[c.len_utf8()..];
            match c {
                '\''=>if let Some(tail)=rest.strip_prefix('\''){result.push('\'');rest=tail;}else{quoted=!quoted;},
                '{' if !quoted=>{
                    let (spec,after)=rest.split_once('}').ok_or_else(invalid)?;
                    rest=after;
                    let mut parts=spec.splitn(3,',');
                    let index=parts.next().unwrap_or_default().trim().parse::<usize>().map_err(|_|invalid())?;
                    if let Some(&value)=values.get(index){
                        let mut text=self.describe(value,"")?;
                        if value!=Value::Null&&let Some(format)=parts.next(){
                            match format.trim(){
                                "number"=>{
                                    if let Ok(number)=text.parse::<f64>(){
                                        text=match parts.next().map(str::trim){
                                            Some("integer")=>format!("{number:.0}"),
                                            Some("percent")=>format!("{:.0}%",100.0*number),
                                            _=>number.to_string()
                                        };
                                    }
                                }
                                ""=>{}
                                _=>return Err(invalid())
                            }
                        }
                        if attributed&&!text.is_empty() {
                            offset+=result[cursor..].encode_utf16().count();
                            let end=offset+text.encode_utf16().count();
                            runs.extend([Value::Int(offset as i32),Value::Int(end as i32),Value::Int(index as i32)]);
                            offset=end;
                            cursor=result.len()+text.len();
                        }
                        result.push_str(&text);
                    }else{result.push_str(&format!("{{{index}}}"));}
                }
                _=>result.push(c),
            }
            if result.len()>4<<20{return Err(Fault::invalid("formatted text too large"));}
        }
        if !attributed{return self.string(result);}
        let end=result.encode_utf16().count() as i32;
        let value=self.allocate(ITERATOR,Data::Values(runs))?;
        let text=self.string(result)?;
        self.put(value,"text",text)?;
        self.put(value,"index",Value::Int(0))?;
        self.put(value,"end",Value::Int(end))?;
        Ok(value)
    }

    pub(super) fn attributed_iterator(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let index=self.field(this,"index").int()?;
        let end=self.field(this,"end").int()?;
        let mut start=0;
        let mut limit=end;
        let mut argument=None;
        for run in self.vm.heap.values(this)?.chunks_exact(3) {
            let left=run[0].int()?;
            let right=run[1].int()?;
            if index<left{limit=left;break;}
            if index<right{start=left;limit=right;argument=Some(run[2]);break;}
            start=right;
        }
        let result=match m.name {
            "getBeginIndex"=>Int(0),
            "getEndIndex"=>Int(end),
            "getIndex"=>Int(index),
            "getRunStart"=>Int(if index==end{end}else{start}),
            "getRunLimit"=>Int(limit),
            "getAttribute"|"getAttributes"|"getAllAttributeKeys"=>{
                let key=self.named(FIELD,"ARGUMENT")?;
                let value=if let Some(n)=argument{self.boxed("java/lang/Integer",n)?}else{Null};
                match m.name {
                    "getAttribute"=>if arg(args,0)?==key{value}else{Null},
                    "getAllAttributeKeys"=>self.set(if self.vm.heap.values(this)?.is_empty(){Vec::new()}else{vec![key]})?,
                    _=>self.allocate("java/util/HashMap",Data::Map(if value==Null{Vec::new()}else{vec![(key,value)]}))?
                }
            }
            "setIndex"|"current"|"first"|"last"|"next"|"previous"=>{
                let next=match m.name {
                    "first"=>0,
                    "last"=>(end-1).max(0),
                    "next"=>(index+1).min(end),
                    "previous" if index==0=>return Ok(Some(Int(65535))),
                    "previous"=>index-1,
                    "setIndex"=>arg(args,0)?.int()?,
                    _=>index
                };
                if !(0..=end).contains(&next){return Err(Fault::new("java/lang/IllegalArgumentException","character index outside text"));}
                self.put(this,"index",Int(next))?;
                let unit=self.text(self.field(this,"text"))?.encode_utf16().nth(next as usize).unwrap_or(65535);
                Int(i32::from(unit))
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(crate) fn string_format(&mut self, mut format: &str, values: &[Value]) -> Result<Value> {
        let mut result = String::new();
        let mut next = 0;
        let mut previous = 0;
        while let Some((text,mut tail)) = format.split_once('%') {
            result.push_str(text);
            let mut index = None;
            let mut rest = tail;
            if let Some(n) = number(&mut rest)? && let Some(after) = rest.strip_prefix('$') {
                index = Some(n.checked_sub(1).ok_or_else(invalid)?);
                tail = after;
            }
            let n = tail.bytes().take_while(|ch| b"-#+ 0,(<".contains(ch)).count();
            let (flags,rest) = tail.split_at(n);
            tail = rest;
            let width = number(&mut tail)?.unwrap_or_default();
            let precision = if let Some(rest) = tail.strip_prefix('.') {
                tail = rest;
                Some(number(&mut tail)?.ok_or_else(invalid)?)
            } else { None };
            let spec = tail.chars().next().ok_or_else(invalid)?;
            format = &tail[spec.len_utf8()..];
            match spec {
                '%' => { result.push('%'); continue; }
                'n' => { result.push('\n'); continue; }
                _ => (),
            }
            let i = if flags.contains('<') { previous } else if let Some(i) = index { i }
                else { next += 1; next - 1 };
            previous = i;
            let input = arg(values,i)?;
            let inner = if matches!(input,Value::Ref(_)) { self.field(input,"value") } else { input };
            let date_spec = if matches!(spec,'t'|'T') {
                let suffix=format.chars().next().ok_or_else(invalid)?;
                format=&format[suffix.len_utf8()..];
                Some(suffix)
            }else{None};
            let mut text = match spec.to_ascii_lowercase() {
                'b' => (input != Value::Null && (self.vm.heap.class(input).ok() != Some("java/lang/Boolean") || inner.truth())).to_string(),
                _ if input == Value::Null => "null".into(),
                't' => {
                    let date=if let Value::Long(ms)=inner{self.date_value("java/util/Date",ms)?}else{input};
                    let time=self.zoned(date,Value::Null)?;
                    let pattern=match date_spec.ok_or_else(invalid)? {
                        'H'=>"%H",'I'=>"%I",'k'=>"%-H",'l'=>"%-I",'M'=>"%M",'S'=>"%S",
                        'L'=>"%3f",'N'=>"%9f",'p'=>"%P",'z'=>"%z",'Z'=>"%Z",
                        's'=>"%s",'Q'=>"",
                        'B'=>"%B",'b'|'h'=>"%b",'A'=>"%A",'a'=>"%a",'C'=>"%C",'Y'=>"%Y",
                        'y'=>"%y",'j'=>"%j",'m'=>"%m",'d'=>"%d",'e'=>"%-d",
                        'R'=>"%H:%M",'T'=>"%T",'r'=>"%I:%M:%S %p",'D'=>"%D",'F'=>"%F",
                        'c'=>"%a %b %d %T %Z %Y",_=>return Err(invalid())
                    };
                    if pattern.is_empty(){time.timestamp().as_millisecond().to_string()}else{jiff::fmt::strtime::format(pattern,&time).map_err(|_|invalid())?}
                }
                's' => {
                    let text = self.describe(input,"")?;
                    if let Some(n) = precision { text.chars().take(n).collect() } else { text }
                }
                'c' => char::from_u32(inner.int()? as u32).ok_or_else(invalid)?.to_string(),
                spec @ ('d' | 'o' | 'x') if self.vm.heap.class(input).ok()==Some(super::decimal::INTEGER) => {
                    let radix = match spec { 'o' => 8, 'x' => 16, _ => 10 };
                    let digits = self.virtual_call(input,"toString","(I)Ljava/lang/String;",&[Value::Int(radix)])?;
                    self.text(digits)?.to_owned()
                }
                'd' => self.describe(inner,"")?,
                'o' => match inner { Value::Long(v) => format!("{v:o}"), _ => format!("{:o}",inner.int()?) },
                'x' => match inner { Value::Long(v) => format!("{v:x}"), _ => format!("{:x}",inner.int()?) },
                'h' => format!("{:x}", self.virtual_call(input, "hashCode", "()I", &[])?.int()?),
                'e' => format!("{:.*e}", precision.unwrap_or(6), inner.number()?),
                'f' if self.vm.heap.class(input).ok()==Some(super::decimal::DECIMAL)=>super::decimal::fixed_decimal(self.text(input)?,precision.unwrap_or(6))?,
                'f' => calcite_java_core::number::format_fixed(inner.number()?, precision.unwrap_or(6)),
                _ => return Err(invalid()),
            };
            if spec.is_ascii_uppercase() { text = text.to_uppercase(); }
            if matches!(spec, 'd' | 'f' | 'e' | 'E') {
                if flags.contains(',') {
                    let offset = usize::from(text.starts_with('-'));
                    let end = text.find('.').unwrap_or(text.len());
                    if text.is_ascii() {
                        for pos in (offset+1..end).rev().skip(2).step_by(3) { text.insert(pos,','); }
                    }
                }
                if !text.starts_with('-') {
                    if flags.contains('+') { text.insert(0,'+'); }
                    else if flags.contains(' ') { text.insert(0,' '); }
                }
            }
            let count = width.saturating_sub(text.encode_utf16().count());
            if flags.contains('-') {
                result.push_str(&text);
                result.extend(std::iter::repeat_n(' ',count));
            } else {
                if flags.contains('0') && text.starts_with(['-', '+']) { result.push(text.remove(0)); }
                result.extend(std::iter::repeat_n(if flags.contains('0') { '0' } else { ' ' },count));
                result.push_str(&text);
            }
            if result.len() > 4 << 20 { return Err(Fault::invalid("formatted text too large")); }
        }
        result.push_str(format);
        self.string(result)
    }
}
