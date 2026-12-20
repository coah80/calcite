use calcite_java_core::{character, uuid};

use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use super::arg;

pub(super) fn compare(a:Value,b:Value)->Option<std::cmp::Ordering>{
    let float=|n:f64|if n.is_nan(){f64::NAN}else{n};
    Some(match (a,b){
        (Value::Int(a),Value::Int(b))=>a.cmp(&b),
        (Value::Long(a),Value::Long(b))=>a.cmp(&b),
        (Value::Double(a),Value::Double(b))=>float(a).total_cmp(&float(b)),
        (Value::Float(a),Value::Float(b))=>float(a.into()).total_cmp(&float(b.into())),
        _=>return None,
    })
}

fn is_nan(value:Value)->bool{
    match value{Value::Float(f)=>f.is_nan(),Value::Double(d)=>d.is_nan(),_=>false}
}

pub(crate) fn clamp(value:Value,lower:Value,upper:Value)->Result<Value>{
    let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid clamp bounds");
    if is_nan(lower)||is_nan(upper)||compare(lower,upper).ok_or_else(invalid)?.is_gt(){return Err(invalid());}
    if let (Value::Long(n),Value::Int(min),Value::Int(max))=(value,lower,upper){
        return Ok(Value::Int(n.clamp(i64::from(min),i64::from(max)) as i32));
    }
    if is_nan(value){return Ok(value);}
    if compare(value,lower).ok_or_else(invalid)?.is_lt(){return Ok(lower);}
    if compare(value,upper).ok_or_else(invalid)?.is_gt(){return Ok(upper);}
    Ok(value)
}

pub fn is_number(class: &str) -> bool {
    matches!(class, "java/lang/Byte" | "java/lang/Short" | "java/lang/Long" | "java/lang/Integer"
        | "java/lang/Float" | "java/lang/Double" | "java/lang/Number")
}

pub(super) fn parse(ty: &str, value: &str, radix: u32) -> Result<Value> {
    let error = || Fault::new("java/lang/NumberFormatException", value);
    if !(2..=36).contains(&radix) { return Err(error()); }
    let number=||{
        let trimmed=value.trim_matches(|c:char|c<=' ');
        let token=trimmed.strip_prefix(['+','-']).unwrap_or(trimmed);
        if matches!(token,"NaN"|"Infinity"){return Ok(trimmed);}
        let number=trimmed.strip_suffix(['d','D','f','F']).unwrap_or(trimmed);
        if number.bytes().any(|c|!matches!(c,b'0'..=b'9'|b'+'|b'-'|b'.'|b'e'|b'E')){return Err(error());}
        Ok(number)
    };
    Ok(match ty {
        "java/lang/Boolean" => value.eq_ignore_ascii_case("true").into(),
        "java/lang/Double" => Value::Double(number()?.parse().map_err(|_| error())?),
        "java/lang/Float" => Value::Float(number()?.parse().map_err(|_| error())?),
        "java/lang/Long" => Value::Long(i64::from_str_radix(value, radix).map_err(|_| error())?),
        "java/lang/Byte" => Value::Int(i8::from_str_radix(value, radix).map_err(|_| error())? as i32),
        "java/lang/Short" => Value::Int(i16::from_str_radix(value, radix).map_err(|_| error())? as i32),
        _ => Value::Int(i32::from_str_radix(value, radix).map_err(|_| error())?),
    })
}

pub(crate) fn decode(class:&str,input:&str)->Result<Value>{
                let digits=input.strip_prefix(['-','+']).unwrap_or(input);
                let (radix,number)=if let Some(hex)=digits.strip_prefix("0x").or_else(||digits.strip_prefix("0X")).or_else(||digits.strip_prefix('#')){
                    (16,hex)
                }else if digits.starts_with('0')&&digits.len()>1{(8,&digits[1..])}else{(10,digits)};
                if number.starts_with(['+','-']){return Err(Fault::new("java/lang/NumberFormatException",input));}
                if input.starts_with('-'){parse(class,&format!("-{number}"),radix)}else{parse(class,number,radix)}
}

