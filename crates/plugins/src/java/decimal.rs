use std::num::NonZeroU64;

use bigdecimal::{BigDecimal,RoundingMode,ToPrimitive,Zero,FromPrimitive};
use bigdecimal::num_bigint::{BigInt,Sign};

use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const DECIMAL:&str="java/math/BigDecimal";
pub(super) const INTEGER:&str="java/math/BigInteger";
pub(super) const CONTEXT:&str="java/math/MathContext";
pub(super) const ROUNDING:&str="java/math/RoundingMode";
pub(crate) const MODES:[&str;8]=["UP","DOWN","CEILING","FLOOR","HALF_UP","HALF_DOWN","HALF_EVEN","UNNECESSARY"];
const LIMIT:i64=4096;

pub(super) fn is_numeric(ty:&str)->bool{matches!(ty,DECIMAL|INTEGER)}

fn arithmetic(reason:&str)->Fault{Fault::new("java/lang/ArithmeticException",reason)}

fn checked_scale(scale:i64)->Result<i64>{
    if scale.unsigned_abs()>LIMIT as u64{return Err(arithmetic("scale exceeds plugin limits"));}
    Ok(scale)
}

fn parse(input:&str)->Result<BigDecimal>{
    if input.len()>LIMIT as usize*2||input.contains('_'){return Err(arithmetic("invalid decimal"));}
    let number=input.parse::<BigDecimal>().map_err(|_|Fault::new("java/lang/NumberFormatException",input))?;
    checked_scale(number.fractional_digit_count())?;
    Ok(number)
}

fn low_bits(value:&BigInt)->i64{
    let raw=value.iter_u64_digits().next().unwrap_or(0) as i64;
    if value.sign()==Sign::Minus{raw.wrapping_neg()}else{raw}
}

fn sign_bits(value:&BigInt)->BigInt{
    if value.sign()==Sign::Minus{!value}else{value.clone()}
}

fn bytes_number(data:&[u8],sign:Option<i32>,range:&[Value])->Result<BigDecimal>{
    let data=if range.is_empty(){data}else{
        let offset=arg(range,0)?.int()? as usize;
        let len=arg(range,1)?.int()? as usize;
        data.get(offset..offset.saturating_add(len)).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid integer slice"))?
    };
    if data.len()>LIMIT as usize{return Err(arithmetic("integer exceeds plugin limits"));}
    let invalid=||Fault::new("java/lang/NumberFormatException","invalid integer representation");
    Ok(BigDecimal::from(match sign{
        None if data.is_empty()=>return Err(invalid()),
        None=>BigInt::from_signed_bytes_be(data),
        Some(sign)=>{
            let sign=match sign{
                -1=>Sign::Minus,1=>Sign::Plus,0 if data.iter().all(|&b|b==0)=>Sign::NoSign,
                _=>return Err(invalid()),
            };
            BigInt::from_bytes_be(sign,data)
        }
    }))
}

fn mode(name:&str)->Result<RoundingMode>{
    Ok(match name{
        "DOWN"|"UNNECESSARY"=>RoundingMode::Down,"UP"=>RoundingMode::Up,
        "HALF_UP"=>RoundingMode::HalfUp,"HALF_DOWN"=>RoundingMode::HalfDown,"HALF_EVEN"=>RoundingMode::HalfEven,
        "CEILING"=>RoundingMode::Ceiling,"FLOOR"=>RoundingMode::Floor,
        _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid rounding mode")),
    })
}

fn rounded(value:BigDecimal,scale:i64,round:&str)->Result<BigDecimal>{
    let output=value.with_scale_round(checked_scale(scale)?,mode(round)?);
    if round=="UNNECESSARY" && value!=output{return Err(arithmetic("rounding necessary"));}
    Ok(output)
}

