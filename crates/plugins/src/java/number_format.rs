use super::{arg, decimal::is_numeric};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const COMPACT:&str="java/text/CompactNumberFormat";

fn compact_units(locale:&str,style:&str)->(f64,&'static [&'static str]){
    let language=locale.split(['_','-']).next().unwrap_or_default();
    match (language,style){
        ("ja",_)=>(10000.,&["万","億","兆","京"]),
        ("ko",_)=>(10000.,&["만","억","조","경"]),
        ("zh",_) if locale.contains("TW")||locale.contains("Hant")=>(10000.,&["萬","億","兆","京"]),
        ("zh",_)=>(10000.,&["万","亿","万亿","亿亿"]),
        ("de","SHORT")=>(1000.,&[""," Mio."," Mrd."," Bio."]),
        ("fr","SHORT")=>(1000.,&[" k"," M"," Md"," Bn"]),
        ("ru","SHORT")=>(1000.,&[" тыс."," млн"," млрд"," трлн"]),
        ("es","SHORT")=>(1000.,&[" mil"," M"," mil M"," B"]),
        ("pt","SHORT")=>(1000.,&[" mil"," mi"," bi"," tri"]),
        (_,"LONG")=>(1000.,&[" thousand"," million"," billion"," trillion"]),
        (_,"SHORT")=>(1000.,&["K","M","B","T"]),
        _=>(1.,&[]),
    }
}

fn compact_value(value:f64,locale:&str,style:&str)->(f64,&'static str){
    if !value.is_finite(){return (value,"");}
    let (step,units)=compact_units(locale,style);
    let mut scale=1.;
    let mut result=(value,"");
    for &suffix in units{
        scale*=step;
        if value.abs()<scale{break;}
        if !suffix.is_empty(){result=(value/scale,suffix);}
    }
    result
}

const FORMAT:&str="java/text/DecimalFormat";
const SYMBOLS:&str="java/text/DecimalFormatSymbols";
const STANDARD:&str="#,##0.###";

fn separators(locale:&str)->(char,char){
    match locale.split(['_', '-']).next().unwrap_or("") {
        "fr"=>(',', '\u{202f}'),
        "de" if locale.ends_with("_CH")=>('.', '’'),
        "de"|"da"|"es"|"it"|"pt"|"nl"|"id"|"el"|"tr"|"ro"|"vi"=>(',', '.'),
        "cs"|"ru"|"uk"|"pl"|"fi"|"sv"|"nb"|"hu"=>(',', '\u{a0}'),
        _=>('.', ',')
    }
}

fn symbol(name:&str,locale:&str)->Option<char>{
    let (decimal,group)=separators(locale);
    Some(match name {
        "DecimalSeparator"|"MonetaryDecimalSeparator"=>decimal,
        "GroupingSeparator"|"MonetaryGroupingSeparator"=>group,
        "MinusSign"=>'-',
        "Percent"=>'%',
        "PerMill"=>'‰',
        "ZeroDigit"=>'0',
        "Digit"=>'#',
        "PatternSeparator"=>';',
        _=>return None
    })
}