impl Execution<'_> {
    pub(super) fn integral_statistics(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Long,Int,Double,Null};
        let int=self.vm.heap.class(this)?=="java/util/IntSummaryStatistics";
        let empty=if int{(0,i64::from(i32::MAX),i64::from(i32::MIN),0)}else{(0,i64::MAX,i64::MIN,0)};
        let number=|v|if let Int(i)=v{Ok(i64::from(i))}else{v.long()};
        let read=|v,key|self.field(v,key).long();
        let (count,min,max,sum)=match m.name{
            "<init>" if args.is_empty()=>empty,
            "<init>"=>{
                let n=arg(args,0)?.long()?;
                let lo=number(arg(args,1)?)?;
                let hi=number(arg(args,2)?)?;
                if n<0||n>0&&lo>hi{return Err(Fault::new("java/lang/IllegalArgumentException","invalid summary statistics"));}
                if n==0{empty}else{(n,lo,hi,arg(args,3)?.long()?)}
            }
            "accept"|"combine"=>{
                let v=arg(args,0)?;
                let (n,lo,hi,total)=if m.name=="combine"{(read(v,"count")?,read(v,"min")?,read(v,"max")?,read(v,"sum")?)}else{
                    let x=number(v)?;
                    (1,x,x,x)
                };
                (read(this,"count")?.wrapping_add(n),read(this,"min")?.min(lo),read(this,"max")?.max(hi),read(this,"sum")?.wrapping_add(total))
            }
            "getAverage"=>{
                let n=read(this,"count")?;
                return Ok(Some(Double(if n>0{read(this,"sum")? as f64/n as f64}else{0.0})));
            }
            "getCount"|"getSum"|"getMin"|"getMax"=>{
                let value=read(this,&m.name[3..].to_ascii_lowercase())?;
                return Ok(Some(if m.result()=="I"{Int(value as i32)}else{Long(value)}));
            }
            _=>return Ok(None)
        };
        for (key,n) in [("count",count),("min",min),("max",max),("sum",sum)]{self.put(this,key,Long(n))?;}
        Ok(Some(Null))
    }

    pub(super) fn double_statistics(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Double,Long,Null};
        if m.name=="<init>"{
            let count=args.first().copied().unwrap_or(Long(0)).long()?;
            let (min,max,sum)=if count>0{(arg(args,1)?.double()?,arg(args,2)?.double()?,arg(args,3)?.double()?)}else{(f64::INFINITY,f64::NEG_INFINITY,0.0)};
            if count<0||count>0&&(min>max||min.is_nan()!=max.is_nan()||min.is_nan()!=sum.is_nan()){
                return Err(Fault::new("java/lang/IllegalArgumentException","invalid summary statistics"));
            }
            self.put(this,"count",Long(count))?;
            for (key,value) in [("min",min),("max",max),("sum",sum),("simple",sum),("correction",0.0)]{self.put(this,key,Double(value))?;}
            return Ok(Some(Null));
        }
        let count=self.field(this,"count").long()?;
        let mut sum=self.field(this,"sum").double()?;
        let mut correction=self.field(this,"correction").double()?;
        let simple=self.field(this,"simple").double()?;
        let total=if (sum-correction).is_nan()&&simple.is_infinite(){simple}else{sum-correction};
        Ok(Some(match m.name{
            "getCount"=>Long(count),
            "getSum"=>Double(total),
            "getAverage"=>Double(if count>0{total/count as f64}else{0.0}),
            "getMin"=>self.field(this,"min"),
            "getMax"=>self.field(this,"max"),
            "accept"|"combine"=>{
                let other=arg(args,0)?;
                let combine=m.name=="combine";
                let read=|key|if combine{self.field(other,key).double()}else{other.double()};
                let n=if combine{self.field(other,"count").long()?}else{1};
                let (min,max,naive)=(read("min")?,read("max")?,read("simple")?);
                for x in [Some(read("sum")?),if combine{Some(-read("correction")?)}else{None}].into_iter().flatten(){
                    let adjusted=x-correction;
                    let next=sum+adjusted;
                    correction=(next-sum)-adjusted;
                    sum=next;
                }
                self.put(this,"count",Long(count.wrapping_add(n)))?;
                self.put(this,"simple",Double(simple+naive))?;
                self.put(this,"sum",Double(sum))?;
                self.put(this,"correction",Double(correction))?;
                for (key,x,order) in [("min",min,std::cmp::Ordering::Less),("max",max,std::cmp::Ordering::Greater)]{
                    let previous=self.field(this,key).double()?;
                    if x.is_nan()||!previous.is_nan()&&x.total_cmp(&previous)==order{self.put(this,key,Double(x))?;}
                }
                Null
            }
            _=>return Ok(None),
        }))
    }

    pub fn id(&self, value: Value) -> Result<u128> {
        match self.object(value)?.data {
            Data::Id(id) => Ok(id),
            _ => Err(Fault::invalid("expected an identifier")),
        }
    }

    pub fn uuid(&mut self, id: u128) -> Result<Value> {
        self.allocate("java/util/UUID", Data::Id(id))
    }

    pub(super) fn uuid_method(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let value = match m.name {
            "<init>" => {
                let high = u128::from(first()?.long()? as u64) << 64;
                let low = u128::from(arg(args, 1)?.long()? as u64);
                self.object_mut(this)?.data = Data::Id(high | low);
                Value::Null
            }
            "randomUUID" => self.uuid(uuid::random_uuid().map_err(|e| Fault::invalid(e.to_string()))?)?,
            "nameUUIDFromBytes" => self.uuid(uuid::name_uuid_from_bytes(self.bytes(first()?)?))?,
            "fromString" => {
                let id = uuid::parse_uuid(self.text(first()?)?).map_err(|e| Fault::new("java/lang/IllegalArgumentException", e))?;
                self.uuid(id)?
            }
            "compareTo"=>{
                let parts=|id:u128|((id>>64) as i64,id as i64);
                Value::Int(parts(self.id(this)?).cmp(&parts(self.id(first()?)?)) as i32)
            }
            "getMostSignificantBits" => Value::Long((self.id(this)? >> 64) as i64),
            "getLeastSignificantBits" => Value::Long(self.id(this)? as i64),
            "version" => Value::Int(((self.id(this)? >> 76) & 15) as i32),
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn numbers(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Double, Float, Int, Long, Null};
        let first = || arg(args, 0);
        let second = || arg(args, 1);
        let unboxed = self.field(this, "value");
        let value = match m.name {
            "hashCode" if this==Null&&args.len()==1=>Int(self.component_hash(first()?,if m.class=="java/lang/Boolean"{"Z"}else{"I"})?),
            "compareTo"=>{
                let other=first()?;
                if self.vm.heap.class(other)?!=self.vm.heap.class(this)?{return Err(Fault::new("java/lang/ClassCastException","distinct number types"));}
                Int(compare(unboxed,self.field(other,"value")).ok_or_else(||Fault::invalid("non-numeric comparison"))? as i32)
            }
            "decode"=>self.boxed(m.class,decode(m.class,self.text(first()?)?)?)?,
            "getLong"|"getInteger"=>{
                if let Some(value)=self.text(first()?).ok().and_then(|key|self.virtual_property(key)).and_then(|s|decode(m.class,s).ok()){
                    self.boxed(m.class,value)?
                }else{
                    let fallback=args.get(1).copied().unwrap_or(Null);
                    if matches!(fallback,Int(_)|Long(_)){self.boxed(m.class,fallback)?}else{fallback}
                }
            }
            "<init>" | "valueOf" | "parseInt" | "parseLong" | "parseBoolean" | "parseDouble"
            | "parseFloat" | "parseShort" | "parseByte" => {
                let value = match first()? {
                    Null if m.class=="java/lang/Boolean" => false.into(),
                    Null=>return Err(Fault::new("java/lang/NumberFormatException","Cannot parse null string")),
                    Value::Ref(_) => {
                        let radix = args.get(1).map_or(Ok(10), |r| r.int())?;
                        parse(m.class, self.text(first()?)?, radix as u32)?
                    }
                    v => v,
                };
                match m.name {
                    "<init>" => {
                        self.put(this, "value", value)?;
                        Null
                    }
                    "valueOf" => self.boxed(m.class, value)?,
                    _ => value,
                }
            }
            "booleanValue" | "charValue" => unboxed,
            "intValue" => Int(if let Long(l) = unboxed { l as i32 } else { unboxed.number()? as i32 }),
            "byteValue"|"shortValue"=>{
                let value=match unboxed{
                    Int(n)=>n,
                    Long(n)=>n as i32,
                    Float(n)=>n as i32,
                    Double(n)=>n as i32,
                    _ if m.class=="java/lang/Number"=>self.virtual_call(this,"intValue","()I",&[])?.int()?,
                    _=>return Err(Fault::invalid("expected a number")),
                };
                Int(if m.name=="byteValue"{value as i8 as i32}else{value as i16 as i32})
            }
            "longValue" => if matches!(unboxed, Long(_)) { unboxed } else { Long(unboxed.number()? as i64) },
            "floatValue" => Float(unboxed.number()? as f32),
            "doubleValue" => Double(unboxed.number()?),
            "parseUnsignedInt"|"parseUnsignedLong"=>{
                let radix=args.get(1).map_or(Ok(10),|r|r.int())? as u32;
                let input=self.text(first()?)?;
                let invalid=||Fault::new("java/lang/NumberFormatException",input);
                if !(2..=36).contains(&radix){return Err(invalid())}
                if m.result()=="I"{Int(u32::from_str_radix(input,radix).map_err(|_|invalid())? as i32)}
                else{Long(u64::from_str_radix(input,radix).map_err(|_|invalid())? as i64)}
            }
            "toUnsignedInt"|"toUnsignedLong"=>{
                let n=unsigned(m.class,first()?)?;
                if m.result()=="I"{Int(n as i32)}else{Long(n as i64)}
            }
            "compareUnsigned"|"divideUnsigned"|"remainderUnsigned"=>{
                let (a,b)=(unsigned(m.class,first()?)?,unsigned(m.class,second()?)?);
                if m.name=="compareUnsigned"{Int(a.cmp(&b) as i32)}
                else if b==0{return Err(Fault::new("java/lang/ArithmeticException","/ by zero"))}
                else{
                    let result=if m.name=="divideUnsigned"{a/b}else{a%b};
                    if m.result()=="I"{Int(result as i32)}else{Long(result as i64)}
                }
            }
            "toUnsignedString"|"toOctalString"|"toBinaryString"|"toHexString"|"toString" if m.name!="toString"||args.len()==2=>{
                let radix=match m.name{
                    "toBinaryString"=>2,
                    "toOctalString"=>8,
                    "toHexString"=>16,
                    _=>args.get(1).map_or(Ok(10),|v|v.int())? as u32,
                };
                let number=if m.name=="toString"{match first()?{Long(n)=>i128::from(n),v=>i128::from(v.int()?)}}
                    else{i128::from(unsigned(m.class,first()?)?)};
                self.string(digits(number,radix))?
            }
            "toString" => {
                let text = self.describe(first()?, m.arguments().next().unwrap_or_default())?;
                self.string(text)?
            }
            "numberOfLeadingZeros" | "numberOfTrailingZeros" | "bitCount" | "signum" if m.result()=="I" => Int(match (m.name,first()?) {
                ("numberOfLeadingZeros", Long(n)) => n.leading_zeros() as i32,
                ("numberOfTrailingZeros", Long(n)) => n.trailing_zeros() as i32,
                ("bitCount", Long(n)) => n.count_ones() as i32,
                ("numberOfLeadingZeros", v) => v.int()?.leading_zeros() as i32,
                ("numberOfTrailingZeros", v) => v.int()?.trailing_zeros() as i32,
                ("bitCount", v) => v.int()?.count_ones() as i32,
                (_, Long(n)) => n.signum() as i32,
                (_, v) => v.int()?.signum(),
            }),
            "reverse" | "reverseBytes" | "highestOneBit" | "lowestOneBit" | "rotateLeft" | "rotateRight" => {
                let shift = args.get(1).map_or(Ok(0), |v| v.int())? as u32;
                match first()? {
                    Long(n) => Long(match m.name {
                        "reverse" => n.reverse_bits(),
                        "reverseBytes" => n.swap_bytes(),
                        "highestOneBit" => ((1u64 << 63) >> (n.leading_zeros() & 63)) as i64 & n,
                        "lowestOneBit" => n & n.wrapping_neg(),
                        "rotateLeft" => n.rotate_left(shift),
                        _ => n.rotate_right(shift),
                    }),
                    v => {
                        let n = v.int()?;
                        Int(match m.name {
                            "reverse" => n.reverse_bits(),
                            "reverseBytes" if m.result()=="S" => (n as i16).swap_bytes().into(),
                            "reverseBytes" if m.result()=="C" => (n as u16).swap_bytes().into(),
                            "reverseBytes" => n.swap_bytes(),
                            "highestOneBit" => ((1u32 << 31) >> (n.leading_zeros() & 31)) as i32 & n,
                            "lowestOneBit" => n & n.wrapping_neg(),
                            "rotateLeft" => n.rotate_left(shift),
                            _ => n.rotate_right(shift),
                        })
                    }
                }
            }
            "doubleToLongBits" | "doubleToRawLongBits" => Long(first()?.double()?.to_bits() as i64),
            "floatToIntBits" | "floatToRawIntBits" => Int(first()?.float()?.to_bits() as i32),
            "longBitsToDouble" => Double(f64::from_bits(first()?.long()? as u64)),
            "intBitsToFloat" => Float(f32::from_bits(first()?.int()? as u32)),
            "isNaN"|"isFinite"|"isInfinite"=>{
                let number=if this==Null{first()?}else{unboxed}.number()?;
                match m.name{"isNaN"=>number.is_nan(),"isFinite"=>number.is_finite(),_=>number.is_infinite()}.into()
            }
            "forDigit" => {
                let radix=second()?.int()? as u32;
                let n=first()?.int()? as u32;
                Int(if (2..=36).contains(&radix){char::from_digit(n,radix).map_or(0,|d| d as i32)}else{0})
            }
            "getNumericValue"=>{
                let code=first()?.int()?;
                let ch=char::from_u32(code as u32).unwrap_or(char::REPLACEMENT_CHARACTER);
                Int(character::digit(ch,36).map_or_else(||match code{
                    0x2160..=0x217f=>[1,2,3,4,5,6,7,8,9,10,11,12,50,100,500,1000][code as usize%16],
                    0x2460..=0x2473=>code-0x245f,
                    0xb2=>2,0xb3=>3,0xb9=>1,
                    _ if ch.is_numeric()=>-2,
                    _=>-1
                },|n|n as i32))
            }
            "digit" => {
                let radix = second()?.int()? as u32;
                let ch = char::from_u32(first()?.int()? as u32).unwrap_or(char::REPLACEMENT_CHARACTER);
                Int(character::digit(ch,radix).map_or(-1,|n|n as i32))
            }
            "codePointCount" | "offsetByCodePoints"=>{
                let source=first()?;
                let array=self.vm.heap.class(source)?=="[C";
                let units:Vec<u16>=if array{
                    self.vm.heap.values(source)?.iter().map(|v|v.int().map(|n|n as u16)).collect::<Result<_>>()?
                }else{self.text(source)?.encode_utf16().collect()};
                let invalid=||Fault::new("java/lang/IndexOutOfBoundsException","code point range");
                let start=second()?.int()? as usize;
                let amount=arg(args,2)?.int()?;
                let end=if array{start.checked_add(amount as usize).ok_or_else(invalid)?}else{amount as usize};
                if m.name=="codePointCount"{
                    Int(char::decode_utf16(units.get(start..end).ok_or_else(invalid)?.iter().copied()).count() as i32)
                }else{
                    let (min,max,mut i,step)=if array{(start,end,arg(args,3)?.int()? as usize,arg(args,4)?.int()?)}else{(0,units.len(),start,amount)};
                    if i<min||i>max||max>units.len(){return Err(invalid());}
                    for _ in 0..step.unsigned_abs(){
                        if step<0{
                            if i==min{return Err(invalid());}
                            i-=1;
                            if i>min&&(0xdc00..=0xdfff).contains(&units[i])&&(0xd800..=0xdbff).contains(&units[i-1]){i-=1;}
                        }else{
                            if i==max{return Err(invalid());}
                            i+=1;
                            if i<max&&(0xd800..=0xdbff).contains(&units[i-1])&&(0xdc00..=0xdfff).contains(&units[i]){i+=1;}
                        }
                    }
                    Int(i as i32)
                }
            }
            "codePointAt" | "codePointBefore" => {
                let data = first()?;
                let index = second()?.int()? as usize;
                let invalid = || Fault::new("java/lang/IndexOutOfBoundsException","code point index");
                let pairs = if self.vm.heap.class(data)? == "[C" {
                    let units = self.vm.heap.values(data)?;
                    let boundary = args.get(2).map(|v| v.int().map(|n| n as usize)).transpose()?;
                    let unit = |i| units.get(i).copied().and_then(|v: Value| v.int().ok()).map(|n|n as u16);
                    if m.name == "codePointAt" {
                        let end = boundary.unwrap_or(units.len());
                        if index >= end || end > units.len() { return Err(invalid()); }
                        (unit(index).ok_or_else(invalid)?, if index + 1 < end { unit(index+1) } else { None })
                    } else {
                        let start = boundary.unwrap_or(0);
                        if index <= start || index > units.len() { return Err(invalid()); }
                        (unit(index-1).ok_or_else(invalid)?,if index > start+1 { unit(index-2) } else { None })
                    }
                } else {
                    let units = self.text(data)?.encode_utf16().collect::<Vec<_>>();
                    if m.name == "codePointAt" { (*units.get(index).ok_or_else(invalid)?, units.get(index+1).copied()) }
                    else if index > 0 { (*units.get(index-1).ok_or_else(invalid)?,index.checked_sub(2).and_then(|i|units.get(i).copied())) }
                    else { return Err(invalid()); }
                };
                let (first, other) = pairs;
                let pair = other.map(|c| if m.name == "codePointAt" { [first,c] } else { [c,first] });
                Int(pair.and_then(|units| {
                    if (0xd800..=0xdbff).contains(&units[0]) && (0xdc00..=0xdfff).contains(&units[1]) {
                        char::decode_utf16(units).next()?.ok().map(|c| c as i32)
                    } else { None }
                }).unwrap_or(i32::from(first)))
            }
            "getName" if m.class=="java/lang/Character"=>{
                let code=first()?.int()?;
                if !(0..=0x10ffff).contains(&code){return Err(Fault::invalid("invalid Unicode code point"));}
                if let Some(name)=calcite_java_core::character_name(code as u32){self.string(name)?}else{Value::Null}
            }
            "codePointOf" if m.class=="java/lang/Character"=>{
                let code=calcite_java_core::code_point_of(self.text(first()?)?).ok_or_else(||Fault::invalid("unknown character name"))?;
                Int(code as i32)
            }
            "isHighSurrogate" => (0xd800..=0xdbff).contains(&first()?.int()?).into(),
            "isLowSurrogate" => (0xdc00..=0xdfff).contains(&first()?.int()?).into(),
            "isSurrogate" => (0xd800..=0xdfff).contains(&first()?.int()?).into(),
            "isBmpCodePoint"=>(0..=0xffff).contains(&first()?.int()?).into(),
            "highSurrogate"=>Int(((first()?.int()? as u32>>10)+0xd7c0) as u16 as i32),
            "lowSurrogate"=>Int((first()?.int()?&0x3ff)+0xdc00),
            "isJavaIdentifierStart"|"isJavaIdentifierPart"|"isUnicodeIdentifierStart"|"isUnicodeIdentifierPart"|"isIdentifierIgnorable"=>{
                let n=first()?.int()?;
                let category=char::from_u32(n as u32).map(|c|unicode_general_category::get_general_category(c).abbreviation()).unwrap_or("Cn");
                let ignorable=matches!(n,0..=8|14..=27|127..=159)||category=="Cf";
                let initial=matches!(category,"Lu"|"Ll"|"Lt"|"Lm"|"Lo"|"Nl")||m.name.starts_with("isJava")&&matches!(category,"Sc"|"Pc");
                if m.name=="isIdentifierIgnorable"{ignorable.into()}
                else{(initial||m.name.ends_with("Part")&&(ignorable||matches!(category,"Mn"|"Mc"|"Pc"|"Nd"))).into()}
            }
            "getType"=>{
                let n=first()?.int()?;
                let ty=if (0xd800..=0xdfff).contains(&n){19}else if let Some(c)=char::from_u32(n as u32){
                    let category=unicode_general_category::get_general_category(c).abbreviation();
                    ["Cn","Lu","Ll","Lt","Lm","Lo","Mn","Me","Mc","Nd","Nl","No","Zs","Zl","Zp","Cc","Cf","","Co","Cs","Pd","Ps","Pe","Pc","Po","Sm","Sc","Sk","So","Pi","Pf"].iter().position(|&s|s==category).unwrap_or_default() as i32
                }else{0};
                Int(ty)
            }
            "isSurrogatePair" => ((0xd800..=0xdbff).contains(&first()?.int()?) && (0xdc00..=0xdfff).contains(&second()?.int()?)).into(),
            "isSupplementaryCodePoint" => (0x10000..=0x10ffff).contains(&first()?.int()?).into(),
            "isValidCodePoint" => (0..=0x10ffff).contains(&first()?.int()?).into(),
            "charCount" => Int(if first()?.int()? >= 0x10000 { 2 } else { 1 }),
            "toCodePoint" => Int(((first()?.int()? - 0xd800) << 10) + second()?.int()? - 0xdc00 + 0x10000),
            "toChars" => {
                let ch = char::from_u32(first()?.int()? as u32)
                    .ok_or_else(|| Fault::new("java/lang/IllegalArgumentException","invalid code point"))?;
                let units = ch.encode_utf16(&mut [0;2]).iter().map(|&u| Int(i32::from(u))).collect::<Vec<_>>();
                if args.len() == 1 { self.allocate("[C",Data::Values(units))? }
                else {
                    let n = arg(args,2)?.int()? as usize;
                    self.vm.heap.values_mut(second()?)?.get_mut(n..n.saturating_add(units.len()))
                        .ok_or_else(|| Fault::new("java/lang/IndexOutOfBoundsException","toChars"))?.copy_from_slice(&units);
                    Int(units.len() as i32)
                }
            }
            "isUpperCase"|"isLowerCase"|"isAlphabetic"|"isSpaceChar"|"isISOControl"|"isDigit" | "isLetter" | "isLetterOrDigit" | "isWhitespace" | "toUpperCase" | "toTitleCase" | "isTitleCase" | "toLowerCase" => {
                let ch = char::from_u32(first()?.int()? as u32).unwrap_or(char::REPLACEMENT_CHARACTER);
                match m.name {
                    "isUpperCase"=>ch.is_uppercase().into(),
                    "isLowerCase"=>ch.is_lowercase().into(),
                    "isAlphabetic"=>ch.is_alphabetic().into(),
                    "isSpaceChar"=>character::is_space_char(ch).into(),
                    "isISOControl"=>ch.is_control().into(),
                    "isDigit"|"isLetter"|"isLetterOrDigit"|"isTitleCase" => {
                        let cat=unicode_general_category::get_general_category(ch).abbreviation();
                        match m.name {
                            "isDigit" => cat=="Nd",
                            "isLetter"=>cat.starts_with('L'),
                            "isTitleCase"=>cat=="Lt",
                            _=>cat.starts_with('L')||cat=="Nd",
                        }.into()
                    }
                    "isWhitespace" => character::is_whitespace(ch).into(),
                    "toUpperCase" => Int(character::upper(ch) as i32),
                    "toTitleCase" => Int(character::title(ch) as i32),
                    _ => Int(character::lower(ch) as i32),
                }
            }
            "toIntExact"|"addExact"|"subtractExact"|"multiplyExact"|"multiplyFull"|"divideExact"|
            "incrementExact"|"decrementExact"|"negateExact"|"absExact"|"floorDiv"|"floorMod"|"ceilDiv"|"ceilMod"=>{
                let as_integer=|v:Value|match v{Int(n)=>Ok(i128::from(n)),Long(n)=>Ok(i128::from(n)),_=>Err(Fault::invalid("expected integer"))};
                let a=as_integer(first()?)?;
                let b=args.get(1).copied().map(as_integer).transpose()?.unwrap_or(0);
                let n=match m.name{
                    "toIntExact"=>a,
                    "incrementExact"=>a+1,
                    "decrementExact"=>a-1,
                    "negateExact"=>-a,
                    "absExact"=>a.abs(),
                    "addExact"=>a+b,
                    "subtractExact"=>a-b,
                    "multiplyExact"|"multiplyFull"=>a*b,
                    _ if b==0=>return Err(Fault::new("java/lang/ArithmeticException","/ by zero")),
                    "divideExact"=>a/b,
                    _=>{
                        let adjust=if a%b==0{0}else if (a<0)==(b<0){i128::from(m.name.starts_with("ceil"))}
                            else{-i128::from(m.name.starts_with("floor"))};
                        let quotient=a/b+adjust;
                        let value=if m.name.ends_with("Div"){quotient}else{a-quotient*b};
                        if m.result()=="I"{i128::from(value as i32)}else{i128::from(value as i64)}
                    }
                };
                let overflow=|_|Fault::new("java/lang/ArithmeticException","integer overflow");
                if m.result()=="I"{Int(i32::try_from(n).map_err(overflow)?)}else{Long(i64::try_from(n).map_err(overflow)?)}
            }
            "abs" => match first()? {
                Int(n) => Int(n.wrapping_abs()),
                Long(n) => Long(n.wrapping_abs()),
                Float(n) => Float(n.abs()),
                n => Double(n.double()?.abs()),
            },
            "clamp"=>clamp(first()?,second()?,arg(args,2)?)?,
            "sum"=>first()?.sum(second()?)?,
            "min" | "max" | "compare" => {
                let order = compare(first()?,second()?).ok_or_else(||Fault::invalid("incompatible numeric types"))?;
                if m.name == "compare" { Int(order as i32) }
                else if is_nan(first()?) {first()?}
                else if is_nan(second()?) {second()?}
                else if (m.name == "min") == order.is_lt() { first()? } else { second()? }
            }
            "rint" => Double(first()?.double()?.round_ties_even()),
            "floor" => Double(first()?.double()?.floor()),
            "ceil" => Double(first()?.double()?.ceil()),
            "round" => match first()? {
                Float(n) => Int(calcite_java_core::number::round_float(n)),
                v => Long(calcite_java_core::number::round_double(v.double()?)),
            },
            "sqrt" => Double(first()?.double()?.sqrt()),
            "pow" => Double(first()?.double()?.powf(second()?.double()?)),
            "sin" => Double(first()?.double()?.sin()),
            "cos" => Double(first()?.double()?.cos()),
            "tan" => Double(first()?.double()?.tan()),
            "atan2" => Double(first()?.double()?.atan2(second()?.double()?)),
            "toRadians" => Double(first()?.double()?.to_radians()),
            "toDegrees" => Double(first()?.double()?.to_degrees()),
            "log" => Double(first()?.double()?.ln()),
            "log10"=>Double(first()?.double()?.log10()),
            "log1p"=>Double(first()?.double()?.ln_1p()),
            "exp"=>Double(first()?.double()?.exp()),
            "expm1"=>Double(first()?.double()?.exp_m1()),
            "asin"=>Double(first()?.double()?.asin()),
            "acos"=>Double(first()?.double()?.acos()),
            "atan"=>Double(first()?.double()?.atan()),
            "sinh"=>Double(first()?.double()?.sinh()),
            "cosh"=>Double(first()?.double()?.cosh()),
            "tanh"=>Double(first()?.double()?.tanh()),
            "hypot"=>Double(first()?.double()?.hypot(second()?.double()?)),
            "cbrt"=>Double(first()?.double()?.cbrt()),
            "ulp"=>match first()?{
                Float(v)=>{
                    let n=v.abs();
                    Float(if !n.is_finite(){n}else if n==f32::MAX{n-n.next_down()}else{n.next_up()-n})
                }
                value=>{
                    let n=value.double()?.abs();
                    Double(if !n.is_finite(){n}else if n==f64::MAX{n-n.next_down()}else{n.next_up()-n})
                }
            },
            "getExponent"=>match first()?{
                Float(v)=>Int(((v.to_bits()>>23)&255) as i32-127),
                value=>Int(((value.double()?.to_bits()>>52)&2047) as i32-1023),
            },
            "nextAfter"=>{
                let direction=second()?.double()?;
                match first()?{
                    Float(v)=>Float(if f64::from(v)<direction{v.next_up()}else if f64::from(v)>direction{v.next_down()}else if v.is_nan(){v}else{direction as f32}),
                    value=>{
                        let n=value.double()?;
                        Double(if n<direction{n.next_up()}else if n>direction{n.next_down()}else if n.is_nan(){n}else{direction})
                    }
                }
            }
            "nextUp"=>match first()?{Float(f)=>Float(f.next_up()),v=>Double(v.double()?.next_up())},
            "nextDown"=>match first()?{Float(f)=>Float(f.next_down()),v=>Double(v.double()?.next_down())},
            "copySign"=>match first()?{Float(f)=>Float(f.copysign(second()?.float()?)),v=>Double(v.double()?.copysign(second()?.double()?))},
            "signum"=>match first()?{
                Float(f)=>Float(if f==0.||f.is_nan(){f}else{f.signum()}),
                v=>{let f=v.double()?;Double(if f==0.||f.is_nan(){f}else{f.signum()})}
            },
            "random" => Double(random_unit()?),
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}

fn unsigned(class:&str,value:Value)->Result<u64>{
    Ok(match class{
        "java/lang/Byte"=>u64::from(value.int()? as u8),
        "java/lang/Short"=>u64::from(value.int()? as u16),
        "java/lang/Long"=>value.long()? as u64,
        _=>u64::from(value.int()? as u32),
    })
}

fn digits(value:i128,radix:u32)->String{
    let radix=if (2..=36).contains(&radix){radix}else{10};
    let mut n=value.unsigned_abs();
    let mut chars=Vec::new();
    loop{
        chars.push(char::from_digit((n%u128::from(radix)) as u32,radix).unwrap());
        n/=u128::from(radix);
        if n==0{break}
    }
    if value<0{chars.push('-')}
    chars.into_iter().rev().collect()
}

pub(crate) fn random_unit() -> Result<f64> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|e| Fault::invalid(e.to_string()))?;
    Ok((u64::from_ne_bytes(bytes) >> 11) as f64 / (1u64 << 53) as f64)
}