fn number_text(n:&BigDecimal)->Result<String>{
    let scale=checked_scale(n.fractional_digit_count())?;
    let precision=n.digits() as i64;
    if precision>LIMIT{return Err(arithmetic("decimal exceeds plugin limits"));}
    let exponent=precision-scale-1;
    if scale>=0&&exponent>=-6{return Ok(n.to_plain_string());}
    let (integer,_)=n.as_bigint_and_scale();
    let mut text=integer.to_string();
    if precision>1{text.insert(usize::from(text.starts_with('-'))+1,'.');}
    Ok(format!("{text}E{exponent:+}"))
}

pub(super) fn fixed_decimal(text:&str,precision:usize)->Result<String>{
    Ok(rounded(parse(text)?,precision as i64,"HALF_UP")?.to_plain_string())
}

impl Execution<'_>{
    pub(super) fn decimal_field(&mut self,field:Member<'_>)->Result<Option<Value>>{
        let result=match (field.class,field.name){
            (CONTEXT,"DECIMAL32"|"DECIMAL64"|"DECIMAL128"|"UNLIMITED")=>{
                let ctx=self.named(CONTEXT,field.name)?;
                let digits=match field.name{"DECIMAL32"=>7,"DECIMAL64"=>16,"DECIMAL128"=>34,_=>0};
                let round=self.enum_value(ROUNDING,if digits==0{"HALF_UP"}else{"HALF_EVEN"})?;
                self.put(ctx,"precision",Value::Int(digits))?;
                self.put(ctx,"round",round)?;
                ctx
            }
            (_,name @ ("ZERO"|"ONE"|"TEN"|"TWO"))=>self.named(field.class,match name{"ONE"=>"1","TEN"=>"10","TWO"=>"2",_=>"0"})?,
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    fn rounded_number(&self,n:BigDecimal,context:Value)->Result<BigDecimal>{
        if self.vm.heap.class(context).ok()!=Some(CONTEXT){return Ok(n);}
        let count=self.field(context,"precision").int()?;
        let Some(precision)=NonZeroU64::new(count as u64)else{return Ok(n)};
        if precision.get()>LIMIT as u64{return Err(arithmetic("precision exceeds plugin limits"));}
        if n.digits()<=precision.get(){return Ok(n);}
        let name=self.text(self.field(context,"round"))?;
        let rounded=n.with_precision_round(precision,mode(name)?);
        if name=="UNNECESSARY"&&rounded!=n{return Err(arithmetic("rounding necessary"));}
        Ok(rounded)
    }

    pub(super) fn decimal_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null,Float,Double};
        let first=||arg(args,0);
        let context=args.last().copied().unwrap_or_default();
        let class=self.vm.heap.class(this).unwrap_or(m.class).to_owned();
        let value=match (m.class,m.name) {
            (ROUNDING,"valueOf")=>{
                let name=if let Int(index)=first()?{*MODES.get(index as usize).ok_or_else(||arithmetic("bad rounding mode"))?}
                    else{ self.text(first()?)? }.to_owned();
                mode(&name)?;
                self.enum_value(ROUNDING,&name)?
            }
            (ROUNDING,"ordinal")=>Int(MODES.iter().position(|&s|Some(s)==self.text(this).ok()).unwrap_or(0) as i32),
            (ROUNDING,"name"|"toString")=>self.string(self.text(this)?.to_owned())?,
            (ROUNDING,"values")=>{
                let values=MODES.into_iter().map(|s|self.enum_value(ROUNDING,s)).collect::<Result<_>>()?;
                self.allocate("[Ljava/math/RoundingMode;",Data::Values(values))?
            }
            (CONTEXT,"<init>")=>{
                let n=first()?.int()?;
                if !(0..=LIMIT as i32).contains(&n){return Err(arithmetic("invalid precision"));}
                let round=match args.get(1){Some(&value)=>value,None=>self.enum_value(ROUNDING,"HALF_UP")?};
                self.put(this,"precision",Int(n))?;
                self.put(this,"round",round)?;
                Null
            }
            (CONTEXT,"getRoundingMode")=>self.field(this,"round"),
            (CONTEXT,"getPrecision")=>self.field(this,"precision"),
            (CONTEXT|ROUNDING,_)=>return Ok(None),
            (INTEGER,"<init>") if m.descriptor=="(ILjava/util/Random;)V"=>{
                let bits=first()?.int()?;
                if bits<0{return Err(Fault::new("java/lang/IllegalArgumentException","numBits must be non-negative"));}
                if i64::from(bits)>LIMIT*3{return Err(arithmetic("integer exceeds plugin limits"));}
                let count=(bits as usize).div_ceil(8);
                let random=self.allocate("[B",Data::Bytes(vec![0;count]))?;
                self.virtual_call(arg(args,1)?,"nextBytes","([B)V",&[random])?;
                let mut bytes=self.bytes(random)?.to_vec();
                if let Some(head)=bytes.first_mut(){*head&=((1u16<<(8-(count*8-bits as usize)))-1) as u8;}
                let text=number_text(&BigDecimal::from(BigInt::from_bytes_be(Sign::Plus,&bytes)))?;
                self.object_mut(this)?.data=Data::Text(text);
                Null
            }
            (_,"<init>"|"valueOf")=>{
                let mut n=match first()?{
                    Int(sign) if m.class==INTEGER&&m.descriptor.starts_with("(I[B")=>bytes_number(self.bytes(arg(args,1)?)?,Some(sign),&args[2..])?,
                    Int(n) if m.class==DECIMAL=>BigDecimal::from(n),
                    Long(n)=>BigDecimal::from(n),
                    Double(n) if m.name=="valueOf"=>parse(&self.describe(Double(n),"D")?)?,
                    Double(n)=>BigDecimal::from_f64(n).ok_or_else(||arithmetic("not finite"))?,
                    v if m.class==INTEGER && self.vm.heap.class(v)?=="[B"=>bytes_number(self.bytes(v)?,None,&args[1..])?,
                    v if m.class==INTEGER=>{
                        let base=args.get(1).map_or(Ok(10),|v|v.int())? as u32;
                        let input=self.text(v)?;
                        if !(2..=36).contains(&base)||input.len()>LIMIT as usize{return Err(arithmetic("bad integer"));}
                        BigDecimal::from(BigInt::parse_bytes(input.as_bytes(),base).ok_or_else(||Fault::new("java/lang/NumberFormatException",input))?)
                    }
                    v=>parse(self.text(v)?)?,
                };
                if m.class==DECIMAL&&let Some(&Int(scale))=args.get(1){
                    n=BigDecimal::new(n.into_bigint_and_scale().0,checked_scale(i64::from(scale))?);
                }
                let text=number_text(&self.rounded_number(n,context)?)?;
                if this==Null{self.allocate(m.class,Data::Text(text))?}
                else{self.object_mut(this)?.data=Data::Text(text);Null}
            }
            (_,name)=>{
                let n=parse(self.text(this)?)?;
                self.charge(n.digits() as usize/8)?;
                let read=||parse(self.text(first()?)?);
                if name=="equals"{return Ok(Some(self.equal(this,first()?).into()));}
                let answer=match name{
                    "toString" if class==INTEGER&&!args.is_empty()=>{
                        let radix=first()?.int()? as u32;
                        let radix=if (2..=36).contains(&radix){radix}else{10};
                        return self.string(n.into_bigint_and_scale().0.to_str_radix(radix)).map(Some);
                    }
                    "toString"=>return self.string(self.text(this)?.to_owned()).map(Some),
                    "toPlainString"=>return self.string(n.to_plain_string()).map(Some),
                    "bitLength"|"bitCount"|"getLowestSetBit" if class==INTEGER=>{
                        let (a,_)=n.as_bigint_and_scale();
                        let count=match name{
                            "bitLength"=>sign_bits(&a).bits() as i32,
                            "bitCount"=>sign_bits(&a).iter_u32_digits().map(|v|v.count_ones() as i32).sum(),
                            _=>a.trailing_zeros().map_or(-1,|v|v as i32),
                        };
                        return Ok(Some(Int(count)));
                    }
                    "toByteArray" if class==INTEGER=>{
                        return self.allocate("[B",Data::Bytes(n.as_bigint_and_scale().0.to_signed_bytes_be())).map(Some);
                    }
                    "testBit"|"clearBit"|"setBit"|"flipBit" if class==INTEGER=>{
                        let bit=u64::try_from(first()?.int()?).map_err(|_|arithmetic("negative bit index"))?;
                        let mut a=n.into_bigint_and_scale().0;
                        if name=="testBit"{return Ok(Some(a.bit(bit).into()));}
                        if bit>LIMIT as u64*4{return Err(arithmetic("invalid bit index"));}
                        a.set_bit(bit,name=="setBit"||name=="flipBit"&&!a.bit(bit));
                        BigDecimal::from(a)
                    }
                    "shiftLeft"|"shiftRight" if class==INTEGER=>{
                        let count=i64::from(first()?.int()?)*if name=="shiftLeft"{1}else{-1};
                        let a=n.into_bigint_and_scale().0;
                        if count>LIMIT*4{return Err(arithmetic("invalid shift distance"));}
                        BigDecimal::from(if count>=0{a<<count as usize}else{a>>(-count).min(LIMIT*4) as usize})
                    }
                    "modPow" if class==INTEGER=>{
                        let mut base=n.into_bigint_and_scale().0;
                        let mut exponent=read()?.into_bigint_and_scale().0;
                        let modulus=parse(self.text(arg(args,1)?)?)?.into_bigint_and_scale().0;
                        if modulus.sign()!=Sign::Plus{return Err(arithmetic("non-positive modulus"));}
                        let words=modulus.bits().div_ceil(64) as usize;
                        self.charge(words.saturating_mul(words).saturating_mul(exponent.bits().max(1) as usize))?;
                        if exponent.sign()==Sign::Minus{
                            base=base.modinv(&modulus).ok_or_else(||arithmetic("integer not invertible"))?;
                            exponent=-exponent;
                        }
                        BigDecimal::from(base.modpow(&exponent,&modulus))
                    }
                    "not" if class==INTEGER=>BigDecimal::from(!n.into_bigint_and_scale().0),
                    "and"|"or"|"xor"|"andNot"|"mod" if class==INTEGER=>{
                        let a=n.into_bigint_and_scale().0;
                        let b=read()?.into_bigint_and_scale().0;
                        BigDecimal::from(match name{
                            "and"=>a&b,"or"=>a|b,"xor"=>a^b,"andNot"=>a&!b,
                            _ if b.sign()!=Sign::Plus=>return Err(arithmetic("non-positive modulus")),
                            _=>{let v=a%&b;if v.sign()==Sign::Minus{v+b}else{v}}
                        })
                    }
                    "hashCode"=>{
                        let (coefficient,scale)=n.as_bigint_and_scale();
                        let magnitude=coefficient.iter_u32_digits().rev().fold(0i32,|hash,digit|hash.wrapping_mul(31).wrapping_add(digit as i32));
                        let hash=if coefficient.sign()==Sign::Minus{magnitude.wrapping_neg()}else{magnitude};
                        return Ok(Some(Int(if class==DECIMAL{hash.wrapping_mul(31).wrapping_add(scale as i32)}else{hash})));
                    }
                    "scale"=>return Ok(Some(Int(n.fractional_digit_count() as i32))),
                    "precision"=>return Ok(Some(Int(n.digits() as i32))),
                    "compareTo"=>return Ok(Some(Int(n.cmp(&read()?) as i32))),
                    "signum"=>return Ok(Some(Int(n.cmp(&BigDecimal::zero()) as i32))),
                    "doubleValue"=>return Ok(Some(Double(n.to_f64().ok_or_else(||arithmetic("out of range"))?))),
                    "floatValue"=>return Ok(Some(Float(n.to_f32().ok_or_else(||arithmetic("out of range"))?))),
                    "intValue"|"intValueExact"|"longValue"|"longValueExact"|"shortValue"|"byteValue"=>{
                        let integer=n.with_scale(0);
                        if name.ends_with("Exact")&&integer!=n{return Err(arithmetic("rounding necessary"));}
                        let value=match integer.to_i64(){
                            Some(value)=>value,
                            None if name.ends_with("Exact")=>return Err(arithmetic("integer overflow")),
                            None=>low_bits(&integer.as_bigint_and_scale().0),
                        };
                        return Ok(Some(match name {
                            "intValueExact"=>Int(i32::try_from(value).map_err(|_|arithmetic("integer overflow"))?),
                            "longValue"|"longValueExact"=>Long(value),
                            "shortValue"=>Int(value as i16 as i32),
                            "byteValue"=>Int(value as i8 as i32),
                            _=>Int(value as i32),
                        }));
                    }
                    "toBigInteger"|"unscaledValue"=>{
                        let integer=if name=="unscaledValue"{n.into_bigint_and_scale().0}else{n.with_scale(0).into_bigint_and_scale().0};
                        return self.allocate(INTEGER,Data::Text(integer.to_string())).map(Some);
                    }
                    "add"=>n+read()?,
                    "subtract"=>n-read()?,
                    "multiply"=>n*read()?,
                    "divide"|"remainder"|"divideToIntegralValue"=>{
                        let divisor=read()?;
                        if divisor.is_zero(){return Err(arithmetic("division by zero"));}
                        if name=="remainder"{n%divisor}else{
                            let scale=n.fractional_digit_count();
                            let exact=if name=="divide"&&class==DECIMAL&&args.len()==1{Some((n.clone(),divisor.clone()))}else{None};
                            let result=n/divisor;
                            if let Some((left,right))=exact&&&result*right!=left{return Err(arithmetic("non-terminating decimal expansion"));}
                            if class==INTEGER||name=="divideToIntegralValue"{result.with_scale(0)}
                            else if self.vm.heap.class(context).ok()==Some(ROUNDING){
                                let scale=if args.len()==3{i64::from(args[1].int()?)}else{scale};
                                rounded(result,scale,self.text(context)?)?
                            }else{result}
                        }
                    }
                    "pow"=>{
                        let exp=first()?.int()?;
                        if exp.unsigned_abs()>1024||n.is_zero()&&exp<0{return Err(arithmetic("invalid exponent"));}
                        n.powi(i64::from(exp))
                    }
                    "sqrt"=>n.sqrt().ok_or_else(||arithmetic("negative square root"))?,
                    "negate"=>-n,
                    "abs"=>n.abs(),
                    "plus"|"round"=>n,
                    "min"=>n.min(read()?),
                    "max"=>n.max(read()?),
                    "stripTrailingZeros"=>n.normalized(),
                    "setScale"=>{
                        let scale=i64::from(first()?.int()?);
                        let mode=match args.get(1){
                            Some(Int(i))=>*MODES.get(*i as usize).ok_or_else(||arithmetic("invalid rounding mode"))?,
                            Some(&v)=>self.text(v)?,
                            None=>"UNNECESSARY",
                        };
                        rounded(n,scale,mode)?
                    }
                    "movePointRight"|"movePointLeft"|"scaleByPowerOfTen"=>{
                        let (digits,scale)=n.into_bigint_and_scale();
                        let shift=i64::from(first()?.int()?);
                        let scale=if name=="movePointLeft"{scale+shift}else{scale-shift};
                        let value=BigDecimal::new(digits,checked_scale(scale)?);
                        if scale<0&&name!="scaleByPowerOfTen"{value.with_scale(0)}else{value}
                    }
                    _=>return Ok(None),
                };
                let text=number_text(&self.rounded_number(answer,context)?)?;
                self.allocate(&class,Data::Text(text))?
            }
        };
        Ok(Some(value))
    }
}
