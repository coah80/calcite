use super::{arg, invalid, INSTANT, LOCAL, OFFSET, TIME, ZONE};
use crate::vm::{Execution, Fault, Member, Result, Value};
use jiff::{Timestamp, tz::TimeZone};

pub(super) const CLOCK:&str="java/time/Clock";
pub(super) const SOURCE:&str="java/time/InstantSource";

impl Execution<'_>{
    fn clock_nanos(&mut self,clock:Value)->Result<i128>{
        self.charge(1)?;
        let base=self.field(clock,"base");
        let nanos=if base!=Value::Null{self.clock_nanos(base)?}
            else if self.field(clock,"fixed")!=Value::Null{self.epoch_nanos(self.field(clock,"fixed"))?}
            else{Timestamp::now().as_nanosecond()};
        let offset=self.field(clock,"offset");
        if offset!=Value::Null{return nanos.checked_add(self.duration_value(offset)?).ok_or_else(||invalid("clock offset overflow"));}
        let step=self.field(clock,"step").long().unwrap_or(1).max(1);
        Ok(nanos-nanos.rem_euclid(i128::from(step)))
    }

    pub(super) fn clock_now(&mut self,ty:&str,source:Value)->Result<Value>{
        let (nanos,zone)=if self.vm.heap.class(source).ok()==Some(CLOCK){
            (self.clock_nanos(source)?,self.field(source,"zone"))
        }else{(Timestamp::now().as_nanosecond(),source)};
        let date=self.date_value(if ty==TIME{LOCAL}else{ty},i64::try_from(nanos.div_euclid(1_000_000)).map_err(invalid)?)?;
        self.put(date,"submillis",Value::Int(nanos.rem_euclid(1_000_000) as i32))?;
        if zone!=Value::Null&&ty!=INSTANT{self.put(date,"zone",zone)?;}
        if ty==TIME{self.local_time(self.local_nanos(date)?)}else{Ok(date)}
    }

    pub(super) fn clock_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match m.name{
            "system"|"systemUTC"|"systemDefaultZone"|"tickMillis"|"tickSeconds"|"tickMinutes"|"fixed"|"offset"|"tick"|"withZone"=>{
                let base=match m.name{
                    "withZone"=>this,
                    "offset"|"tick"=>first()?,
                    _=>Null
                };
                let zone=match m.name{
                    "systemDefaultZone"=>self.named(ZONE,TimeZone::system().iana_name().unwrap_or("UTC"))?,
                    "systemUTC"|"system"|"fixed" if m.name=="systemUTC"||m.class==SOURCE=>{
                        let utc=self.named(OFFSET,"UTC")?;
                        self.put(utc,"seconds",Value::Int(0))?;
                        utc
                    }
                    "offset"|"tick"=>self.field(base,"zone"),
                    "fixed"=>arg(args,1)?,
                    _=>first()?
                };
                if zone==Null{return Err(Fault::new("java/lang/NullPointerException","zone"));}
                let clock=self.new_object(CLOCK)?;
                self.put(clock,"zone",zone)?;
                if base!=Null{
                    let depth=self.field(base,"depth").int().unwrap_or_default();
                    if depth>=128{return Err(invalid("clock nesting limit"));}
                    self.put(clock,"depth",Value::Int(depth+1))?;
                    self.put(clock,"base",base)?;
                }
                match m.name{
                    "fixed"=>self.put(clock,"fixed",first()?)?,
                    "offset"=>self.put(clock,"offset",arg(args,1)?)?,
                    "tick"|"tickMillis"|"tickSeconds"|"tickMinutes"=>{
                        let step=match m.name{
                            "tickMillis"=>1_000_000,
                            "tickSeconds"=>1_000_000_000,
                            "tickMinutes"=>60_000_000_000,
                            _=>i64::try_from(self.duration_value(arg(args,1)?)?).map_err(invalid)?,
                        };
                        if step<0||step%1_000_000!=0&&1_000_000_000%step!=0{return Err(invalid("invalid tick duration"));}
                        self.put(clock,"step",Value::Long(step))?;
                    }
                    _=>{}
                }
                clock
            }
            "getZone"=>self.field(this,"zone"),
            "instant"=>self.clock_now(INSTANT,this)?,
            "millis"=>Value::Long(i64::try_from(self.clock_nanos(this)?.div_euclid(1_000_000)).map_err(invalid)?),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