fn invalid(reason:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",reason)}

impl Execution<'_>{
    fn format_symbols(&mut self,locale:Option<Value>)->Result<Value>{
        let locale=match locale{Some(v)=>self.text(v)?,None=>"en_US"};
        self.allocate(SYMBOLS,Data::Text(locale.to_owned()))
    }

    fn format_symbol(&self,symbols:Value,name:&str)->Result<char>{
        if let Value::Int(code)=self.field(symbols,name){
            return char::from_u32(code as u32).ok_or_else(||invalid("invalid format character"));
        }
        symbol(name,self.text(symbols)?).ok_or_else(||invalid("invalid decimal symbol"))
    }

    fn number_pattern(&mut self,formatter:Value,pattern:&str)->Result<()>{
        if pattern.len()>256{return Err(invalid("decimal pattern too long"));}
        let positive=pattern.split(';').next().unwrap_or("");
        let (whole,frac)=positive.split_once('.').unwrap_or((positive,""));
        let min=frac.matches('0').count();
        self.put(formatter,"MinimumFractionDigits",Value::Int(min as i32))?;
        self.put(formatter,"MaximumFractionDigits",Value::Int((min+frac.matches('#').count()) as i32))?;
        self.put(formatter,"MinimumIntegerDigits",Value::Int(whole.matches('0').count() as i32))?;
        let size=whole.rsplit_once(',').map_or(0,|(_,digits)|digits.matches(['0','#']).count());
        self.put(formatter,"GroupingSize",Value::Int(size as i32))?;
        self.put(formatter,"GroupingUsed",whole.contains(',').into())?;
        self.put(formatter,"Multiplier",Value::Int(if positive.contains('%'){100}else if positive.contains('‰'){1000}else{1}))?;
        self.object_mut(formatter)?.data=Data::Text(pattern.into());
        Ok(())
    }

    fn number_output(&mut self,formatter:Value,value:Value)->Result<String>{
        let n=if matches!(value,Value::Ref(_)){
            if is_numeric(self.vm.heap.class(value)?){self.virtual_call(value,"doubleValue","()D",&[])?.double()?}
            else{self.field(value,"value").number()?}
        }else{value.number()?};
        let n=n*f64::from(self.field(formatter,"Multiplier").int()?);
        let pattern=self.text(formatter)?;
        let (positive,negative)=pattern.split_once(';').map_or((pattern,None),|(p,n)|(p,Some(n)));
        let negative=if n.is_sign_negative(){negative}else{None};
        let fmt=negative.unwrap_or(positive);
        let start=fmt.find(['0','#']).unwrap_or(0);
        let end=fmt.rfind(['0','#']).map_or(fmt.len(),|i|i+1);
        let symbols=self.field(formatter,"symbols");
        let min=self.field(formatter,"MinimumFractionDigits").int()?.clamp(0,340) as usize;
        let max=self.field(formatter,"MaximumFractionDigits").int()?.clamp(0,340) as usize;
        let integer=self.field(formatter,"MinimumIntegerDigits").int()?.clamp(0,309) as usize;
        let size=self.field(formatter,"GroupingSize").int()? as usize;
        let group=size>0&&self.field(formatter,"GroupingUsed").truth();
        let style=self.text(self.field(formatter,"compact")).unwrap_or_default();
        let (n,suffix)=compact_value(n,self.text(symbols)?,style);
        let raw=calcite_java_core::decimal_format::format_decimal(n.abs(),max);
        if n.is_nan(){return Ok(raw);}
        let mut out=String::new();
        if n.is_sign_negative()&&negative.is_none(){out.push(self.format_symbol(symbols,"MinusSign")?);}
        out.push_str(fmt[..start].trim_matches('\''));
        if n.is_finite(){
            let (whole,frac)=raw.split_once('.').unwrap_or((&raw,""));
            let places=integer.max(whole.len());
            let separator=self.format_symbol(symbols,"GroupingSeparator")?;
            for (i,ch) in std::iter::repeat_n('0',places-whole.len()).chain(whole.chars()).enumerate(){
                if group&&i>0&&(places-i).is_multiple_of(size){out.push(separator);}
                out.push(ch);
            }
            if !frac.is_empty()||min>0||self.field(formatter,"DecimalSeparatorAlwaysShown").truth(){
                out.push(self.format_symbol(symbols,"DecimalSeparator")?);
                out.push_str(frac);
                out.extend(std::iter::repeat_n('0',min.saturating_sub(frac.len())));
            }
        }else{out.push_str(&raw);}
        out.push_str(fmt[end..].trim_matches('\''));
        out.push_str(suffix);
        Ok(out)
    }

    fn parse_number(&mut self,formatter:Value,args:&[Value])->Result<Value>{
        let input=self.text(arg(args,0)?)?;
        let pos=args.get(1).copied().unwrap_or_default();
        let start=self.field(pos,"index").int().unwrap_or(0);
        let symbols=self.field(formatter,"symbols");
        let decimal=self.format_symbol(symbols,"DecimalSeparator")?;
        let group=self.format_symbol(symbols,"GroupingSeparator")?;
        let minus=self.format_symbol(symbols,"MinusSign")?;
        let zero=self.format_symbol(symbols,"ZeroDigit")? as u32;
        let integer=self.field(formatter,"ParseIntegerOnly").truth();
        let grouping=self.field(formatter,"GroupingUsed").truth();
        let mut normalized=String::new();
        let mut consumed=start;
        let mut point=false;
        let mut digits=false;
        let mut exponent=false;
        let mut n=0;
        let mut end=start;
        for c in input.chars(){
            if n<start{n+=c.len_utf16() as i32;continue;}
            if c==minus&&(normalized.is_empty()||normalized.ends_with('E')){normalized.push('-');}
            else if c==group&&grouping&&!point&&!exponent{consumed+=1;continue;}
            else if c==decimal&&!point&&!integer&&!exponent{normalized.push('.');point=true;}
            else if c=='E'&&digits&&!exponent{normalized.push('E');exponent=true;}
            else if let Some(d)=c.to_digit(10).or_else(||(c as u32).checked_sub(zero).filter(|v|*v<10)){
                normalized.push((b'0'+d as u8) as char);digits=true;
            }else{break;}
            consumed+=c.len_utf16() as i32;
            end=consumed;
        }
        for suffix in ["E-","E"]{
            if normalized.ends_with(suffix){normalized.truncate(normalized.len()-suffix.len());end-=suffix.len() as i32;}
        }
        let Ok(value)=normalized.parse::<f64>() else{
            if pos!=Value::Null{self.put(pos,"errorIndex",Value::Int(start))?;return Ok(Value::Null);}
            return Err(Fault::new("java/text/ParseException",format!("Unparseable number: {input:?}")));
        };
        let mut scale=f64::from(self.field(formatter,"Multiplier").int()?);
        if let Ok(style)=self.text(self.field(formatter,"compact")){
            let (step,units)=compact_units(self.text(symbols)?,style);
            let rest=input.encode_utf16().skip(end.max(0) as usize).take(32).collect::<Vec<_>>();
            let tail=String::from_utf16_lossy(&rest);
            if let Some((i,suffix))=units.iter().enumerate().filter(|(_,s)|!s.is_empty()&&tail.starts_with(**s)).max_by_key(|(_,s)|s.len()){
                scale/=step.powi(i as i32+1);
                end=end.saturating_add(suffix.encode_utf16().count() as i32);
            }
        }
        if pos!=Value::Null{self.put(pos,"index",Value::Int(end))?;}
        let scaled=value/scale;
        if self.field(formatter,"ParseBigDecimal").truth()&&scaled.is_finite(){
            let number=self.new_object("java/math/BigDecimal")?;
            let text=self.string(if scale==1.0{normalized}else{scaled.to_string()})?;
            self.invoke(Member::new("java/math/BigDecimal","<init>","(Ljava/lang/String;)V"),Some(number),&[text],true)?;
            return Ok(number);
        }
        if scale==1.0&&let Ok(n)=normalized.parse::<i64>()&&!(n==0&&value.is_sign_negative()&&!integer){
            self.boxed("java/lang/Long",Value::Long(n))
        }else if scaled.fract()==0. && (i64::MIN as f64..-(i64::MIN as f64)).contains(&scaled)
            &&(integer||scaled!=0.||!scaled.is_sign_negative()){
            self.boxed("java/lang/Long",Value::Long(scaled as i64))
        }else{self.boxed("java/lang/Double",Value::Double(scaled))}
    }

    pub(super) fn number_format(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let output=match (m.class,m.name){
            ("java/text/ParsePosition","<init>")=>{
                self.put(this,"index",first()?)?;
                self.put(this,"errorIndex",Int(-1))?;
                Null
            }
            ("java/text/ParsePosition","getIndex")=>self.field(this,"index"),
            ("java/text/ParsePosition","getErrorIndex")=>self.field(this,"errorIndex"),
            ("java/text/ParsePosition","setIndex"|"setErrorIndex")=>{
                self.put(this,if m.name=="setIndex"{"index"}else{"errorIndex"},first()?)?;
                Null
            }
            (_,"parse"|"parseObject")=>self.parse_number(this,args)?,
            (SYMBOLS,"getLocale")=>self.named(super::locale::LOCALE,&self.text(this)?.to_owned())?,
            (SYMBOLS,"getInstance")=>self.format_symbols(args.first().copied())?,
            (SYMBOLS,"<init>")=>{
                let locale=if args.is_empty(){"en_US"}else{self.text(first()?)?}.to_owned();
                self.object_mut(this)?.data=Data::Text(locale);
                Null
            }
            (_,"clone")=>self.copy_object(this,match self.vm.heap.class(this)?{SYMBOLS=>SYMBOLS,COMPACT=>COMPACT,_=>FORMAT})?,
            (SYMBOLS,name) if name.starts_with("get")&&symbol(&name[3..],"").is_some()=>Int(self.format_symbol(this,&name[3..])? as i32),
            (SYMBOLS,name) if name.starts_with("set")&&symbol(&name[3..],"").is_some()=>{
                self.put(this,&name[3..],first()?)?;
                Null
            }
            (_,"getCompactNumberInstance")=>{
                let output=self.new_object(COMPACT)?;
                let symbols=self.format_symbols(args.first().copied())?;
                self.put(output,"symbols",symbols)?;
                let style=if args.is_empty(){self.named("java/text/NumberFormat$Style","SHORT")?}else{arg(args,1)?};
                if style==Null{return Err(Fault::null());}
                self.put(output,"compact",style)?;
                self.number_pattern(output,"0")?;
                output
            }
            (_,"getInstance"|"getIntegerInstance"|"getCurrencyInstance"|"getNumberInstance"|"getPercentInstance")=>{
                let output=self.new_object(FORMAT)?;
                let symbols=self.format_symbols(args.first().copied())?;
                self.put(output,"symbols",symbols)?;
                self.put(output,"ParseIntegerOnly",(m.name=="getIntegerInstance").into())?;
                let locale=args.first().and_then(|&v|self.text(v).ok()).unwrap_or("en_US").replace('-',"_");
                self.number_pattern(output,match m.name{
                    "getCurrencyInstance"=>match locale.rsplit('_').next().unwrap_or_default(){
                        "GB"=>"£#,##0.00","JP"=>"￥#,##0","CN"=>"¥#,##0.00","KR"=>"₩#,##0",
                        "IN"=>"₹#,##0.00","BR"=>"R$ #,##0.00","DE"|"FR"|"IT"|"ES"|"PT"|"AT"|"FI"=>"#,##0.00 €",
                        "NL"=>"€ #,##0.00","IE"=>"€#,##0.00","RU"=>"#,##0.00 ₽","PL"=>"#,##0.00 zł",
                        "US"|"CA"|"AU"|"NZ"=>"$#,##0.00",_=>"¤ #,##0.00"
                    },
                    "getIntegerInstance"=>"#,##0","getPercentInstance"=>"#,##0%",_=>STANDARD})?;
                output
            }
            (FORMAT,"<init>"|"applyPattern")=>{
                if m.name=="<init>"{
                    let symbols=if let Some(&symbols)=args.get(1){self.copy_object(symbols,SYMBOLS)?}else{self.format_symbols(None)?};
                    self.put(this,"symbols",symbols)?;
                }
                let pattern=if args.is_empty(){STANDARD}else{self.text(first()?)?}.to_owned();
                self.number_pattern(this,&pattern)?;
                Null
            }
            (FORMAT,"getGroupingSize")=>self.field(this,"GroupingSize"),
            (FORMAT,"setGroupingSize")=>{
                if !(0..=127).contains(&first()?.int()?){return Err(invalid("invalid grouping size"));}
                self.put(this,"GroupingSize",first()?)?;
                Null
            }
            (FORMAT,"toPattern")=>self.string(self.text(this)?.to_owned())?,
            (FORMAT,"getDecimalFormatSymbols")=>self.copy_object(self.field(this,"symbols"),SYMBOLS)?,
            (FORMAT,"setDecimalFormatSymbols")=>{
                let symbols=self.copy_object(first()?,SYMBOLS)?;
                self.put(this,"symbols",symbols)?;
                Null
            }
            (_,name) if name.starts_with("set")&&matches!(&name[3..],"ParseIntegerOnly"|"ParseBigDecimal"|"GroupingUsed"|"DecimalSeparatorAlwaysShown"|"MinimumIntegerDigits"|"MaximumFractionDigits"|"MinimumFractionDigits"|"Multiplier"|"RoundingMode")=>{
                let field=&name[3..];
                let mut value=first()?;
                if field.ends_with("Digits"){
                    let n=value.int()?.max(0);
                    value=Int(n);
                    if field=="MinimumFractionDigits"&&n>self.field(this,"MaximumFractionDigits").int()?{
                        self.put(this,"MaximumFractionDigits",value)?;
                    }else if field=="MaximumFractionDigits"&&n<self.field(this,"MinimumFractionDigits").int()?{
                        self.put(this,"MinimumFractionDigits",value)?;
                    }
                }
                self.put(this,field,value)?;
                Null
            }
            (_,name) if name.starts_with("is")&&matches!(&name[2..],"ParseIntegerOnly"|"ParseBigDecimal"|"GroupingUsed"|"DecimalSeparatorAlwaysShown")=>self.field(this,&name[2..]).truth().into(),
            (_,name) if name.starts_with("get")&&self.field(this,&name[3..])!=Null=>self.field(this,&name[3..]),
            (_,"format")=>{
                let formatted=self.number_output(this,first()?)?;
                let text=self.string(formatted)?;
                if let Some(&buffer)=args.get(1){
                    self.virtual_call(buffer,"append","(Ljava/lang/String;)Ljava/lang/StringBuffer;",&[text])?
                }else{text}
            }
            _=>return Ok(None)
        };
        Ok(Some(output))
    }
}
