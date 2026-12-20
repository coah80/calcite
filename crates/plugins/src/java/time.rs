use jiff::{Timestamp, Zoned, fmt::strtime, tz::TimeZone};

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const FORMAT: &str = "java/time/format/DateTimeFormatter";
const SIMPLE: &str = "java/text/SimpleDateFormat";
const CALENDAR:&str = "java/util/Calendar";
const GREGORIAN:&str = "java/util/GregorianCalendar";
const TIMEZONE:&str = "java/util/TimeZone";
const DATE: &str = "java/util/Date";
pub(super) const SQL_DATE:&str="java/sql/Date";
pub(super) const SQL_TIME:&str="java/sql/Time";
pub(super) const SQL_TIMESTAMP:&str="java/sql/Timestamp";
pub(super) fn sql_date(class:&str)->bool{
    matches!(class,SQL_DATE|SQL_TIME|SQL_TIMESTAMP)
}

mod clock;
mod parsing;
pub(super) use parsing::format as format_pattern;

const CYCLE_MILLIS: i64 = 146097 * 86400000;
pub(super) const SIGN:&str="java/time/format/SignStyle";
const FORMAT_BUILDER:&str="java/time/format/DateTimeFormatterBuilder";
const INSTANT: &str = "java/time/Instant";
const MIN_INSTANT: i128 = -31557014167219200 * 1_000_000_000;
const MAX_INSTANT: i128 = 31556889864403199 * 1_000_000_000 + 999_999_999;
pub(super) const PERIOD:&str="java/time/Period";
const OFFSET_DATE:&str="java/time/OffsetDateTime";
pub(super) const RESOLVER:&str="java/time/format/ResolverStyle";
pub(super) const STYLES:&[&str]=&["STRICT","SMART","LENIENT"];
pub(super) const MONTH_DAY:&str="java/time/MonthDay";
pub(super) const TIME:&str="java/time/LocalTime";
const DAY_NANOS:i64=86_400_000_000_000;
pub(super) const LOCAL: &str = "java/time/LocalDateTime";
const DAY: &str = "java/time/LocalDate";
pub(super) const CHRONO_FIELD:&str="java/time/temporal/ChronoField";
pub(super) const FIELDS:&[&str]=&[
    "NANO_OF_SECOND","NANO_OF_DAY","MICRO_OF_SECOND","MICRO_OF_DAY","MILLI_OF_SECOND","MILLI_OF_DAY",
    "SECOND_OF_MINUTE","SECOND_OF_DAY","MINUTE_OF_HOUR","MINUTE_OF_DAY","HOUR_OF_AMPM","CLOCK_HOUR_OF_AMPM",
    "HOUR_OF_DAY","CLOCK_HOUR_OF_DAY","AMPM_OF_DAY","DAY_OF_WEEK","ALIGNED_DAY_OF_WEEK_IN_MONTH",
    "ALIGNED_DAY_OF_WEEK_IN_YEAR","DAY_OF_MONTH","DAY_OF_YEAR","EPOCH_DAY","ALIGNED_WEEK_OF_MONTH",
    "ALIGNED_WEEK_OF_YEAR","MONTH_OF_YEAR","PROLEPTIC_MONTH","YEAR_OF_ERA","YEAR","ERA","INSTANT_SECONDS","OFFSET_SECONDS"
];
const ZONED: &str = "java/time/ZonedDateTime";
const RULES:&str="java/time/zone/ZoneRules";
const OFFSET:&str="java/time/ZoneOffset";
const ZONE: &str = "java/time/ZoneId";
pub(super) const DURATION: &str = "java/time/Duration";

fn invalid(reason: impl ToString) -> Fault {
    Fault::new("java/lang/IllegalArgumentException", reason.to_string())
}

pub(super) fn pattern(input: &str) -> Result<String> {
    let mut output = String::new();
    let mut literal = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_some() { output.push('\''); }
            else { literal = !literal; }
            continue;
        }
        if c == '%' { output.push('%'); }
        if literal || !c.is_ascii_alphabetic() {
            output.push(c);
            continue;
        }
        let mut count = 1;
        while chars.next_if_eq(&c).is_some() { count += 1; }
        let spec = match (c, count) {
            ('y' | 'u', 2) => "%y",
            ('y' | 'u', _) => "%Y",
            ('M' | 'L', 1) => "%-m",
            ('M' | 'L', 2) => "%m",
            ('M' | 'L', 3) => "%b",
            ('M' | 'L', _) => "%B",
            ('d', 1) => "%-d",
            ('d', _) => "%d",
            ('D', _) => "%j",
            ('E', 1..=3) => "%a",
            ('E', _) => "%A",
            ('k', 1) => "%-K",
            ('k', _) => "%K",
            ('H', 1) => "%-H",
            ('H', _) => "%H",
            ('h', 1) => "%-I",
            ('h', _) => "%I",
            ('a', _) => "%p",
            ('m', _) => "%M",
            ('s', _) => "%S",
            ('S', 1..=9) => { output.push_str(&format!("%{count}f")); continue; }
            ('X' | 'x', 3) => "%:z",
            ('X' | 'x' | 'Z', _) => "%z",
            ('z', _) => "%Z",
            _ => return Err(invalid(format!("unsupported date pattern letter {c}"))),
        };
        output.push_str(spec);
    }
    if literal { return Err(invalid("unclosed quote in date pattern")); }
    Ok(output)
}

fn localized(style:&str,date:bool)->Result<&'static str>{
    Ok(match (style,date){
        ("SHORT",true)=>"M/d/yy",
        ("MEDIUM",true)=>"MMM d, y",
        ("LONG",true)=>"MMMM d, y",
        ("FULL",true)=>"EEEE, MMMM d, y",
        ("SHORT",false)=>"h:mm a",
        ("MEDIUM",false)=>"h:mm:ss a",
        ("LONG"|"FULL",false)=>"h:mm:ss a z",
        _=>return Err(invalid("unknown date style")),
    })
}

fn combined_date(date:&str,time:&str)->Result<String>{
    let join=if matches!(date,"LONG"|"FULL"){" 'at' "}else{", "};
    Ok(format!("{}{join}{}",localized(date,true)?,localized(time,false)?))
}

fn date_style(value:Option<&Value>)->Result<&'static str>{
    match value{
        None|Some(Value::Int(2))=>Ok("MEDIUM"),
        Some(Value::Int(0))=>Ok("FULL"),
        Some(Value::Int(1))=>Ok("LONG"),
        Some(Value::Int(3))=>Ok("SHORT"),
        _=>Err(invalid("unknown date style")),
    }
}

fn calendar_field(time:&Zoned,field:i32)->Result<i32>{
    Ok(match field {
        0=>i32::from(time.year()>0),
        1=>i32::from(time.year()),
        2=>i32::from(time.month())-1,
        3=>i32::from(time.date().iso_week_date().week()),
        4|8=>(i32::from(time.day())-1)/7+1,
        5=>i32::from(time.day()),
        6=>i32::from(time.day_of_year()),
        7=>i32::from(time.weekday().to_sunday_one_offset()),
        9=>i32::from(time.hour())/12,
        10=>i32::from(time.hour())%12,
        11=>i32::from(time.hour()),
        12=>i32::from(time.minute()),
        13=>i32::from(time.second()),
        14=>i32::from(time.millisecond()),
        15=>time.offset().seconds()*1000,
        _=>return Err(invalid("unsupported calendar field")),
    })
}

fn adjust(time:Zoned,field:i32,amount:i64)->Result<Zoned>{
    let span=jiff::Span::new();
    let span=match field {
        1=>span.try_years(amount),
        2=>span.try_months(amount),
        3|4|8=>span.try_weeks(amount),
        5..=7=>span.try_days(amount),
        9=>span.try_hours(amount.checked_mul(12).ok_or_else(||invalid("calendar overflow"))?),
        10|11=>span.try_hours(amount),
        12=>span.try_minutes(amount),
        13=>span.try_seconds(amount),
        14=>span.try_milliseconds(amount),
        _=>return Err(invalid("unsupported calendar adjustment")),
    }.map_err(invalid)?;
    time.checked_add(span).map_err(invalid)
}

fn chrono_unit(name:&str)->Result<i128>{
    let seconds=match name{
        "NANOS"=>return Ok(1),
        "MICROS"=>return Ok(1000),
        "MILLIS"=>return Ok(1_000_000),
        "SECONDS"=>1,
        "MINUTES"=>60,
        "HOURS"=>3600,
        "HALF_DAYS"=>43200,
        "DAYS"=>86400,
        "WEEKS"=>604800,
        "MONTHS"=>31556952/12,
        "YEARS"=>31556952,
        "DECADES"=>315569520,
        "CENTURIES"=>3155695200,
        "MILLENNIA"=>31556952000,
        "ERAS"=>31556952000000000,
        "FOREVER"=>return Ok(i128::from(i64::MAX)*1_000_000_000+999_999_999),
        _=>return Err(invalid("invalid temporal unit")),
    };
    Ok(seconds*1_000_000_000)
}

fn duration_unit(name: &str) -> Option<i128> {
    Some(match name.get(2..)? {
        "Nanos" => 1,
        "Millis" => 1_000_000,
        "Seconds" => 1_000_000_000,
        "Minutes" => 60_000_000_000,
        "Hours" => 3_600_000_000_000,
        "Days" => 86_400_000_000_000,
        _ => return None,
    })
}

