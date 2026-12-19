use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const SPARK:&str="me/lucko/spark/api/Spark";
const PROVIDER:&str="me/lucko/spark/api/SparkProvider";
const STATISTIC:&str="me/lucko/spark/api/statistic/Statistic";
const WINDOW:&str="me/lucko/spark/api/statistic/StatisticWindow";
const DOUBLE:&str="me/lucko/spark/api/statistic/types/DoubleStatistic";
const GENERIC:&str="me/lucko/spark/api/statistic/types/GenericStatistic";
const AVERAGE:&str="me/lucko/spark/api/statistic/misc/DoubleAverageInfo";
pub(super) const TPS:&str="me/lucko/spark/api/statistic/StatisticWindow$TicksPerSecond";
pub(super) const MSPT:&str="me/lucko/spark/api/statistic/StatisticWindow$MillisPerTick";
pub(super) const CPU:&str="me/lucko/spark/api/statistic/StatisticWindow$CpuUsage";
pub(super) const TPS_WINDOWS:&[&str]=&["SECONDS_5","SECONDS_10","MINUTES_1","MINUTES_5","MINUTES_15"];
pub(super) const MSPT_WINDOWS:&[&str]=&["SECONDS_10","MINUTES_1","MINUTES_5"];
pub(super) const CPU_WINDOWS:&[&str]=&["SECONDS_10","MINUTES_1","MINUTES_15"];

pub(super) fn native(class:&str)->bool{
    matches!(class,SPARK|PROVIDER|STATISTIC|WINDOW|DOUBLE|GENERIC|AVERAGE|TPS|MSPT|CPU)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        STATISTIC=>matches!(name,DOUBLE|GENERIC),
        WINDOW=>matches!(name,TPS|MSPT|CPU),
        _=>false,
    }
}

fn seconds(window:&str)->Option<u64>{
    Some(match window{
        "SECONDS_5"=>5,
        "SECONDS_10"=>10,
        "MINUTES_1"=>60,
        "MINUTES_5"=>300,
        "MINUTES_15"=>900,
        _=>return None,
    })
}

fn statistic(name:&str)->Option<(&'static str,&'static str,&'static [&'static str])>{
    Some(match name{
        "tps"=>("tps",TPS,TPS_WINDOWS),
        "cpuProcess"=>("cpu_process",CPU,CPU_WINDOWS),
        "cpuSystem"=>("cpu_system",CPU,CPU_WINDOWS),
        "mspt"=>("mspt",MSPT,MSPT_WINDOWS),
        _=>return None,
    })
}

fn percentile(sorted:&[f64],fraction:f64)->f64{
    if sorted.is_empty(){return 0.0;}
    let rank=(fraction.clamp(0.0,1.0)*(sorted.len()-1) as f64).round() as usize;
    sorted[rank.min(sorted.len()-1)]
}

impl Execution<'_>{
    pub(super) fn bundled_service(&mut self,service:&str)->Result<Option<Value>>{
        if service!=SPARK{return Ok(None);}
        let registration=self.named(super::services::REGISTRATION,SPARK)?;
        if self.field(registration,"provider")==Value::Null{
            let class=self.vm.heap.class_object(self.owner,SPARK)?;
            let provider=self.named(SPARK,"server")?;
            let priority=self.enum_value("org/bukkit/plugin/ServicePriority","Normal")?;
            self.put(registration,"service",class)?;
            self.put(registration,"provider",provider)?;
            self.put(registration,"priority",priority)?;
        }
        Ok(Some(registration))
    }

    fn statistic_value(&mut self,kind:&str,window:&str)->Result<f64>{
        let seconds=seconds(window).ok_or_else(||Fault::new("java/lang/IllegalArgumentException",window.to_owned()))?;
        if kind=="tps"{return Ok(self.vm.bindings.rates.read(seconds as usize));}
        let bean=self.invoke(Member::new("java/lang/management/ManagementFactory","getOperatingSystemMXBean","()Ljava/lang/management/OperatingSystemMXBean;"),None,&[],true)?;
        let method=if kind=="cpu_process"{"getProcessCpuLoad"}else{"getCpuLoad"};
        Ok(self.virtual_call(bean,method,"()D",&[])?.double()?.max(0.0))
    }

    fn tick_average(&mut self)->Result<Value>{
        let mut samples=self.server()?.tick_times().iter().filter(|&&nanos|nanos>0)
            .map(|&nanos|nanos as f64/1_000_000.0).collect::<Vec<_>>();
        samples.sort_by(f64::total_cmp);
        self.allocate(AVERAGE,Data::Values(samples.into_iter().map(Value::Double).collect()))
    }

    pub(super) fn spark_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (PROVIDER,"get")=>self.named(SPARK,"server")?,
            (SPARK,"gc")=>self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?,
            (SPARK,name) if statistic(name).is_some()=>{
                let class=if name=="mspt"{GENERIC}else{DOUBLE};
                self.named(class,name)?
            }
            (DOUBLE|GENERIC|STATISTIC,"name")=>{
                let (label,_,_)=statistic(self.text(this)?).ok_or_else(Fault::null)?;
                self.string(label)?
            }
            (DOUBLE|GENERIC|STATISTIC,"getWindows")=>{
                let (_,class,windows)=statistic(self.text(this)?).ok_or_else(Fault::null)?;
                let values=windows.iter().map(|w|self.enum_value(class,w)).collect::<Result<Vec<_>>>()?;
                self.allocate(&format!("[L{class};"),Data::Values(values))?
            }
            (DOUBLE,"poll")=>{
                let kind=statistic(self.text(this)?).ok_or_else(Fault::null)?.0;
                let window=self.text(first()?)?.to_owned();
                Value::Double(self.statistic_value(kind,&window)?)
            }
            (DOUBLE,"pollAll")=>{
                let (kind,_,windows)=statistic(self.text(this)?).ok_or_else(Fault::null)?;
                let values=windows.iter().map(|w|self.statistic_value(kind,w).map(Value::Double)).collect::<Result<Vec<_>>>()?;
                self.allocate("[D",Data::Values(values))?
            }
            (GENERIC,"poll")=>{
                seconds(self.text(first()?)?).ok_or_else(Fault::null)?;
                self.tick_average()?
            }
            (GENERIC,"pollAll")=>{
                let values=MSPT_WINDOWS.iter().map(|_|self.tick_average()).collect::<Result<Vec<_>>>()?;
                self.allocate(&format!("[L{AVERAGE};"),Data::Values(values))?
            }
            (AVERAGE,name)=>{
                let sorted=self.vm.heap.values(this)?.iter().map(|v|v.double()).collect::<Result<Vec<_>>>()?;
                Value::Double(match name{
                    "mean"=>if sorted.is_empty(){0.0}else{sorted.iter().sum::<f64>()/sorted.len() as f64},
                    "max"=>sorted.last().copied().unwrap_or_default(),
                    "min"=>sorted.first().copied().unwrap_or_default(),
                    "median"=>percentile(&sorted,0.5),
                    "percentile95th"=>percentile(&sorted,0.95),
                    "percentile"=>percentile(&sorted,first()?.double()?),
                    _=>return Ok(None),
                })
            }
            (TPS|MSPT|CPU|WINDOW,"length")=>{
                let seconds=seconds(self.text(this)?).ok_or_else(Fault::null)?;
                self.invoke(Member::new("java/time/Duration","ofSeconds","(J)Ljava/time/Duration;"),None,&[Value::Long(seconds as i64)],true)?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