fn sql_timestamp(text:&str)->Option<i128>{
    let digits=|part:&str,sizes:std::ops::RangeInclusive<usize>|
        (sizes.contains(&part.len())&&part.bytes().all(|b|b.is_ascii_digit())).then(||part.parse::<i32>().ok()).flatten();
    let (date,time)=text.trim().split_once(' ')?;
    let mut date=date.splitn(3,'-');
    let (year,month,day)=(digits(date.next()?,4..=4)?,digits(date.next()?,1..=2)?,digits(date.next()?,1..=2)?);
    let (clock,fraction)=time.split_once('.').map_or((time,None),|(clock,fraction)|(clock,Some(fraction)));
    let mut clock=clock.splitn(3,':');
    let (hour,minute,second)=(digits(clock.next()?,2..=2)?,digits(clock.next()?,2..=2)?,digits(clock.next()?,2..=2)?);
    let nanos=match fraction{Some(f)=>digits(f,1..=9)?*10i32.pow(9-f.len() as u32),None=>0};
    let civil=jiff::civil::DateTime::new(year as i16,month as i8,day as i8,hour as i8,minute as i8,second as i8,nanos).ok()?;
    Some(civil.to_zoned(TimeZone::system()).ok()?.timestamp().as_nanosecond())
}

impl Execution<'_> {
    fn default_year_start(&mut self,formatter:Value)->Result<()>{
        let now=Timestamp::now().to_zoned(TimeZone::system());
        let start=adjust(now,1,-80)?.timestamp().as_millisecond();
        self.put(formatter,"yearStart",Value::Long(start))
    }

    pub(crate) fn date_value(&mut self, ty: &str, millis: i64) -> Result<Value> {
        let value = self.new_object(ty)?;
        self.put(value, "millis", Value::Long(millis))?;
        Ok(value)
    }

    fn local_nanos(&self,local:Value)->Result<i64>{
        if self.vm.heap.class(local)?==TIME{return self.field(local,"nanoOfDay").long();}
        let time=self.zoned(local,Value::Null)?;
        Ok(((i64::from(time.hour())*60+i64::from(time.minute()))*60+i64::from(time.second()))*1_000_000_000+
            i64::from(time.subsec_nanosecond())+i64::from(self.field(local,"submillis").int().unwrap_or_default()))
    }

    pub(super) fn local_time_constant(&mut self,name:&str)->Result<Value>{
        let nanos=match name{"MAX"=>DAY_NANOS-1,"NOON"=>DAY_NANOS/2,_=>0};
        let value=self.named(TIME,match name{"MAX"=>"23:59:59.999999999","NOON"=>"12:00",_=>"00:00"})?;
        self.put(value,"nanoOfDay",Value::Long(nanos))?;
        Ok(value)
    }

    fn local_time(&mut self,nanos:i64)->Result<Value>{
        if !(0..DAY_NANOS).contains(&nanos){return Err(invalid("invalid nanosecond of day"));}
        let result=self.new_object(TIME)?;
        self.put(result,"nanoOfDay",Value::Long(nanos))?;
        Ok(result)
    }

    fn civil_time(&self,args:&[Value])->Result<jiff::civil::Time>{
        let get=|i|->Result<i8>{args.get(i).copied().unwrap_or(Value::Int(0)).int()?.try_into().map_err(invalid)};
        let sub=args.get(3).copied().unwrap_or(Value::Int(0)).int()?;
        jiff::civil::Time::new(get(0)?,get(1)?,get(2)?,sub).map_err(invalid)
    }

    fn local_date_time(&mut self,class:&str,date:jiff::civil::Date,time:jiff::civil::Time)->Result<Value>{
        let at=date.to_datetime(time).to_zoned(TimeZone::system()).map_err(invalid)?;
        let value=self.date_value(class,at.timestamp().as_millisecond())?;
        self.put(value,"submillis",Value::Int(time.subsec_nanosecond()%1_000_000))?;
        Ok(value)
    }

    fn clock_time(&self,time:Value)->Result<jiff::civil::Time>{
        let n=self.local_nanos(time)?;
        let seconds=n/1_000_000_000;
        jiff::civil::Time::new((seconds/3600) as i8,(seconds/60%60) as i8,(seconds%60) as i8,(n%1_000_000_000) as i32).map_err(invalid)
    }

    fn combine_date_time(&mut self,date:Value,time:Value)->Result<Value>{
        let clock=self.clock_time(time)?;
        self.local_date_time(LOCAL,self.zoned(date,Value::Null)?.date(),clock)
    }

    pub(super) fn instant_constant(&mut self,name:&str)->Result<Value>{
        let (text,nanos)=match name{
            "MIN"=>("-1000000000-01-01T00:00:00Z",MIN_INSTANT),
            "MAX"=>("+1000000000-12-31T23:59:59.999999999Z",MAX_INSTANT),
            _=>("1970-01-01T00:00:00Z",0),
        };
        let value=self.named(INSTANT,text)?;
        self.instant_nanos(value,nanos)
    }

    fn instant_nanos(&mut self,value:Value,nanos:i128)->Result<Value>{
        if !(MIN_INSTANT..=MAX_INSTANT).contains(&nanos){return Err(invalid("instant out of range"));}
        let value=if value==Value::Null{self.new_object(INSTANT)?}else{value};
        if let Ok(millis)=i64::try_from(nanos.div_euclid(1_000_000)){
            self.put(value,"millis",Value::Long(millis))?;
            self.put(value,"submillis",Value::Int(nanos.rem_euclid(1_000_000) as i32))?;
        }else{
            self.put(value,"wideSeconds",Value::Long(nanos.div_euclid(1_000_000_000) as i64))?;
            self.put(value,"nano",Value::Int(nanos.rem_euclid(1_000_000_000) as i32))?;
        }
        Ok(value)
    }

    pub(super) fn epoch_nanos(&self,date:Value)->Result<i128>{
        if let Value::Long(seconds)=self.field(date,"wideSeconds"){
            return Ok(i128::from(seconds)*1_000_000_000+i128::from(self.field(date,"nano").int()?));
        }
        let millis=self.field(date,"millis").long()?;
        Ok(i128::from(millis)*1_000_000+i128::from(self.field(date,"submillis").int().unwrap_or_default()))
    }

    pub(super) fn zone_offset(&mut self,offset:jiff::tz::Offset)->Result<Value>{
        if offset.seconds().abs()>64800{return Err(Fault::new("java/time/DateTimeException","offset outside +/-18 hours"));}
        let name=if offset.seconds()==0{"Z".to_owned()}else{offset.to_string()};
        let zone=self.named(OFFSET,&name)?;
        self.put(zone,"seconds",Value::Int(offset.seconds()))?;
        Ok(zone)
    }

    fn zone_rules(&self,zone:Value)->Result<TimeZone>{
        if zone==Value::Null{return Ok(TimeZone::system());}
        if let Value::Int(seconds)=self.field(zone,"seconds"){
            return Ok(TimeZone::fixed(jiff::tz::Offset::from_seconds(seconds).map_err(invalid)?));
        }
        TimeZone::get(self.text(zone)?).map_err(invalid)
    }

    fn civil_millis(&self, date: Value) -> Result<(i64, i32)> {
        let millis = self.epoch_nanos(date)?.div_euclid(1_000_000);
        if (i128::from(Timestamp::MIN.as_millisecond())..=i128::from(Timestamp::MAX.as_millisecond())).contains(&millis) {
            return Ok((millis as i64, 0));
        }
        let cycle = i128::from(CYCLE_MILLIS);
        let cycles = (millis - 946684800000).div_euclid(cycle);
        Ok(((millis - cycles * cycle) as i64, (cycles * 400) as i32))
    }

    pub(super) fn zoned(&self,date:Value,zone:Value)->Result<Zoned>{
        let at = Timestamp::from_millisecond(self.civil_millis(date)?.0).map_err(invalid)?;
        let zone = if zone == Value::Null { self.field(date, "zone") } else { zone };
        let rules=self.zone_rules(zone)?;
        Ok(Zoned::new(at,rules))
    }

    pub(super) fn format_date(&mut self, formatter: Value, date: Value) -> Result<Value> {
        let date=match self.field(date,"value"){
            Value::Long(millis)=>self.date_value(DATE,millis)?,
            Value::Int(millis)=>self.date_value(DATE,millis.into())?,
            _=>date,
        };
        let spec=self.text(formatter)?;
        if spec=="ISO_INSTANT"{
            let at=Timestamp::from_nanosecond(self.epoch_nanos(date)?).map_err(invalid)?;
            let nanos=at.subsec_nanosecond();
            let digits=if nanos==0{0}else if nanos%1_000_000==0{3}else if nanos%1000==0{6}else{9};
            return self.string(format!("{at:.digits$}"));
        }
        let zone=self.field(formatter,"zone");
        let class=self.vm.heap.class(date)?;
        let time=if class==TIME{
            let nanos=self.local_nanos(date)?;
            Zoned::new(Timestamp::from_nanosecond(i128::from(nanos)).map_err(invalid)?,TimeZone::UTC)
        }else{self.zoned(date,zone)?};
        if spec.starts_with("ISO_")||spec=="BASIC_ISO_DATE"{
            let contains_time=spec.ends_with("_TIME");
            let contains_date=spec.ends_with("_DATE")||spec.ends_with("_DATE_TIME");
            let mut value=if contains_date{
                let pattern=match spec{
                    "BASIC_ISO_DATE"=>"%Y%m%d",
                    "ISO_WEEK_DATE"=>"%G-W%V-%u",
                    "ISO_ORDINAL_DATE"=>"%Y-%j",
                    _=>"%Y-%m-%d",
                };
                strtime::format(pattern,&time).map_err(invalid)?
            }else{String::new()};
            if contains_time{
                if contains_date{value.push('T');}
                value.push_str(&strtime::format("%H:%M:%S",&time).map_err(invalid)?);
                let nano=time.subsec_nanosecond()+self.field(date,"submillis").int().unwrap_or_default();
                if nano!=0{value.push_str(format!(".{nano:09}").trim_end_matches('0'));}
            }
            let offset=matches!(class,ZONED|OFFSET_DATE)||zone!=Value::Null;
            if offset&&!spec.starts_with("ISO_LOCAL_"){
                if time.offset().seconds()==0{value.push('Z');}
                else{value.push_str(&strtime::format(if spec=="BASIC_ISO_DATE"{"%z"}else{"%:z"},&time).map_err(invalid)?);}
                if matches!(spec,"ISO_ZONED_DATE_TIME"|"ISO_DATE_TIME")&&let Some(id)=time.time_zone().iana_name()
                    &&(class==ZONED||zone!=Value::Null){value.push_str(&format!("[{id}]"));}
            }
            return self.string(value);
        }
        let pattern=match spec{
            "RFC_1123_DATE_TIME" if time.offset().seconds()==0=>"%a, %-d %b %Y %H:%M:%S GMT",
            "RFC_1123_DATE_TIME"=>"%a, %-d %b %Y %H:%M:%S %z",
            pattern=>pattern
        };
        let text = parsing::format(pattern, &time).map_err(invalid)?;
        self.string(text)
    }

    pub(super) fn period(&mut self,years:i32,months:i32,days:i32)->Result<Value>{
        let value=if years==0&&months==0&&days==0{self.named(PERIOD,"P0D")?}else{self.new_object(PERIOD)?};
        for (name,n) in [("Years",years),("Months",months),("Days",days)]{self.put(value,name,Value::Int(n))?;}
        Ok(value)
    }

    pub(super) fn amount_text(&self,value:Value)->Result<String>{
        let mut text=String::from("P");
        if self.vm.heap.class(value)?==PERIOD{
            for key in ["Years","Months","Days"]{
                let n=self.field(value,key).int()?;
                if n!=0{text.push_str(&n.to_string());text.push_str(&key[..1]);}
            }
            if text.len()==1{text.push_str("0D");}
        }else{
            text.push('T');
            let nanos=self.duration_value(value)?;
            let seconds=nanos/1_000_000_000;
            let fraction=nanos.abs()%1_000_000_000;
            for (amount,unit) in [(seconds/3600,'H'),(seconds/60%60,'M')]{
                if amount!=0{text.push_str(&amount.to_string());text.push(unit);}
            }
            if seconds%60!=0||fraction!=0||text.len()==2{
                if nanos<0{text.push('-');}
                text.push_str(&(seconds.abs()%60).to_string());
                if fraction!=0{text.push_str(format!(".{fraction:09}").trim_end_matches('0'));}
                text.push('S');
            }
        }
        Ok(text)
    }

    fn duration_value(&self,duration:Value)->Result<i128>{
        Ok(i128::from(self.field(duration,"seconds").long()?)*1_000_000_000+i128::from(self.field(duration,"nano").int()?))
    }

    pub(crate) fn duration(&mut self,n:i128)->Result<Value>{
        let seconds=i64::try_from(n.div_euclid(1_000_000_000))
            .map_err(|_|Fault::new("java/lang/ArithmeticException","duration overflow"))?;
        let duration=if n==0{self.named(DURATION,"PT0S")?}else{self.new_object(DURATION)?};
        self.put(duration,"seconds",Value::Long(seconds))?;
        self.put(duration,"nano",Value::Int(n.rem_euclid(1_000_000_000) as i32))?;
        Ok(duration)
    }

    fn parse_optional<T>(&self,formatter:Value,parse:impl Fn(&str)->std::result::Result<T,jiff::Error>)->Result<T>{
        let spec=self.text(formatter)?;
        let error=match parse(spec){Ok(value)=>return Ok(value),Err(error)=>error};
        let mut variants=vec![spec.to_owned()];
        for i in (0..self.field(formatter,"sections").int().unwrap_or_default()).rev(){
            let start=self.field(formatter,&format!("start{i}")).int()? as usize;
            let end=self.field(formatter,&format!("end{i}")).int()? as usize;
            let Some(part)=spec.get(start..end)else{continue};
            for index in 0..variants.len(){
                if variants.len()>=128{break;}
                if variants[index].get(start..end)!=Some(part){continue;}
                let mut shorter=variants[index].clone();
                shorter.replace_range(start..end,"");
                if let Ok(value)=parse(&shorter){return Ok(value);}
                variants.push(shorter);
            }
        }
        Err(Fault::new("java/time/format/DateTimeParseException",error.to_string()))
    }

    fn calendar_set(&mut self,value:Value,args:&[Value])->Result<()>{
        let mut time=self.zoned(value,Value::Null)?;
        let lenient=self.object(value)?.get("lenient").is_none_or(|v|v.truth());
        let first=1-calendar_field(&time,5)?;
        time=adjust(time,5,first.into())?;
        let fields=[1,2,5,11,12,13];
        for (&field,&v) in fields.iter().zip(args){
            let desired=v.int()?;
            let amount=desired.checked_sub(calendar_field(&time,field)?).ok_or_else(||invalid("calendar overflow"))?;
            time=adjust(time,field,amount.into())?;
        }
        if !lenient{
            for (&field,&v) in fields.iter().zip(args){
                if calendar_field(&time,field)?!=v.int()?{return Err(invalid("invalid calendar date"));}
            }
        }
        self.put(value,"millis",Value::Long(time.timestamp().as_millisecond()))
    }

    pub(super) fn time_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Long, Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (OFFSET_DATE,"timeLineOrder")=>self.named("java/util/Comparator","timeLineOrder")?,
            (PERIOD,"of")=>self.period(first()?.int()?,arg(args,1)?.int()?,arg(args,2)?.int()?)?,
            (PERIOD,"ofDays")=>self.period(0,0,first()?.int()?)?,
            (PERIOD,"ofMonths")=>self.period(0,first()?.int()?,0)?,
            (PERIOD,"ofYears")=>self.period(first()?.int()?,0,0)?,
            (PERIOD,"getDays"|"getMonths"|"getYears")=>self.field(this,&m.name[3..]),
            (PERIOD,"isZero")=>["Years","Months","Days"].iter().all(|key|self.field(this,key)==Value::Int(0)).into(),
            (PERIOD,"toTotalMonths")=>Long(i64::from(self.field(this,"Years").int()?)*12+i64::from(self.field(this,"Months").int()?)),
            (DURATION,"parse")=>{
                let input=self.text(first()?)?.to_ascii_uppercase();
                let fail=||Fault::new("java/time/format/DateTimeParseException","invalid duration");
                let sign=if input.starts_with('-'){-1}else{1};
                let body=input.strip_prefix(['+','-']).unwrap_or(&input).strip_prefix('P').ok_or_else(fail)?;
                let (days,time)=if let Some((d,t))=body.split_once('D'){(d.parse::<i64>().map_err(|_|fail())?,t)}else{(0,body)};
                let nanos=if time.is_empty()&&body.ends_with('D'){0}else{
                    if !time.starts_with('T'){return Err(fail());}
                    format!("P{time}").parse::<jiff::SignedDuration>().map_err(|_|fail())?.as_nanos()
                };
                self.duration(sign*(i128::from(days)*i128::from(DAY_NANOS)+nanos))?
            }
            (MONTH_DAY,"from")=>{
                let source=first()?;
                if self.vm.heap.class(source)?==MONTH_DAY{return Ok(Some(source));}
                let date=self.zoned(source,Null)?;
                return self.time_api(Member::new(MONTH_DAY,"of","(II)Ljava/time/MonthDay;"),Null,&[Value::Int(date.month().into()),Value::Int(date.day().into())]);
            }
            (MONTH_DAY,"isBefore"|"isAfter"|"compareTo")=>{
                let order=self.text(this)?.cmp(self.text(first()?)?);
                match m.name{"isBefore"=>order.is_lt().into(),"isAfter"=>order.is_gt().into(),_=>Value::Int(order as i32)}
            }
            (MONTH_DAY,"format")=>{
                let date=format!("2000{}", &self.text(this)?[1..]).parse::<jiff::civil::Date>().map_err(invalid)?;
                let text=strtime::format(self.text(first()?)?,date).map_err(invalid)?;
                self.string(text)?
            }
            (MONTH_DAY,"parse"|"of")=>{
                let date=if m.name=="of"{
                    jiff::civil::Date::new(2000,first()?.int()?.try_into().map_err(invalid)?,arg(args,1)?.int()?.try_into().map_err(invalid)?)
                }else{
                    let spec=if let Some(&f)=args.get(1){self.text(f)?}else{"--%m-%d"};
                    jiff::civil::Date::strptime(format!("%Y {spec}"),format!("2000 {}",self.text(first()?)?))
                }.map_err(|e|Fault::new("java/time/format/DateTimeParseException",e.to_string()))?;
                let value=self.named(MONTH_DAY,&format!("--{:02}-{:02}",date.month(),date.day()))?;
                self.put(value,"month",Value::Int(date.month().into()))?;
                self.put(value,"day",Value::Int(date.day().into()))?;
                value
            }
            (MONTH_DAY,"getMonthValue")=>self.field(this,"month"),
            (MONTH_DAY,"getDayOfMonth")=>self.field(this,"day"),
            (LOCAL,"parse")=>{
                let input=self.text(first()?)?;
                let spec=if let Some(&f)=args.get(1){self.text(f)?}else{"ISO_LOCAL_DATE_TIME"};
                let parsed=if matches!(spec,"ISO_LOCAL_DATE_TIME"|"ISO_DATE_TIME"){
                    input.parse::<jiff::civil::DateTime>().map_err(|e|Fault::new("java/time/format/DateTimeParseException",e.to_string()))?
                }else{
                    self.parse_optional(arg(args,1)?,|fmt|parsing::parse(fmt,input)?.to_datetime())?
                };
                self.local_date_time(LOCAL,parsed.date(),parsed.time())?
            }
            (OFFSET_DATE,"parse")|(FORMAT,"parse") if m.class==OFFSET_DATE||args.len()==1&&self.text(this)?=="ISO_OFFSET_DATE_TIME"=>{
                let text=self.text(first()?)?;
                let invalid_date=||Fault::new("java/time/format/DateTimeParseException","invalid offset date-time");
                let spec=if let Some(&f)=args.get(1){self.text(f)?}else{"ISO_OFFSET_DATE_TIME"};
                let parsed=if !spec.starts_with("ISO_"){
                    Zoned::strptime(spec,text).map_err(|_|invalid_date())?
                }else{
                    let (_,time)=text.split_once(['T','t']).ok_or_else(invalid_date)?;
                    let start=time.find(['+','-','Z','z']).ok_or_else(invalid_date)?;
                    let offset=&time[start..];
                    let zone=if offset.eq_ignore_ascii_case("Z"){"UTC"}else{offset};
                    format!("{text}[{zone}]").parse::<Zoned>().map_err(|_|invalid_date())?
                };
                let offset=self.zone_offset(parsed.offset())?;
                let value=self.date_value(OFFSET_DATE,parsed.timestamp().as_millisecond())?;
                self.put(value,"submillis",Value::Int(parsed.subsec_nanosecond()%1_000_000))?;
                self.put(value,"zone",offset)?;
                value
            }
            (LOCAL,"from") if self.vm.heap.class(first()?)?==LOCAL=>first()?,
            (LOCAL,"from")=>self.virtual_call(first()?,"toLocalDateTime","()Ljava/time/LocalDateTime;",&[])?,
            (FORMAT_BUILDER,"<init>")=>{
                self.object_mut(this)?.data=Data::Text(String::new());
                Null
            }
            (FORMAT_BUILDER,"parseCaseInsensitive"|"parseCaseSensitive")=>{
                self.put(this,"ignoreCase",(m.name=="parseCaseInsensitive").into())?;
                this
            }
            (FORMAT_BUILDER,"optionalStart"|"optionalEnd")=>{
                let depth=self.field(this,"optionalDepth").int().unwrap_or_default();
                let opening=m.name=="optionalStart";
                if !opening&&depth==0{return Err(Fault::new("java/lang/IllegalStateException","no optional section to close"));}
                let next=if opening{depth+1}else{depth-1};
                if next>128{return Err(invalid("too many nested optional sections"));}
                if opening{
                    self.put(this,&format!("optionalStart{depth}"),Value::Int(self.text(this)?.len() as i32))?;
                }else{
                    let start=self.field(this,&format!("optionalStart{next}"));
                    let n=self.field(this,"sections").int().unwrap_or_default();
                    if n>=128{return Err(invalid("too many optional sections"));}
                    self.put(this,&format!("start{n}"),start)?;
                    self.put(this,&format!("end{n}"),Value::Int(self.text(this)?.len() as i32))?;
                    self.put(this,"sections",Value::Int(n+1))?;
                }
                self.put(this,"optionalDepth",Value::Int(next))?;
                this
            }
            (FORMAT_BUILDER,"appendValue"|"appendPattern"|"appendLiteral"|"append")=>{
                let arg=first()?;
                let piece=match m.name{
                    "appendValue"=>{
                        let spec=match self.text(arg)?{
                            "YEAR"|"YEAR_OF_ERA"=>"Y","MONTH_OF_YEAR"=>"m","DAY_OF_MONTH"=>"d","DAY_OF_YEAR"=>"j","HOUR_OF_DAY"=>"H","MINUTE_OF_HOUR"=>"M","SECOND_OF_MINUTE"=>"S","NANO_OF_SECOND"|"MILLI_OF_SECOND"=>"f",
                            _=>return Err(invalid("unsupported temporal field"))
                        };
                        if args.len()==1{format!("%-{spec}")}else{
                            let width=args[1].int()?;
                            if !(1..=19).contains(&width){return Err(invalid("invalid field width"));}
                            if spec=="f"{format!("%{width}f")}else{format!("%0{width}{spec}")}
                        }
                    }
                    "appendLiteral"=>match arg{
                        Value::Int(ch)=>char::from_u32(ch as u32).ok_or_else(||invalid("invalid literal"))?.to_string(),
                        _=>self.text(arg)?.to_owned()
                    }.replace('%',"%%"),
                    "appendPattern"=>pattern(self.text(arg)?)?,
                    _=>match self.text(arg)?{
                        "ISO_LOCAL_DATE"=>"%Y-%m-%d","ISO_LOCAL_TIME"=>"%H:%M:%S","ISO_LOCAL_DATE_TIME"=>"%Y-%m-%dT%H:%M:%S",
                        "BASIC_ISO_DATE"=>"%Y%m%d",spec=>spec
                    }.to_owned()
                };
                if self.text(this)?.len()+piece.len()>65535{return Err(invalid("date pattern too long"));}
                if let Data::Text(text)=&mut self.object_mut(this)?.data{text.push_str(&piece);}
                this
            }
            (FORMAT_BUILDER,"toFormatter")=>{
                while self.field(this,"optionalDepth").int().unwrap_or_default()>0{
                    self.time_api(Member::new(FORMAT_BUILDER,"optionalEnd","()Ljava/time/format/DateTimeFormatterBuilder;"),this,&[])?;
                }
                let formatter=self.copy_object(this,FORMAT)?;
                if let Some(&locale)=args.first(){self.put(formatter,"locale",locale)?;}
                formatter
            }
            (clock::CLOCK|clock::SOURCE,_)=>return self.clock_api(m,this,args),
            (FORMAT,"ofLocalizedDate"|"ofLocalizedTime"|"ofLocalizedDateTime")=>{
                let style=self.text(first()?)?;
                let spec=match m.name {
                    "ofLocalizedDate"=>localized(style,true)?.to_owned(),
                    "ofLocalizedTime"=>localized(style,false)?.to_owned(),
                    _=>{
                        let clock=self.text(args.get(1).copied().unwrap_or(first()?))?;
                        combined_date(style,clock)?
                    }
                };
                self.allocate(FORMAT,Data::Text(pattern(&spec)?))?
            }
            ("java/text/DateFormat","<init>")=>{
                self.put(this,"lenient",true.into())?;
                Null
            }
            ("java/text/DateFormat"|"java/text/SimpleDateFormat","getDateInstance"|"getTimeInstance"|"getDateTimeInstance"|"getInstance")=>{
                let style=date_style(args.first())?;
                let spec=match m.name{
                    "getInstance"=>combined_date("SHORT","SHORT")?,
                    "getDateTimeInstance"=>combined_date(style,date_style(args.get(1))?)?,
                    _=>localized(style,m.name=="getDateInstance")?.to_owned(),
                };
                let formatter=self.allocate(SIMPLE,Data::Text(pattern(&spec)?))?;
                let original=self.string(spec)?;
                self.put(formatter,"pattern",original)?;
                self.default_year_start(formatter)?;
                formatter
            }
            (FORMAT, "ofPattern") | (SIMPLE, "<init>" | "applyPattern"|"applyLocalizedPattern") => {
                let original=if args.is_empty(){self.string(combined_date("SHORT","SHORT")?)?}else{first()?};
                let spec = pattern(self.text(original)?)?;
                if this == Null { self.allocate(FORMAT, Data::Text(spec))? } else {
                    self.object_mut(this)?.data = Data::Text(spec);
                    self.put(this,"pattern",original)?;
                    if m.name=="<init>"{self.default_year_start(this)?;}
                    Null
                }
            }
            (SIMPLE | "java/text/DateFormat", "parse" | "parseObject") => self.parse_date(this, args)?,
            (SIMPLE, "toPattern" | "toLocalizedPattern")=>self.field(this,"pattern"),
            (SIMPLE,"set2DigitYearStart")=>{
                let date=first()?;
                self.object(date)?;
                self.put(this,"yearStart",self.field(date,"millis"))?;
                Null
            }
            (SIMPLE,"get2DigitYearStart")=>self.date_value(DATE,self.field(this,"yearStart").long()?)?,
            (SIMPLE|"java/text/DateFormat","isLenient")=>self.object(this)?.get("lenient").unwrap_or(true.into()),
            (SIMPLE|"java/text/DateFormat","setLenient")=>{self.put(this,"lenient",first()?)?;Null}
            (SIMPLE|"java/text/DateFormat"|CALENDAR|GREGORIAN,"getTimeZone")=>{
                let zone=self.field(this,"zone");
                if zone==Null{self.allocate(TIMEZONE,Data::Text(TimeZone::system().iana_name().unwrap_or("UTC").into()))?}else{zone}
            }
            (ZONE | OFFSET, "systemDefault") => self.named(ZONE, TimeZone::system().iana_name().unwrap_or("UTC"))?,
            (ZONE, "of") if self.text(first()?)?.starts_with(['+','-'])||self.text(first()?)?=="Z"=>{
                return self.time_api(Member::new(OFFSET,"of",m.descriptor),this,args);
            }
            (ZONE, "of") => {
                let name = self.text(first()?)?.to_owned();
                TimeZone::get(&name).map_err(invalid)?;
                self.named(ZONE, &name)?
            }
            (ZONE|OFFSET,"getRules")=>{
                let rules=self.named(RULES,&self.text(this)?.to_owned())?;
                if let Value::Int(seconds)=self.field(this,"seconds"){self.put(rules,"seconds",Value::Int(seconds))?;}
                rules
            }
            (RULES,"isFixedOffset")=>{
                let rules=self.zone_rules(this)?;
                (rules.to_fixed_offset().is_ok()||rules.preceding(Timestamp::now()).next().is_none()&&rules.following(Timestamp::now()).next().is_none()).into()
            }
            (RULES,"getOffset")=>{
                let time=self.zoned(first()?,this)?;
                self.zone_offset(time.offset())?
            }
            (OFFSET,"of")=>{
                let input=self.text(first()?)?;
                let offset=if matches!(input,"Z"|"-00:00"|"+00:00"){jiff::tz::Offset::UTC}else{
                    let normalized=if input.len()==2&&input.starts_with(['+','-'])&&input.is_ascii(){format!("{}0{}",&input[..1],&input[1..])}else{input.to_owned()};
                    let bad=||Fault::new("java/time/DateTimeException","invalid zone offset");
                    if !normalized.starts_with(['+','-'])||!matches!(normalized.len(),3|5|6|7|9){return Err(bad());}
                    let spec=if normalized.contains(':'){"%:z"}else{"%z"};
                    let normalized=if normalized.len()==3{format!("{normalized}00")}else{normalized};
                    strtime::parse(spec,&normalized).map_err(|_|bad())?.offset().ok_or_else(bad)?
                };
                self.zone_offset(offset)?
            }
            (OFFSET,"getTotalSeconds")=>self.field(this,"seconds"),
            (ZONE|OFFSET, "getId") => self.string(self.text(this)?.to_owned())?,
            (FORMAT,"getResolverStyle")=>match self.field(this,"resolver"){
                Null=>self.library_enum(RESOLVER,if self.text(this)?.starts_with("ISO_"){"STRICT"}else{"SMART"},STYLES)?,
                style=>style
            },
            (FORMAT,"withResolverStyle")=>{
                let format=self.copy_object(this,FORMAT)?;
                self.put(format,"resolver",first()?)?;
                format
            }
            (FORMAT,"withZone"|"withLocale"|"localizedBy")=>{
                let format=self.copy_object(this,FORMAT)?;
                self.put(format,if m.name=="withZone"{"zone"}else{"locale"},first()?)?;
                format
            }
            (INSTANT,"until") if args.len()==1=>self.duration(self.epoch_nanos(first()?)?-self.epoch_nanos(this)?)?,
            (INSTANT|LOCAL|ZONED|OFFSET_DATE|DAY,method) if method.starts_with("plus")||method.starts_with("minus")=>{
                let subtract=method.starts_with("minus");
                let unit=&method[if subtract{5}else{4}..];
                if unit.is_empty()&&args.len()==1&&self.vm.heap.class(first()?).ok()==Some(PERIOD){
                    let period=first()?;
                    let months=self.virtual_call(period,"toTotalMonths","()J",&[])?;
                    let days=Long(i64::from(self.field(period,"Days").int()?));
                    let mut value=this;
                    for (unit,count) in [("Months",months),("Days",days)]{
                        if count!=Long(0){
                            let descriptor=format!("(J){}",m.result());
                            value=self.virtual_call(value,&format!("{method}{unit}"),&descriptor,&[count])?;
                        }
                    }
                    return Ok(Some(value));
                }
                let exact=args.len()==1&&matches!(first()?,Value::Ref(_))&&self.vm.heap.class(first()?)?==DURATION;
                if exact&&m.class==DAY{return Err(Fault::new("java/time/temporal/UnsupportedTemporalTypeException","Unsupported unit: Seconds"));}
                let raw=if exact{0}else{first()?.long()?};
                let amount=if subtract{raw.checked_neg().ok_or_else(||invalid("temporal overflow"))?}else{raw};
                let nanos=match unit{
                    _ if exact=>{
                        let offset=self.duration_value(first()?)?;
                        self.epoch_nanos(this)?+if subtract{-offset}else{offset}
                    }
                    "Days"|"Weeks"|"Months"|"Years" if m.class!=INSTANT=>{
                        let field=match unit{"Days"=>5,"Weeks"=>3,"Months"=>2,_=>1};
                        adjust(self.zoned(this,Null)?,field,amount)?.timestamp().as_nanosecond()
                            +i128::from(self.field(this,"submillis").int().unwrap_or_default())
                    }
                    _=>{
                        let scale=if unit.is_empty()&&args.len()==2{chrono_unit(self.text(args[1])?)?}
                            else{duration_unit(&format!("of{unit}")).ok_or_else(||Fault::missing(&m))?};
                        if scale>chrono_unit("DAYS")?{return Err(invalid("unit is not an exact duration"));}
                        self.epoch_nanos(this)?+i128::from(amount)*scale
                    }
                };
                if m.class==INSTANT{return self.instant_nanos(Null,nanos).map(Some);}
                let millis=nanos.div_euclid(1_000_000).try_into().map_err(|_|invalid("temporal overflow"))?;
                let time=self.date_value(m.class,millis)?;
                self.put(time,"zone",self.field(this,"zone"))?;
                self.put(time,"submillis",Value::Int(nanos.rem_euclid(1_000_000) as i32))?;
                time
            }
            (INSTANT|LOCAL|ZONED|OFFSET_DATE|DAY,"isBefore"|"isAfter"|"isEqual"|"compareTo")=>{
                let order=self.epoch_nanos(this)?.cmp(&self.epoch_nanos(first()?)?);
                match m.name{
                    "isBefore"=>order.is_lt().into(),
                    "isAfter"=>order.is_gt().into(),
                    "isEqual"=>order.is_eq().into(),
                    _=>Value::Int(order as i32),
                }
            }
            (INSTANT | LOCAL | ZONED | OFFSET_DATE | DAY | TIME, "now") => self.clock_now(m.class,args.first().copied().unwrap_or_default())?,
            (LOCAL|ZONED|OFFSET_DATE|DAY,method) if matches!(method,"withYear"|"withMonth"|"withDayOfMonth"|"withDayOfYear"|"withHour"|"withMinute"|"withSecond"|"withNano")=>{
                let time=self.zoned(this,Null)?;
                let n=first()?.int()?;
                let small=||i8::try_from(n).map_err(invalid);
                let t=match method{
                    "withYear"=>adjust(time.clone(),1,i64::from(n)-i64::from(time.year()))?,
                    "withMonth"=>{
                        if !(1..=12).contains(&n){return Err(invalid("month out of range"));}
                        adjust(time.clone(),2,i64::from(n)-i64::from(time.month()))?
                    }
                    _=>{
                        let fields=time.with();
                        match method{
                            "withDayOfMonth"=>fields.day(small()?),
                            "withDayOfYear"=>fields.day_of_year(i16::try_from(n).map_err(invalid)?),
                            "withHour"=>fields.hour(small()?),
                            "withMinute"=>fields.minute(small()?),
                            "withSecond"=>fields.second(small()?),
                            _=>fields.subsec_nanosecond(n),
                        }.build().map_err(invalid)?
                    }
                };
                let out=self.date_value(m.class,t.timestamp().as_millisecond())?;
                self.put(out,"zone",self.field(this,"zone"))?;
                self.put(out,"submillis",if method=="withNano"{Value::Int(n.rem_euclid(1_000_000))}else{self.field(this,"submillis")})?;
                out
            }
            (LOCAL|ZONED|OFFSET_DATE,"toLocalTime")|(SQL_TIME,"toLocalTime")=>self.local_time(self.local_nanos(this)?)?,
            (TIME,"ofNanoOfDay")=>self.local_time(first()?.long()?)?,
            (TIME,"ofSecondOfDay")=>self.local_time(first()?.long()?.checked_mul(1_000_000_000).ok_or_else(||invalid("invalid second"))?)?,
            (TIME,"of"|"parse")=>{
                let time=if m.name=="of"{self.civil_time(args)?}else if let Some(&formatter)=args.get(1)&&!matches!(self.text(formatter)?,"ISO_LOCAL_TIME"|"ISO_TIME"){
                    let input=self.text(first()?)?;
                    self.parse_optional(formatter,|spec|parsing::parse(spec,input)?.to_time())?
                }else{
                    let text=self.text(first()?)?;
                    let invalid=||Fault::new("java/time/format/DateTimeParseException",text);
                    let (clock,fraction)=text.split_once('.').unwrap_or((text,""));
                    if !matches!(clock.len(),5|8)||clock.as_bytes()[2]!=b':'||clock.len()==8&&clock.as_bytes()[5]!=b':'
                        ||fraction.len()>9||clock.len()==5&&text.contains('.')||!fraction.bytes().all(|c|c.is_ascii_digit()){
                        return Err(invalid());
                    }
                    text.trim_end_matches('.').parse::<jiff::civil::Time>().map_err(|_|invalid())?
                };
                let nanos=((i64::from(time.hour())*60+i64::from(time.minute()))*60+i64::from(time.second()))*1_000_000_000+i64::from(time.subsec_nanosecond());
                self.local_time(nanos)?
            }
            (TIME,"toNanoOfDay"|"toSecondOfDay"|"getHour"|"getMinute"|"getSecond"|"getNano")=>{
                let n=self.local_nanos(this)?;
                let seconds=(n/1_000_000_000) as i32;
                match m.name{
                    "toNanoOfDay"=>Long(n),
                    "toSecondOfDay"=>Value::Int(seconds),
                    "getHour"=>Value::Int(seconds/3600),
                    "getMinute"=>Value::Int(seconds/60%60),
                    "getSecond"=>Value::Int(seconds%60),
                    _=>Value::Int((n%1_000_000_000) as i32),
                }
            }
            (LOCAL,"of") if args.len()==2=>
                self.combine_date_time(first()?,arg(args,1)?)?,
            (DAY,"atTime") if args.len()==1=>self.combine_date_time(this,first()?)?,
            (DAY,"atTime")=>self.local_date_time(LOCAL,self.zoned(this,Null)?.date(),self.civil_time(args)?)?,
            (TIME,"atDate")=>self.combine_date_time(first()?,this)?,
            (ZONED,"getZone")=>{
                let zone=self.field(this,"zone");
                if zone==Null{self.named(ZONE,TimeZone::system().iana_name().unwrap_or("UTC"))?}else{zone}
            }
            ("java/time/temporal/TemporalAdjusters","previousOrSame"|"previous"|"nextOrSame"|"next")=>{
                let adjuster=self.new_object("java/time/temporal/TemporalAdjuster")?;
                let day=self.field(first()?,"ordinal");
                if day==Null{return Err(Fault::null());}
                self.put(adjuster,"weekday",day)?;
                self.put(adjuster,"backwards",m.name.starts_with("previous").into())?;
                self.put(adjuster,"same",m.name.ends_with("OrSame").into())?;
                adjuster
            }
            (DAY|LOCAL|ZONED|OFFSET_DATE,"with") if self.field(first()?,"weekday")!=Null=>{
                let adjuster=first()?;
                let current=i32::from(self.zoned(this,Null)?.weekday().to_monday_zero_offset());
                let direction=if self.field(adjuster,"backwards").truth(){-1}else{1};
                let mut days=((self.field(adjuster,"weekday").int()?-current)*direction).rem_euclid(7);
                if days==0&&!self.field(adjuster,"same").truth(){days=7;}
                if days==0{this}else{
                    return self.time_api(Member::new(m.class,"plusDays","(J)Ljava/time/temporal/Temporal;"),this,&[Long(i64::from(direction*days))]);
                }
            }
            (LOCAL|ZONED|OFFSET_DATE,"with") if args.len()==1=>{
                let adjuster=first()?;
                let original=self.zoned(this,Null)?;
                let t=match self.vm.heap.class(adjuster)?{
                    "java/time/DayOfWeek"=>{
                        let current=i32::from(original.weekday().to_monday_zero_offset());
                        let days=self.field(adjuster,"ordinal").int()?-current;
                        return self.time_api(Member::new(m.class,"plusDays","(J)Ljava/time/temporal/Temporal;"),this,&[Long(days.into())]);
                    }
                    TIME=>original.with().time(self.clock_time(adjuster)?).build().map_err(invalid)?,
                    DAY=>original.with().date(self.zoned(adjuster,Null)?.date()).build().map_err(invalid)?,
                    _=>return self.virtual_call(adjuster,"adjustInto","(Ljava/time/temporal/Temporal;)Ljava/time/temporal/Temporal;",&[this]).map(Some)
                };
                let value=self.date_value(m.class,t.timestamp().as_millisecond())?;
                self.put(value,"zone",self.field(this,"zone"))?;
                self.put(value,"submillis",Value::Int(t.subsec_nanosecond()%1_000_000))?;
                value
            }
            (LOCAL|DAY|ZONED,"of") if m.class!=ZONED||args.len()==8=>{
                let year = first()?.int()?;
                if !(-999999999..=999999999).contains(&year) {
                    return Err(Fault::new("java/time/DateTimeException", "year out of range"));
                }
                let civil_year = if (-9998..=9998).contains(&year) { year } else { 2000 + year.rem_euclid(400) };
                let cycles = (year - civil_year) / 400;
                let month=match arg(args,1)?{
                    Value::Int(m)=>m,other=>self.field(other,"ordinal").int()?.saturating_add(1)
                }.try_into().map_err(invalid)?;
                let day=arg(args,2)?.int()?.try_into().map_err(invalid)?;
                let date = jiff::civil::Date::new(civil_year as i16, month, day).map_err(invalid)?;
                let time = self.civil_time(&args[3..])?;
                let zone = if m.class == ZONED { arg(args, 7)? } else { Null };
                if m.class == ZONED && zone == Null { return Err(Fault::null()); }
                let at = date.to_datetime(time).to_zoned(self.zone_rules(zone)?).map_err(invalid)?;
                let nanos = at.timestamp().as_nanosecond() + i128::from(cycles) * i128::from(CYCLE_MILLIS) * 1_000_000;
                let out = self.new_object(m.class)?;
                if zone != Null { self.put(out, "zone", zone)?; }
                self.instant_nanos(out, nanos)?
            }
            (DAY,"ofEpochDay")=>{
                let at=Timestamp::from_second(first()?.long()?.checked_mul(86_400).ok_or_else(||invalid("invalid epoch day"))?).map_err(invalid)?;
                let date=Zoned::new(at,TimeZone::UTC).date();
                self.local_date_time(DAY,date,jiff::civil::Time::MIN)?
            }
            (LOCAL|ZONED|OFFSET_DATE,"toLocalDate")|(ZONED|OFFSET_DATE,"toLocalDateTime")=>{
                let civil=self.zoned(this,Null)?.datetime();
                let day=m.name=="toLocalDate";
                let target=if day{civil.date().at(0,0,0,0)}else{civil};
                let instant=target.to_zoned(TimeZone::system()).map_err(invalid)?.timestamp();
                let date=self.date_value(if day{DAY}else{LOCAL},instant.as_millisecond())?;
                if !day{self.put(date,"submillis",self.field(this,"submillis"))?;}
                date
            }
            (DAY,"atStartOfDay")=>{
                let zone=args.first().copied().unwrap_or_default();
                let date=self.zoned(this,Null)?.date();
                let start=date.at(0,0,0,0).to_zoned(self.zone_rules(zone)?).map_err(invalid)?;
                let value=self.date_value(if zone==Null{LOCAL}else{ZONED},start.timestamp().as_millisecond())?;
                if zone!=Null{self.put(value,"zone",zone)?;}
                value
            }
            (DAY,"toEpochDay")=>{
                let date=self.zoned(this,Null)?.date();
                Long(date.at(0,0,0,0).to_zoned(TimeZone::UTC).map_err(invalid)?.timestamp().as_second()/86400)
            }
            (LOCAL,"ofEpochSecond")=>{
                let nanos=arg(args,1)?.int()?;
                if !(0..=999_999_999).contains(&nanos){return Err(invalid("invalid nanoseconds"));}
                let stamp=Timestamp::new(first()?.long()?,nanos).map_err(invalid)?;
                let civil=Zoned::new(stamp,self.zone_rules(arg(args,2)?)?).datetime();
                let at=civil.to_zoned(TimeZone::system()).map_err(invalid)?;
                let value=self.date_value(LOCAL,at.timestamp().as_millisecond())?;
                self.put(value,"submillis",Value::Int(nanos%1_000_000))?;
                value
            }
            (LOCAL|DAY|ZONED|OFFSET_DATE|INSTANT,"until")|("java/time/temporal/ChronoUnit","between")=>{
                let (from,to,unit)=if m.name=="until"{(this,first()?,arg(args,1)?)}else{(first()?,arg(args,1)?,this)};
                let name=self.text(unit)?;
                let scale=chrono_unit(name)?;
                let count=if matches!(name,"MONTHS"|"YEARS"|"DECADES"|"CENTURIES"|"MILLENNIA"){
                    let a=self.zoned(from,Null)?.datetime();
                    let b=self.zoned(to,Null)?.datetime();
                    let months=|d:jiff::civil::DateTime|i64::from(d.year())*12+i64::from(d.month());
                    let mut diff=months(b)-months(a);
                    let position=|d:jiff::civil::DateTime|(d.day(),d.time());
                    if diff>0 && position(b)<position(a){diff-=1;}
                    if diff<0 && position(b)>position(a){diff+=1;}
                    i128::from(diff)/(scale/chrono_unit("MONTHS")?)
                }else{
                    (self.epoch_nanos(to)?-self.epoch_nanos(from)?)/scale
                };
                Long(count.try_into().map_err(|_|invalid("interval overflow"))?)
            }
            (LOCAL,"atZone"|"atOffset"|"toEpochSecond"|"toInstant")=>{
                let zone=first()?;
                let civil=self.zoned(this,Null)?.datetime();
                let time=civil.to_zoned(self.zone_rules(zone)?).map_err(invalid)?;
                if m.name=="toEpochSecond"{return Ok(Some(Long(time.timestamp().as_second())));}
                let target=match m.name{"toInstant"=>INSTANT,"atOffset"=>OFFSET_DATE,_=>ZONED};
                let out=self.date_value(target,time.timestamp().as_millisecond())?;
                if target!=INSTANT{self.put(out,"zone",zone)?;}
                self.put(out,"submillis",self.field(this,"submillis"))?;
                out
            }
            (LOCAL|ZONED|OFFSET_DATE|DAY,"getMonth"|"getDayOfWeek"|"getYear"|"getMonthValue"|"getDayOfYear"|"getDayOfMonth"|"getHour"|"getMinute"|"getSecond"|"getNano")=>{
                let time=self.zoned(this,Null)?;
                match m.name {
                    "getYear" => Value::Int(i32::from(time.year()) + self.civil_millis(this)?.1),
                    "getMonth"=>self.enum_at("java/time/Month",i32::from(time.month())-1)?,
                    "getDayOfWeek"=>self.enum_at("java/time/DayOfWeek",i32::from(time.weekday().to_monday_zero_offset()))?,
                    "getMonthValue"=>Value::Int(i32::from(time.month())),
                    "getNano" => Value::Int(self.epoch_nanos(this)?.rem_euclid(1_000_000_000) as i32),
                    name=>Value::Int(calendar_field(&time,match name{"getDayOfYear"=>6,"getDayOfMonth"=>5,"getHour"=>11,"getMinute"=>12,_=>13})?),
                }
            }
            ("java/time/Month"|"java/time/DayOfWeek","of")=>self.enum_at(m.class,first()?.int()?.saturating_sub(1))?,
            ("java/time/Month"|"java/time/DayOfWeek","getValue")=>Value::Int(self.field(this,"ordinal").int()?+1),
            (TIMEZONE,"getOffset") if args.len()==1=>{
                let instant=Timestamp::from_millisecond(first()?.long()?).map_err(invalid)?;
                Value::Int(self.zone_rules(this)?.to_offset(instant).seconds()*1000)
            }
            (TIMEZONE,"getDefault")=>self.allocate(TIMEZONE,Data::Text(TimeZone::system().iana_name().unwrap_or("UTC").into()))?,
            (TIMEZONE,"setID")=>{self.put(this,"id",first()?)?;Null}
            (TIMEZONE,"getTimeZone")=>{
                let name=self.text(first()?)?.to_owned();
                self.allocate(TIMEZONE,Data::Text(if TimeZone::get(&name).is_ok(){name}else{"GMT".into()}))?
            }
            (TIMEZONE,"toZoneId")=>self.named(ZONE,&self.text(this)?.to_owned())?,
            (TIMEZONE,"getID")=>match self.field(this,"id"){Null=>self.string(self.text(this)?.to_owned())?,v=>v},
            (CALENDAR|GREGORIAN,"<init>"|"getInstance")=>{
                let calendar=if this==Null{self.new_object(GREGORIAN)?}else{this};
                self.put(calendar,"millis",Long(Timestamp::now().as_millisecond()))?;
                if let Some(&zone)=args.first() && self.vm.heap.class(zone).ok()==Some(TIMEZONE){self.put(calendar,"zone",zone)?;}
                if matches!(args.len(),3|5|6)&&matches!(args[0],Value::Int(_)){
                    self.calendar_set(calendar,args)?;
                }
                if this==Null{calendar}else{Null}
            }
            (CALENDAR|GREGORIAN,"set") if matches!(args.len(),3|5|6)=>{self.calendar_set(this,args)?;Null}
            (CALENDAR|GREGORIAN,"isLenient")=>self.object(this)?.get("lenient").unwrap_or(true.into()),
            (CALENDAR|GREGORIAN,"setLenient")=>{self.put(this,"lenient",first()?)?;Null}
            (CALENDAR|GREGORIAN,"get")=>Value::Int(calendar_field(&self.zoned(this,Null)?,first()?.int()?)?),
            (CALENDAR|GREGORIAN,"getTime")=>self.date_value(DATE,self.field(this,"millis").long()?)?,
            (CALENDAR|GREGORIAN,"getTimeInMillis")=>self.field(this,"millis"),
            (CALENDAR|GREGORIAN,"setTimeInMillis"|"setTime"|"clear")=>{
                let millis=match m.name {"setTime"=>self.field(first()?,"millis"),"clear"=>Long(0),_=>first()?};
                self.put(this,"millis",millis)?;
                Null
            }
            (CALENDAR|GREGORIAN,"add"|"set") if args.len()==2=>{
                let mut time=self.zoned(this,Null)?;
                let field=first()?.int()?;
                let mut amount=args[1].int()?;
                if m.name=="set"{amount=amount.checked_sub(calendar_field(&time,field)?).ok_or_else(||invalid("calendar overflow"))?;}
                time=adjust(time,field,amount.into())?;
                self.put(this,"millis",Long(time.timestamp().as_millisecond()))?;
                Null
            }
            (CALENDAR|GREGORIAN,"before"|"after") if !self.is_instance(first()?,CALENDAR)?=>false.into(),
            (CALENDAR|GREGORIAN|DATE|SQL_DATE|SQL_TIME|SQL_TIMESTAMP,"before"|"after"|"compareTo")=>{
                let left=self.field(this,"millis").long()?;
                let right=self.field(first()?,"millis").long()?;
                let key=|value:Value,millis:i64| (millis,self.field(value,"submillis").int().unwrap_or_default());
                let order=key(this,left).cmp(&key(first()?,right));
                match m.name {"before"=>order.is_lt().into(),"after"=>order.is_gt().into(),_=>Value::Int(order as i32)}
            }
            (DATE|SQL_TIMESTAMP,"from")|(SQL_TIMESTAMP,"toInstant"|"valueOf") if m.name!="valueOf"||m.descriptor.starts_with("(Ljava/time/LocalDateTime;")=>{
                let source=if m.name=="toInstant"{this}else{first()?};
                if source==Null{return Err(Fault::null());}
                let class=if m.name=="toInstant"{INSTANT}else{m.class};
                let at=self.date_value(class,self.field(source,"millis").long()?)?;
                if class!=DATE{self.put(at,"submillis",self.field(source,"submillis"))?;}
                at
            }
            (SQL_TIMESTAMP,"valueOf") if m.descriptor.starts_with("(Ljava/lang/String;")=>{
                let text=self.text(first()?)?;
                let nanos=sql_timestamp(text).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","Timestamp format must be yyyy-mm-dd hh:mm:ss[.fffffffff]"))?;
                let stamp=self.date_value(SQL_TIMESTAMP,nanos.div_euclid(1_000_000) as i64)?;
                self.put(stamp,"submillis",Value::Int(nanos.rem_euclid(1_000_000) as i32))?;
                stamp
            }
            (SQL_TIMESTAMP,"setNanos")=>{
                let nanos=first()?.int()?;
                if !(0..1_000_000_000).contains(&nanos){return Err(invalid("nanoseconds out of range"));}
                let millis=self.field(this,"millis").long()?;
                self.put(this,"millis",Long(millis.wrapping_sub(millis.rem_euclid(1000)).wrapping_add(i64::from(nanos/1_000_000))))?;
                self.put(this,"submillis",Value::Int(nanos%1_000_000))?;
                Null
            }
            (SQL_TIMESTAMP,"getNanos")|(INSTANT,"getNano")=>Value::Int(self.epoch_nanos(this)?.rem_euclid(1_000_000_000) as i32),
            (SQL_TIMESTAMP|SQL_TIME|SQL_DATE,"toString")=>{
                let at=self.zoned(this,Null)?;
                let s=match m.class{
                    SQL_DATE=>at.date().to_string(),
                    SQL_TIME=>at.strftime("%H:%M:%S").to_string(),
                    _=>{
                        let nanos=self.virtual_call(this,"getNanos","()I",&[])?.int()?;
                        let fraction=format!("{nanos:09}");
                        format!("{}.{:0<1}",at.strftime("%F %T"),fraction.trim_end_matches('0'))
                    }
                };
                self.string(s)?
            }
            (DATE|SQL_DATE|SQL_TIME|SQL_TIMESTAMP, "<init>") => {
                let millis = args.first().copied().unwrap_or_else(|| Long(Timestamp::now().as_millisecond()));
                self.put(this, "millis", millis)?;
                Null
            }
            (DATE|SQL_TIMESTAMP|SQL_TIME|SQL_DATE, "setTime") => { self.put(this, "millis", first()?)?; self.put(this,"submillis",Value::Int(0))?; Null }
            (INSTANT, "parse") => {
                let timestamp = self.text(first()?)?.parse::<Timestamp>()
                    .map_err(|_| Fault::new("java/time/format/DateTimeParseException", "invalid ISO instant"))?;
                self.instant_nanos(Null, timestamp.as_nanosecond())?
            }
            (INSTANT, "ofEpochMilli") => self.date_value(INSTANT, first()?.long()?)?,
            (INSTANT, "ofEpochSecond") => {
                let nanos=args.get(1).copied().unwrap_or(Long(0)).long()?;
                self.instant_nanos(Null,i128::from(first()?.long()?)*1_000_000_000+i128::from(nanos))?
            }
            (ZONED|OFFSET_DATE,"toEpochSecond") | (INSTANT, "getEpochSecond") => Long(self.epoch_nanos(this)?.div_euclid(1_000_000_000) as i64),
            (INSTANT, "toEpochMilli") => Long(self.epoch_nanos(this)?.div_euclid(1_000_000).try_into().map_err(|_|Fault::new("java/lang/ArithmeticException","long overflow"))?),
            (DATE|SQL_TIMESTAMP|SQL_TIME|SQL_DATE, "getTime") => self.field(this, "millis"),
            (DATE | ZONED | OFFSET_DATE, "toInstant") => self.instant_nanos(Null, self.epoch_nanos(this)?)?,
            (INSTANT,"atZone"|"atOffset")|(LOCAL|ZONED|OFFSET_DATE,"ofInstant")=>{
                let (instant,zone)=if this==Null{(first()?,arg(args,1)?)}else{(this,first()?)};
                let zoned=self.zoned(instant,zone)?;
                let local=m.class==LOCAL;
                let at=if local{zoned.datetime().to_zoned(TimeZone::system()).map_err(invalid)?}else{zoned};
                let target=if local{LOCAL}else if m.class==OFFSET_DATE||m.name=="atOffset"{OFFSET_DATE}else{ZONED};
                let time=self.date_value(target,at.timestamp().as_millisecond())?;
                self.put(time,"submillis",self.field(instant,"submillis"))?;
                if !local{self.put(time,"zone",zone)?;}
                time
            }
            (LOCAL | DAY | ZONED | OFFSET_DATE | TIME, "format") => self.format_date(first()?, this)?,
            (SIMPLE | "java/text/DateFormat" | CALENDAR | GREGORIAN,"setTimeZone")=>{
                if first()?==Null{return Err(Fault::null());}
                self.put(this,"zone",first()?)?;
                Null
            }
            (FORMAT | SIMPLE | "java/text/DateFormat" | "java/text/Format", "format") => self.format_date(this, first()?)?,
            ("java/time/temporal/ChronoUnit",name) if this!=Null=>{
                let duration=chrono_unit(self.text(this)?)?;
                let day=86400*1_000_000_000i128;
                let forever=duration==chrono_unit("FOREVER")?;
                match name{
                    "getDuration"=>self.duration(duration)?,
                    "isDurationEstimated"=>(duration>=day).into(),
                    "isDateBased"=>(duration>=day&&!forever).into(),
                    "isTimeBased"=>(duration<day).into(),
                    _=>return Ok(None)
                }
            }
            (DURATION,"of")=>{
                let unit=arg(args,1)?;
                let scale=if self.vm.heap.class(unit)?=="java/time/temporal/ChronoUnit"{
                    let scale=chrono_unit(self.text(unit)?)?;
                    if scale>chrono_unit("DAYS")?{return Err(invalid("unit must have exact duration"));}
                    scale
                }else{
                    if self.virtual_call(unit,"isDurationEstimated","()Z",&[])?.truth(){return Err(invalid("unit must have exact duration"));}
                    let step=self.virtual_call(unit,"getDuration","()Ljava/time/Duration;",&[])?;
                    self.duration_value(step)?
                };
                let value=scale.checked_mul(i128::from(first()?.long()?)).ok_or_else(||Fault::new("java/lang/ArithmeticException","duration overflow"))?;
                self.duration(value)?
            }
            (DURATION,"between")=>{
                self.duration(self.epoch_nanos(arg(args,1)?)?-self.epoch_nanos(first()?)?)?
            }
            (DURATION|TIME,"truncatedTo")=>{
                let unit=first()?;
                let unit=if self.vm.heap.class(unit)?=="java/time/temporal/ChronoUnit"{
                    chrono_unit(self.text(unit)?)?
                }else{
                    let duration=self.virtual_call(unit,"getDuration","()Ljava/time/Duration;",&[])?;
                    self.duration_value(duration)?
                };
                if unit<=0||unit>i128::from(DAY_NANOS)||i128::from(DAY_NANOS)%unit!=0{
                    return Err(Fault::new("java/time/temporal/UnsupportedTemporalTypeException","unit must divide a standard day"));
                }
                if m.class==TIME{
                    let nanos=self.local_nanos(this)?;
                    self.local_time(nanos/unit as i64*unit as i64)?
                }else{
                    let nanos=self.duration_value(this)?;
                    self.duration(nanos/unit*unit)?
                }
            }
            (DURATION,"dividedBy")=>{
                let input=self.duration_value(this)?;
                let divisor=if m.result()=="J"{self.duration_value(first()?)?}else{i128::from(first()?.long()?)};
                let quotient=input.checked_div(divisor).ok_or_else(||Fault::new("java/lang/ArithmeticException","division by zero"))?;
                if m.result()=="J"{Long(i64::try_from(quotient).map_err(|_|Fault::new("java/lang/ArithmeticException","duration overflow"))?)}else{self.duration(quotient)?}
            }
            (DURATION,"compareTo")=>Value::Int(self.duration_value(this)?.cmp(&self.duration_value(first()?)?) as i32),
            (DURATION,"isPositive")=>(self.duration_value(this)?>0).into(),
            (DURATION,"abs"|"negated")=>{
                let n=self.duration_value(this)?;
                self.duration(if m.name=="abs"{n.abs()}else{-n})?
            }
            (DURATION,"plus"|"minus") if args.len()==1=>{
                let left=self.duration_value(this)?;
                let right=self.duration_value(first()?)?;
                self.duration(if m.name=="plus"{left+right}else{left-right})?
            }
            (DURATION,name) if name.starts_with("plus")||name.starts_with("minus")=>{
                let number=i128::from(first()?.long()?);
                let scale=duration_unit(&format!("of{}",name.trim_start_matches("plus").trim_start_matches("minus"))).ok_or_else(||Fault::missing(&m))?;
                let n=self.duration_value(this)?;
                self.duration(n+if name.starts_with("plus"){number*scale}else{-number*scale})?
            }
            (DURATION, "isNegative")=>(self.field(this,"seconds").long()?<0).into(),
            (DURATION,"get")=>match self.text(first()?)?{
                "SECONDS"=>self.field(this,"seconds"),
                "NANOS"=>Long(i64::from(self.field(this,"nano").int()?)),
                unit=>return Err(Fault::new("java/time/temporal/UnsupportedTemporalTypeException",unit.to_owned()))
            },
            (DURATION,"toDaysPart"|"toHoursPart"|"toMinutesPart"|"toSecondsPart"|"toMillisPart"|"toNanosPart")=>{
                let seconds=self.field(this,"seconds").long()?;
                let nanos=self.field(this,"nano").int()?;
                match m.name{
                    "toDaysPart"=>Long(seconds/86400),
                    "toHoursPart"=>Value::Int((seconds/3600%24) as i32),
                    "toMinutesPart"=>Value::Int((seconds/60%60) as i32),
                    "toSecondsPart"=>Value::Int((seconds%60) as i32),
                    "toMillisPart"=>Value::Int(nanos/1_000_000),
                    _=>Value::Int(nanos)
                }
            }
            (DURATION, "getSeconds") => self.field(this, "seconds"),
            (DURATION, "getNano") => self.field(this, "nano"),
            (DURATION, "isZero") => (self.field(this, "seconds") == Long(0) && self.field(this, "nano") == Value::Int(0)).into(),
            (DURATION, name) if name.starts_with("of") || name.starts_with("to") => {
                let scale = duration_unit(name).ok_or_else(|| Fault::missing(&m))?;
                let overflow = |_| Fault::new("java/lang/ArithmeticException", "duration overflow");
                if name.starts_with("of") {
                    let n = i128::from(first()?.long()?) * scale + i128::from(args.get(1).copied().unwrap_or(Long(0)).long()?);
                    self.duration(n)?
                } else {
                    let n = self.duration_value(this)?;
                    Long(i64::try_from(n / scale).map_err(overflow)?)
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
