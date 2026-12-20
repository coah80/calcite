use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::Log;
use super::arg;

const MANAGER:&str="java/util/logging/LogManager";
const FILE_HANDLER:&str="java/util/logging/FileHandler";
const LOGGER:&str="java/util/logging/Logger";
const RECORD:&str="java/util/logging/LogRecord";
const LEVEL:&str="java/util/logging/Level";
pub(super) const NOP:&str="org/slf4j/helpers/NOPLogger";
pub(super) const BUILDER:&str="org/slf4j/spi/LoggingEventBuilder";
const SLF_LOGGER:&str="org/slf4j/Logger";
pub(super) const SLF_LEVEL:&str="org/slf4j/event/Level";
pub(super) const SLF_LEVELS:&[&str]=&["ERROR","WARN","INFO","DEBUG","TRACE"];

pub(super) fn severity(name:&str)->i32{
    match name{
        "OFF"=>i32::MAX,
        "SEVERE"|"ERROR"=>1000,
        "WARNING"|"WARN"=>900,
        "INFO"=>800,
        "CONFIG"=>700,
        "FINE"|"DEBUG"=>500,
        "FINER"|"TRACE"=>400,
        "FINEST"=>300,
        _=>i32::MIN,
    }
}

impl Execution<'_>{
    fn log_severity(&self,level:Value,default:&str)->i32{
        self.field(level,"severity").int().unwrap_or_else(|_|severity(self.text(level).unwrap_or(default)))
    }

    fn record_level(&self,record:Value)->Log{
        match self.log_severity(self.field(record,"Level"),"INFO"){
            1000.. =>Log::Error,
            900.. =>Log::Warn,
            _=>Log::Info,
        }
    }

    fn logger_parent(&mut self,logger:Value)->Result<Value>{
        if let Some(parent)=self.object(logger)?.get("Parent"){return Ok(parent);}
        let mut name=self.text(logger).or_else(|_|self.text(self.field(logger,"name"))).unwrap_or("global");
        if name.is_empty(){return Ok(Value::Null);}
        while let Some((prefix,_))=name.rsplit_once('.'){
            if let Some(&parent)=self.vm.heap.constants.get(&(LOGGER.into(),prefix.into())){return Ok(parent);}
            name=prefix;
        }
        self.named(LOGGER,"")
    }

    fn loggable(&mut self,mut logger:Value,level:i32)->Result<bool>{
        for _ in 0..32{
            let threshold=self.field(logger,"Level");
            if threshold!=Value::Null{
                let limit=self.log_severity(threshold,"ALL");
                return Ok(limit!=i32::MAX&&level>=limit);
            }
            logger=self.logger_parent(logger)?;
            if logger==Value::Null{return Ok(level>=severity("INFO"));}
        }
        Err(Fault::invalid("logger parent cycle"))
    }

    fn log_filter(&mut self,source:Value,record:Value)->Result<bool>{
        let filter=self.field(source,"Filter");
        Ok(filter==Value::Null||self.virtual_call(filter,"isLoggable","(Ljava/util/logging/LogRecord;)Z",&[record])?.truth())
    }

    fn publish_record(&mut self,mut logger:Value,record:Value,level:Log,text:&str)->Result<()>{
        if !self.log_filter(logger,record)?{return Ok(());}
        for _ in 0..32{
            let handlers=self.field(logger,"handlers");
            if handlers!=Value::Null{
                for handler in self.vm.heap.values(handlers)?.to_vec(){
                    self.virtual_call(handler,"publish","(Ljava/util/logging/LogRecord;)V",&[record])?;
                }
            }
            if self.field(logger,"UseParentHandlers")==Value::Int(0){return Ok(());}
            logger=self.logger_parent(logger)?;
            if logger==Value::Null{
                self.log(level,text);
                return Ok(());
            }
        }
        Err(Fault::invalid("logger parent cycle"))
    }

    fn log_file(&mut self,handler:Value,index:i32)->Result<std::path::PathBuf>{
        let pattern=self.text(self.field(handler,"pattern"))?;
        let mut name=pattern.replace("%g",&index.to_string()).replace("%u","0").replace("%%","%");
        if !pattern.contains("%g")&&self.field(handler,"count").int()?>1{name.push_str(&format!(".{index}"));}
        let file=self.string(name)?;
        self.private_path(self.principal,&self.file_path(file)?)
    }

    fn open_log(&mut self,handler:Value,append:bool)->Result<()>{
        let file=self.log_file(handler,0)?;
        if !append{
            let count=self.field(handler,"count").int()?;
            self.charge((count as usize).saturating_sub(1).saturating_mul(1024))?;
            for index in (1..count).rev(){
                let src=self.log_file(handler,index-1)?;
                if src.try_exists()?{
                    let dest=self.log_file(handler,index)?;
                    std::fs::rename(src,dest)?;
                }
            }
        }
        let file=self.string(file.to_string_lossy().into_owned())?;
        let stream=self.new_object("java/io/FileOutputStream")?;
        self.virtual_call(stream,"<init>","(Ljava/lang/String;Z)V",&[file,append.into()])?;
        self.put(handler,"OutputStream",stream)
    }

    pub(super) fn log_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (MANAGER,"getLogManager")=>self.named(MANAGER,"global")?,
            (MANAGER,"getLogger")=>{
                let name=self.text(first()?)?.to_owned();
                if name.is_empty()||name=="global"||self.vm.plugins.iter().any(|p|p.info.name==name){
                    self.named(LOGGER,&name)?
                }else{self.vm.heap.constants.get(&(LOGGER.into(),name)).copied().unwrap_or_default()}
            }
            (MANAGER,"getLoggerNames")=>{
                let names=self.vm.heap.constants.keys().filter_map(|(class,name)|(class==LOGGER).then_some(name.clone())).collect::<Vec<_>>();
                let names=names.into_iter().map(|name|self.string(name)).collect::<Result<_>>()?;
                self.enumeration(names)?
            }
            (LEVEL,"getName"|"getLocalizedName"|"toString")=>self.string(self.text(this)?.to_owned())?,
            (LEVEL,"<init>")=>{
                self.object_mut(this)?.data=Data::Text(self.text(first()?)?.to_owned());
                self.put(this,"severity",arg(args,1)?)?;
                if let Some(&bundle)=args.get(2){self.put(this,"ResourceBundleName",bundle)?;}
                Null
            }
            (LEVEL,"intValue")=>Value::Int(self.log_severity(this,"ALL")),
            (LEVEL,"parse")=>self.named(LEVEL,&self.text(first()?)?.to_owned())?,
            (RECORD,"getInstant")=>self.date_value("java/time/Instant",self.field(this,"Millis").long()?)?,
            (RECORD,"setInstant")=>{
                self.put(this,"Millis",self.field(first()?,"millis"))?;
                Null
            }
            (RECORD,"<init>")=>{
                self.put(this,"Millis",Value::Long(jiff::Timestamp::now().as_millisecond()))?;
                self.put(this,"Level",first()?)?;
                self.put(this,"Message",arg(args,1)?)?;
                Null
            }
            (FILE_HANDLER,"<init>") if m.descriptor.starts_with("(Ljava/lang/String;")=>{
                let (limit,count)=if args.len()>=3{
                    (match args[1]{Value::Long(n)=>n,v=>i64::from(v.int()?)},args[2].int()?)
                }else{(0,1)};
                if limit<0||count<1||self.text(first()?)?.is_empty(){
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid log pattern, size or count"));
                }
                self.put(this,"pattern",first()?)?;
                self.put(this,"limit",Value::Long(limit))?;
                self.put(this,"count",Value::Int(count))?;
                self.open_log(this,m.descriptor.ends_with("Z)V")&&args.last().is_some_and(|v|v.truth()))?;
                let level=self.named(LEVEL,"ALL")?;
                self.put(this,"Level",level)?;
                Null
            }
            ("java/util/logging/StreamHandler"|"java/util/logging/ConsoleHandler"|"java/util/logging/Handler","<init>")=>{
                if let Some(&stream)=args.first(){self.put(this,"OutputStream",stream)?;}
                if let Some(&formatter)=args.get(1){self.put(this,"Formatter",formatter)?;}
                let level=self.named(LEVEL,if m.class.ends_with("ConsoleHandler"){"INFO"}else{"ALL"})?;
                self.put(this,"Level",level)?;
                Null
            }
            ("java/util/logging/SimpleFormatter"|"java/util/logging/Formatter","<init>")=>Null,
            (_,"format"|"formatMessage")=>{
                let text=self.describe(self.field(first()?,"Message"),"")?;
                self.string(if m.name=="format"{format!("{text}\n")}else{text})?
            }
            (_,"close"|"flush")=>{
                let stream=self.field(this,"OutputStream");
                if stream!=Null{
                    self.virtual_call(stream,m.name,"()V",&[])?;
                    if m.name=="close"{self.put(this,"OutputStream",Null)?;}
                }
                Null
            }
            (_,"isLoggable"|"publish")=>{
                let record=first()?;
                let allowed=self.log_severity(self.field(record,"Level"),"INFO")
                    >=self.log_severity(self.field(this,"Level"),"ALL")
                    &&self.log_filter(this,record)?;
                if m.name=="isLoggable"{allowed.into()}
                else{
                    if allowed{
                        let formatter=self.field(this,"Formatter");
                        let msg=if formatter==Null{self.field(record,"Message")}else{
                            self.virtual_call(formatter,"format","(Ljava/util/logging/LogRecord;)Ljava/lang/String;",&[record])?
                        };
                        let text=self.describe(msg,"")?;
                        let stream=self.field(this,"OutputStream");
                        if stream!=Null{
                            self.stream_write(stream,text.as_bytes())?;
                            if self.field(this,"pattern")!=Null{
                                self.stream_flush(stream)?;
                                let limit=self.field(this,"limit").long()?;
                                if limit>0&&self.file_path(self.field(stream,"file"))?.metadata()?.len()>=limit as u64{
                                    self.virtual_call(stream,"close","()V",&[])?;
                                    self.open_log(this,false)?;
                                }
                            }
                        }
                        else if m.class.ends_with("ConsoleHandler"){self.log(self.record_level(record),&text);}
                    }
                    Null
                }
            }
            (_,name) if name.starts_with("get")||name.starts_with("set")=>{
                let property=&name[3..];
                if !matches!(property,"Encoding"|"Filter"|"Level"|"Formatter"|"OutputStream"|"Thrown"|"ResourceBundle"|"ResourceBundleName"|"Message"|"LoggerName"|"Parameters"|"Millis"|"SourceClassName"|"SourceMethodName"|"ErrorManager"){return Ok(None);}
                if name.starts_with("set"){self.put(this,property,first()?)?;Null}
                else{self.object(this)?.get(property).unwrap_or_else(||Value::zero(m.result()))}
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn logging_event(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let logger=self.field(this,"logger");
        if logger==Null{return Ok(Some(if m.name=="log"{Null}else{this}));}
        let supplier=m.arguments().last()==Some("Ljava/util/function/Supplier;");
        let supplied=|vm:&mut Self,value|if supplier{vm.virtual_call(value,"get","()Ljava/lang/Object;",&[])}else{Ok(value)};
        match m.name{
            "setMessage"|"setCause"=>{
                let value=supplied(self,arg(args,0)?)?;
                self.put(this,&m.name[3..],value)?;
            }
            "addArgument"=>{
                let value=supplied(self,arg(args,0)?)?;
                self.add_element(this,value,false)?;
            }
            "addMarker"|"addKeyValue"=>{
                let mut prefix=self.text(self.field(this,"prefix")).unwrap_or_default().to_owned();
                if m.name=="addMarker"{
                    let name=self.virtual_call(arg(args,0)?,"getName","()Ljava/lang/String;",&[])?;
                    prefix.push_str(self.text(name)?);
                }else{
                    prefix.push_str(self.text(arg(args,0)?)?);
                    prefix.push('=');
                    let value=supplied(self,arg(args,1)?)?;
                    prefix.push_str(&self.describe(value,"")?);
                }
                prefix.push(' ');
                let prefix=self.string(prefix)?;
                self.put(this,"prefix",prefix)?;
            }
            "log"=>{
                let mut message=if let Some(&value)=args.first(){supplied(self,value)?}else{self.field(this,"Message")};
                if let Ok(prefix)=self.text(self.field(this,"prefix")){
                    let mut text=prefix.to_owned();
                    text.push_str(&self.describe(message,"")?);
                    message=self.string(text)?;
                }
                let mut values=vec![message];
                values.extend_from_slice(&self.vm.heap.values(this)?);
                if m.arguments().last()==Some("[Ljava/lang/Object;"){
                    let array=arg(args,1)?;
                    if array!=Null{values.extend_from_slice(&self.vm.heap.values(array)?);}
                }else if args.len()>1{values.extend_from_slice(&args[1..]);}
                let cause=self.field(this,"Cause");
                if cause!=Null{values.push(cause);}
                let method=self.text(self.field(this,"method"))?.to_owned();
                return self.logger(Member::new(SLF_LOGGER,&method,"(Ljava/lang/String;)V"),logger,&values);
            }
            _=>return Ok(None),
        }
        Ok(Some(this))
    }

    pub(super) fn logger(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        if matches!(m.class,SLF_LOGGER|NOP){
            let silent=self.vm.heap.class(this)?==NOP;
            if matches!(m.name,"atLevel"|"makeLoggingEventBuilder"|"atInfo"|"atWarn"|"atError"|"atDebug"|"atTrace"|"isEnabledForLevel"){
                let level=match m.name{
                    "atInfo"=>"INFO","atWarn"=>"WARN","atError"=>"ERROR","atDebug"=>"DEBUG","atTrace"=>"TRACE",
                    _=>self.text(arg(args,0)?)?,
                };
                let enabled=!silent&&severity(level)>=severity("INFO");
                if m.name=="isEnabledForLevel"{return Ok(Some(enabled.into()));}
                if !enabled{return self.named(BUILDER,"NOP").map(Some);}
                let method=self.vm.heap.intern(&level.to_ascii_lowercase())?;
                let builder=self.allocate(BUILDER,Data::Values(Vec::new()))?;
                self.put(builder,"method",method)?;
                self.put(builder,"logger",this)?;
                return Ok(Some(builder));
            }
            if silent{
                return Ok(Some(match m.name{
                    "getName"=>self.string("NOP")?,
                    "trace"|"debug"|"info"|"warn"|"error"=>Null,
                    name if name.starts_with("is")&&name.ends_with("Enabled")=>false.into(),
                    _=>return Ok(None),
                }));
            }
        }
        if m.class==LOGGER||m.class=="org/bukkit/plugin/PluginLogger"{
            let requested=match m.name{
                "log" if m.descriptor.starts_with("(Ljava/util/logging/LogRecord;")=>Some(self.field(arg(args,0)?,"Level")),
                "log"|"isLoggable"=>Some(arg(args,0)?),
                _=>None,
            };
            let severity=match m.name{
                "throwing"|"entering"|"exiting"=>Some(severity("FINER")),
                "severe"|"warning"|"info"|"config"|"fine"|"finer"|"finest"=>Some(severity(&m.name.to_ascii_uppercase())),
                _=>requested.map(|level|self.log_severity(level,"ALL")),
            };
            if let Some(level)=severity{
                let enabled=self.loggable(this,level)?;
                if m.name=="isLoggable"{return Ok(Some(enabled.into()));}
                if !enabled{return Ok(Some(Null));}
            }
        }
        if matches!(m.class,CORE_LOGGER|LOGGER_API){
            let level=match m.name{
                "isTraceEnabled"|"trace"=>"TRACE",
                "isDebugEnabled"|"debug"=>"DEBUG",
                "isInfoEnabled"|"info"=>"INFO",
                "isWarnEnabled"|"warn"=>"WARN",
                "isErrorEnabled"|"error"=>"ERROR",
                "isFatalEnabled"|"fatal"=>"FATAL",
                "log"=>self.text(arg(args,0)?)?,
                _=>"",
            };
            if !level.is_empty(){
                let threshold=self.text(self.field(this,"logLevel")).unwrap_or("INFO");
                let enabled=log4j_level(level)<=log4j_level(threshold);
                if m.name.starts_with("is"){return Ok(Some(enabled.into()));}
                if !enabled{return Ok(Some(Null));}
            }
        }
        let level = match m.name {
            "getGlobal"=>return self.named(LOGGER,"global").map(Some),
            "getAnonymousLogger"=>return self.new_object(LOGGER).map(Some),
            "addHandler"|"removeHandler"|"getHandlers"=>{
                let handlers=self.field(this,"handlers");
                let mut values=if handlers==Null{Vec::new()}else{self.vm.heap.values(handlers)?.to_vec()};
                if m.name=="getHandlers"{return self.allocate("[Ljava/util/logging/Handler;",Data::Values(values)).map(Some);}
                let handler=arg(args,0)?;
                if m.name=="addHandler"{
                    if handler==Null{return Err(Fault::null());}
                    values.push(handler);
                }else if let Some(index)=values.iter().position(|&v|v==handler){values.remove(index);}
                let next=self.allocate("[Ljava/util/logging/Handler;",Data::Values(values))?;
                self.put(this,"handlers",next)?;
                return Ok(Some(Null));
            }
            "log" if m.descriptor.starts_with("(Ljava/util/logging/LogRecord;")=>{
                let record=arg(args,0)?;
                let text=self.describe(self.field(record,"Message"),"")?;
                let level=self.record_level(record);
                self.publish_record(this,record,level,&text)?;
                return Ok(Some(Null));
            }
            "<init>" => {
                let name=if m.class=="org/bukkit/plugin/PluginLogger" {
                    let owner=self.module(arg(args,0)?);
                    self.string(self.vm.plugins[owner].info.name.clone())?
                }else{arg(args,0)?};
                self.put(this,"name",name)?;
                return Ok(Some(Value::Null));
            }
            "setFilter" | "setParent" | "setUseParentHandlers" | "setLevel" => {
                self.put(this, &m.name[3..], arg(args, 0)?)?;
                return Ok(Some(Value::Null));
            }
            "getUseParentHandlers" if self.field(this,"UseParentHandlers")==Null=>return Ok(Some(true.into())),
            "getParent"=>return self.logger_parent(this).map(Some),
            "getFilter" | "getUseParentHandlers" | "getLevel" => return Ok(Some(self.field(this, &m.name[3..]))),
            "getName" if self.field(this, "name") != Value::Null => return Ok(Some(self.field(this, "name"))),
            "getLogger"|"logger"=>{
                let name=if let Some(&arg)=args.first(){self.text(arg)?.to_owned()}else{self.vm.plugins[self.principal].info.name.clone()};
                return self.named(m.class,&name).map(Some)
            }
            "getName" => return self.string(self.text(this)?.to_owned()).map(Some),
            "getResourceBundleName" | "getResourceBundle" => return Ok(Some(Value::Null)),
            "debug" if matches!(m.class,"org/slf4j/Logger"|"io/netty/util/internal/logging/InternalLogger")=>return Ok(Some(Null)),
            "trace" if m.class=="org/slf4j/Logger"=>return Ok(Some(Null)),
            "isDebugEnabled" | "isTraceEnabled" => return Ok(Some(false.into())),
            "isInfoEnabled" | "isWarnEnabled" | "isErrorEnabled" | "isLoggable" => return Ok(Some(true.into())),
            "warning" | "warn" => Log::Warn,
            "severe" | "error" | "fatal" => Log::Error,
            "throwing"|"entering"|"exiting"|"config" | "info" | "fine" | "finer" | "finest" | "debug" | "trace" => Log::Info,
            "log" => match self.text(arg(args, 0)?)? {
                "WARNING" => Log::Warn,
                "SEVERE" | "ERROR" => Log::Error,
                _ => Log::Info,
            },
            _ => return Ok(None),
        };
        let marker=m.arguments().next()==Some("Lorg/slf4j/Marker;");
        let mut parts = args.iter().skip(usize::from(m.name == "log"||marker));
        let mut text = match parts.next() {
            Some(&v) if self.vm.heap.class(v).is_ok_and(|name| name.ends_with("/Supplier")) => {
                let value = self.virtual_call(v, "get", "()Ljava/lang/Object;", &[])?;
                self.describe(value, "")?
            }
            Some(&v) => self.describe(v, "")?,
            None => String::new(),
        };
        let mut parameters=parts.copied().collect::<Vec<_>>();
        if m.arguments().last()==Some("[Ljava/lang/Object;")&&let Some(&last)=parameters.last()
            &&let Ok(items)=self.vm.heap.values(last){
            parameters.pop();
            parameters.extend(items.iter().copied());
        }
        for (index,&arg) in parameters.iter().enumerate() {
            if text.len()>32768{break;}
            if self.is_instance(arg,"java/lang/Throwable")?{
                let mut error=arg;
                for _ in 0..8{
                    if let Ok(trace)=self.text(self.field(error,"stack")){
                        text.push('\n');
                        text.push_str(trace);
                    }else if let Ok(obj)=self.object(error){
                        text.push_str(&format!("\n{}: {}",obj.class,obj.string().unwrap_or_default()));
                    }
                    let cause=self.field(error,"cause");
                    if cause==Null||cause==error||text.len()>32768{break;}
                    error=cause;
                }
            } else {
                let value=self.describe(arg,"")?;
                if m.name=="log"{text=text.replace(&format!("{{{index}}}"),&value);}
                else{text=text.replacen("{}",&value,1);}
            }
        }
        if matches!(m.class,CORE_LOGGER|LOGGER_API|"org/slf4j/Logger")&&!self.permits_log4j(this,match m.name{"debug"=>"DEBUG","trace"=>"TRACE","fatal"=>"FATAL",_=>match level{Log::Error=>"ERROR",Log::Warn=>"WARN",Log::Info=>"INFO"}},&text)?{
            return Ok(Some(Null));
        }
        if self.field(this,"handlers")!=Null||self.field(this,"Parent")!=Null||self.field(this,"Filter")!=Null {
            let record=self.new_object(RECORD)?;
            self.put(record,"Millis",Value::Long(jiff::Timestamp::now().as_millisecond()))?;
            let severity=self.named(LEVEL,match level{Log::Error=>"SEVERE",Log::Warn=>"WARNING",Log::Info=>"INFO"})?;
            self.put(record,"Level",severity)?;
            let message=self.string(text.clone())?;
            self.put(record,"Message",message)?;
            if let Some(&last)=args.last()&&self.is_instance(last,"java/lang/Throwable")?{
                self.put(record,"Thrown",last)?;
            }
            self.publish_record(this,record,level,&text)?;
        }else if self.field(this,"UseParentHandlers")!=Value::Int(0){self.log(level,&text);}
        Ok(Some(Value::Null))
    }
}

pub(super) const CORE_LOGGER:&str="org/apache/logging/log4j/core/Logger";
pub(super) const LOGGER_API:&str="org/apache/logging/log4j/Logger";
const FILE:&str="org/apache/logging/log4j/core/appender/FileAppender";
const FILE_BUILDER:&str="org/apache/logging/log4j/core/appender/FileAppender$Builder";
const BASE_BUILDER:&str="org/apache/logging/log4j/core/appender/AbstractAppender$Builder";
const STREAM_BUILDER:&str="org/apache/logging/log4j/core/appender/AbstractOutputStreamAppender$Builder";
const PATTERN:&str="org/apache/logging/log4j/core/layout/PatternLayout";
const PATTERN_BUILDER:&str="org/apache/logging/log4j/core/layout/PatternLayout$Builder";
const MATCH:&str="org/apache/logging/log4j/core/filter/LevelMatchFilter";
const MATCH_BUILDER:&str="org/apache/logging/log4j/core/filter/LevelMatchFilter$Builder";
const FILTER_BUILDER:&str="org/apache/logging/log4j/core/filter/AbstractFilter$AbstractFilterBuilder";
const COMPOSITE:&str="org/apache/logging/log4j/core/filter/CompositeFilter";
const APPENDER_API:&str="org/apache/logging/log4j/core/Appender";
const LIFECYCLE:&str="org/apache/logging/log4j/core/LifeCycle";

pub(super) fn native(name:&str)->bool{
    matches!(name,NOP|BUILDER|FILE|FILE_BUILDER|BASE_BUILDER|STREAM_BUILDER|PATTERN|PATTERN_BUILDER|MATCH|MATCH_BUILDER|FILTER_BUILDER|COMPOSITE|APPENDER_API|LIFECYCLE|LOGGER_CONFIG|CONFIGURATION|"org/apache/logging/log4j/core/config/AppenderRef"|"org/apache/logging/log4j/core/config/Property"|"org/apache/logging/log4j/core/Filter"|"org/apache/logging/log4j/core/Layout")
}

pub(super) const APPENDER:&str="org/apache/logging/log4j/core/appender/AbstractAppender";
pub(super) const STANDARD:&str="org/apache/logging/log4j/spi/StandardLevel";
pub(super) const LEVELS:&[&str]=&["OFF","FATAL","ERROR","WARN","INFO","DEBUG","TRACE","ALL"];
pub(super) const LOG_CONTEXT:&str="org/apache/logging/log4j/core/LoggerContext";
const CONFIGURATION:&str="org/apache/logging/log4j/core/config/Configuration";
const LOGGER_CONFIG:&str="org/apache/logging/log4j/core/config/LoggerConfig";
const LOG_EVENT:&str="org/apache/logging/log4j/core/LogEvent";
pub(super) const LOG_LEVEL:&str="org/apache/logging/log4j/Level";
const FILTER_RESULT:&str="org/apache/logging/log4j/core/Filter$Result";
const ABSTRACT_FILTER:&str="org/apache/logging/log4j/core/filter/AbstractFilter";

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(NOP,SLF_LOGGER|"java/io/Serializable")|(LOG_CONTEXT,"org/apache/logging/log4j/spi/LoggerContext")|(FILE_HANDLER|"java/util/logging/ConsoleHandler","java/util/logging/StreamHandler"|"java/util/logging/Handler")
        |("java/util/logging/StreamHandler","java/util/logging/Handler")|(CORE_LOGGER,LOGGER_API)|(APPENDER|FILE,APPENDER_API|LIFECYCLE)|(FILE,APPENDER)|(FILE_BUILDER,BASE_BUILDER|STREAM_BUILDER)|(PATTERN,"org/apache/logging/log4j/core/Layout")|(MATCH_BUILDER,FILTER_BUILDER)|(ABSTRACT_FILTER|MATCH|COMPOSITE,"org/apache/logging/log4j/core/Filter"))
}

fn log4j_level(level:&str)->i32{
    match level{
        "OFF"=>0,"FATAL"=>100,"ERROR"=>200,"WARN"=>300,"INFO"=>400,"DEBUG"=>500,"TRACE"=>600,_=>i32::MAX,
    }
}

impl Execution<'_>{
    fn log4j_logger(&mut self,name:&str)->Result<Value>{
        let context=self.named(LOG_CONTEXT,&self.principal.to_string())?;
        let key=format!("logger:{name}");
        let existing=self.field(context,&key);
        if existing!=Value::Null{return Ok(existing);}
        let logger=self.allocate(CORE_LOGGER,Data::Text(name.to_owned()))?;
        self.put(context,&key,logger)?;
        Ok(logger)
    }

    pub(super) fn log4j(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name) {
            ("org/apache/logging/log4j/LogManager","getRootLogger")=>self.log4j_logger("")?,
            ("org/apache/logging/log4j/LogManager"|LOG_CONTEXT,"getContext")=>self.named(LOG_CONTEXT,&self.principal.to_string())?,
            (LOG_CONTEXT,"stop"|"start")=>{self.put(this,"stopped",(m.name=="stop").into())?;Null}
            (LOG_CONTEXT,"isStarted")=>(!self.field(this,"stopped").truth()).into(),
            (LOG_LEVEL,"name")=>self.string(self.text(this)?.to_owned())?,
            (LOG_LEVEL,"toLevel"|"getLevel"|"valueOf")=>{
                let name=self.text(first()?).unwrap_or_default().to_ascii_uppercase();
                if LEVELS.contains(&name.as_str()){self.named(LOG_LEVEL,&name)?}
                else if m.name=="valueOf"{return Err(Fault::new("java/lang/IllegalArgumentException",name));}
                else if m.name=="getLevel"{Null}else if args.len()==2{args[1]}else{self.named(LOG_LEVEL,"DEBUG")?}
            }
            (FILE|PATTERN|MATCH,"newBuilder")=>self.new_object(match m.class{FILE=>FILE_BUILDER,MATCH=>MATCH_BUILDER,_=>PATTERN_BUILDER})?,
            (FILE_BUILDER|BASE_BUILDER|STREAM_BUILDER|PATTERN_BUILDER|MATCH_BUILDER|FILTER_BUILDER,"build")=>{
                let kind=match self.vm.heap.class(this)?{FILE_BUILDER=>FILE,MATCH_BUILDER=>MATCH,_=>PATTERN};
                self.copy_object(this,kind)?
            }
            (FILE_BUILDER|BASE_BUILDER|STREAM_BUILDER|PATTERN_BUILDER|MATCH_BUILDER|FILTER_BUILDER,name) if name.starts_with("set")||name.starts_with("with")=>{
                let property=name.strip_prefix("set").or_else(||name.strip_prefix("with")).unwrap_or_default();
                let key=match property{"Name"=>"name","Layout"=>"layout","Filter"=>"filter",_=>property};
                self.put(this,key,first()?)?;
                this
            }
            (COMPOSITE,"createFilters")=>{
                let value=self.new_object(COMPOSITE)?;
                self.put(value,"filters",first()?)?;
                value
            }
            (LOGGER_CONFIG,"createLogger")=>{
                let config=self.new_object(LOGGER_CONFIG)?;
                self.put(config,"additive",first()?)?;
                self.put(config,"logLevel",arg(args,1)?)?;
                self.put(config,"name",arg(args,2)?)?;
                config
            }
            (CONFIGURATION,"getAppender"|"getLoggerConfig")=>{
                let map=self.field(this,if m.name=="getAppender"{"appenders"}else{"loggers"});
                let item=if map==Null{Null}else{self.virtual_call(map,"get","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?};
                if item==Null&&m.name=="getLoggerConfig"{self.named(LOGGER_CONFIG,&self.principal.to_string())?}else{item}
            }
            (LOG_CONTEXT,"getConfiguration")=>self.named(CONFIGURATION,&self.principal.to_string())?,
            (CONFIGURATION,"getLoggers"|"addLogger"|"removeLogger")|(CONFIGURATION|LOGGER_CONFIG|CORE_LOGGER,"getAppenders"|"addAppender"|"removeAppender")=>{
                let loggers=m.name.ends_with("Logger")||m.name=="getLoggers";
                let key=if loggers{"loggers"}else{"appenders"};
                let mut map=self.field(this,key);
                if map==Null{
                    map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                    self.put(this,key,map)?;
                }
                if m.name.starts_with("get"){map}else{
                    if m.name.starts_with("add"){
                        let (name,value)=if loggers{(first()?,arg(args,1)?)}else{(self.virtual_call(first()?,"getName","()Ljava/lang/String;",&[])?,first()?)};
                        if loggers{
                            let logger=self.log4j_logger(&self.text(name)?.to_owned())?;
                            self.put(logger,"config",value)?;
                            self.put(logger,"logLevel",self.field(value,"logLevel"))?;
                        }else if m.class==LOGGER_CONFIG{
                            self.put(value,"threshold",arg(args,1)?)?;
                            self.put(value,"filter",arg(args,2)?)?;
                        }
                        self.map_put(map,name,value)?;
                    }else{
                        let key=if m.class==CORE_LOGGER{self.virtual_call(first()?,"getName","()Ljava/lang/String;",&[])?}else{first()?};
                        self.virtual_call(map,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key])?;
                    }
                    Null
                }
            }
            (APPENDER,"<init>")=>{
                for (key,&value) in ["name","filter","layout","ignoreExceptions","properties"].into_iter().zip(args){self.put(this,key,value)?;}
                Null
            }
            (APPENDER|FILE|APPENDER_API,"getName"|"getLayout"|"getFilter")=>self.field(this,match m.name{"getName"=>"name","getFilter"=>"filter",_=>"layout"}),
            (APPENDER|FILE|APPENDER_API|LIFECYCLE,"start"|"stop")=>{
                if self.vm.heap.class(this)?==FILE&&self.field(this,"started").truth()!=(m.name=="start"){
                    if m.name=="start"{
                        let path=self.private_path(self.principal,&self.file_path(self.field(this,"FileName"))?)?;
                        let file=self.string(path.to_string_lossy().into_owned())?;
                        let stream=self.new_object("java/io/FileOutputStream")?;
                        let append=self.field(this,"Append")!=Value::Int(0);
                        self.virtual_call(stream,"<init>","(Ljava/lang/String;Z)V",&[file,append.into()])?;
                        self.put(this,"OutputStream",stream)?;
                    }else{
                        self.virtual_call(self.field(this,"OutputStream"),"close","()V",&[])?;
                    }
                }
                self.put(this,"started",(m.name=="start").into())?;
                if m.result()=="Z"{true.into()}else{Null}
            }
            (APPENDER|APPENDER_API|FILE|LIFECYCLE,"isStarted")=>self.field(this,"started").truth().into(),
            (LOGGER_CONFIG|CORE_LOGGER,"setLevel")=>{
                self.put(this,"logLevel",first()?)?;
                Null
            }
            (LOG_CONTEXT,"updateLoggers")=>{
                let config=self.named(LOGGER_CONFIG,&self.principal.to_string())?;
                let root=self.log4j_logger("")?;
                self.put(root,"logLevel",self.field(config,"logLevel"))?;
                Null
            }
            (CONFIGURATION,"getRootLogger")=>self.named(LOGGER_CONFIG,&self.principal.to_string())?,
            ("org/apache/logging/log4j/message/ParameterizedMessage","format")=>{
                let params=arg(args,1)?;
                if first()?==Null||params==Null{return Ok(Some(first()?));}
                let values=self.vm.heap.values(params)?.into_owned();
                let pattern=self.text(first()?)?.to_owned();
                let mut parts=pattern.split("{}");
                let mut text=parts.next().unwrap_or_default().to_owned();
                let mut args=values.into_iter();
                for part in parts{
                    let slashes=text.bytes().rev().take_while(|&b|b==b'\\').count();
                    text.truncate(text.len()-slashes.div_ceil(2));
                    if slashes%2==0&&let Some(arg)=args.next(){text.push_str(&self.describe(arg,"")?);}
                    else{text.push_str("{}");}
                    text.push_str(part);
                }
                self.string(text)?
            }
            ("org/apache/logging/log4j/core/config/Configurator","setLevel")=>{
                let logger=if m.descriptor.starts_with("(Ljava/lang/String;"){self.log4j_logger(&self.text(first()?)?.to_owned())?}else{first()?};
                self.put(logger,"logLevel",arg(args,1)?)?;
                if m.result()=="V"{Null}else{logger}
            }
            (LOGGER_CONFIG|CORE_LOGGER|LOGGER_API,"getLevel")=>match self.field(this,"logLevel"){Null=>self.named(LOG_LEVEL,"INFO")?,v=>v},
            ("org/apache/logging/log4j/LogManager","getLogger")=>{
                let name=if let Some(&value)=args.first().filter(|&&v|v!=Null){self.text(value)?.replace('/',".")}else{self.vm.plugins[self.owner].info.name.clone()};
                self.log4j_logger(&name)?
            }
            (LOGGER_CONFIG|CORE_LOGGER,"addFilter"|"removeFilter"|"getFilters")=>{
                let this=if m.class==CORE_LOGGER&&self.text(this)?.is_empty(){self.named(LOGGER_CONFIG,&self.principal.to_string())?}else{this};
                if m.name=="getFilters"{
                    let items=self.vm.heap.values(self.field(this,"filters")).unwrap_or_default().into_owned();
                    return self.iterator_of(items).map(Some);
                }
                let filter=first()?;
                let mut filters=self.field(this,"filters");
                if filters==Null{
                    filters=self.list(Vec::new())?;
                    self.put(this,"filters",filters)?;
                }
                if m.name=="addFilter"{self.add_element(filters,filter,false)?;}
                else {self.vm.heap.values_mut(filters)?.retain(|&v|v!=filter);}
                Null
            }
            (ABSTRACT_FILTER,"<init>")=>{
                for (index,(name,default)) in [("onMatch","NEUTRAL"),("onMismatch","DENY")].into_iter().enumerate(){
                    let value=match args.get(index){Some(&v) if v!=Null=>v,_=>self.named(FILTER_RESULT,default)?};
                    self.put(this,name,value)?;
                }
                Null
            }
            (ABSTRACT_FILTER,"getOnMatch")=>self.field(this,"onMatch"),
            (ABSTRACT_FILTER,"getOnMismatch")=>self.field(this,"onMismatch"),
            (LOG_EVENT,"getLevel")=>self.field(this,"level"),
            (LOG_EVENT,"getLoggerName")=>self.field(this,"logger"),
            (LOG_EVENT,"getMessage")=>self.field(this,"message"),
            ("org/apache/logging/log4j/message/Message","getFormattedMessage")=>self.string(self.text(this)?.to_owned())?,
            (LOG_LEVEL,"getStandardLevel")=>self.library_enum(STANDARD,&self.text(this)?.to_owned(),LEVELS)?,
            (STANDARD,"getStandardLevel")=>{
                let n=first()?.int()?;
                let name=LEVELS.iter().rev().find(|s|log4j_level(s)<=n).unwrap_or(&"OFF");
                self.library_enum(STANDARD,name,LEVELS)?
            }
            (LOG_LEVEL|STANDARD,"intLevel")=>Value::Int(log4j_level(self.text(this)?)),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    fn permits_log4j(&mut self,logger:Value,severity:&str,text:&str)->Result<bool>{
        let key=(LOGGER_CONFIG.to_owned(),self.principal.to_string());
        let root=self.vm.heap.constants.get(&key).copied().unwrap_or_default();
        let mut filters=Vec::new();
        let mut appenders=Vec::new();
        let config=self.field(logger,"config");
        let additive=config==Value::Null||self.field(config,"additive").truth();
        for target in [logger,config,root]{
            if target==Value::Null||target==root&&!additive{continue;}
            if let Ok(entries)=self.pairs(self.field(target,"appenders")){appenders.extend(entries.iter().map(|p|p.1));}
            if let Ok(items)=self.vm.heap.values(self.field(target,"filters")){filters.extend_from_slice(&items);}
        }
        if filters.is_empty()&&appenders.is_empty(){return Ok(additive);}
        let event=self.allocate(LOG_EVENT,Data::Empty)?;
        let name=self.string(self.text(logger).unwrap_or_default().to_owned())?;
        let level=self.named(LOG_LEVEL,severity)?;
        let message=self.allocate("org/apache/logging/log4j/message/Message",Data::Text(text.into()))?;
        self.put(event,"level",level)?;
        self.put(event,"logger",name)?;
        self.put(event,"message",message)?;
        for filter in filters{
            let result=self.virtual_call(filter,"filter","(Lorg/apache/logging/log4j/core/LogEvent;)Lorg/apache/logging/log4j/core/Filter$Result;",&[event])?;
            match self.text(result)?{"DENY"=>return Ok(false),"ACCEPT"=>break,_=>{}}
        }
        for appender in appenders{
            if !self.field(appender,"started").truth(){continue;}
            let threshold=self.text(self.field(appender,"threshold")).unwrap_or("ALL");
            if log4j_level(severity)>log4j_level(threshold){continue;}
            if self.vm.heap.class(appender)?==FILE{
                let filter=self.field(appender,"filter");
                if filter!=Value::Null{
                    let filters=self.vm.heap.values(self.field(filter,"filters")).map_or_else(|_|vec![filter],|values|values.into_owned());
                    let mut denied=false;
                    for match_filter in filters{
                        let key=if self.field(match_filter,"Level")==level{"OnMatch"}else{"OnMismatch"};
                        match self.text(self.field(match_filter,key)).unwrap_or("NEUTRAL"){
                            "ACCEPT"=>{denied=false;break;}
                            "DENY"=>denied=true,
                            _=>{}
                        }
                    }
                    if denied{continue;}
                }
                let layout=self.field(appender,"layout");
                let pattern=self.text(self.field(layout,"Pattern")).unwrap_or("%m%n");
                let line=format_log(pattern,severity,self.text(logger).unwrap_or_default(),text);
                let bytes=super::charset::encode(&line,self.text(self.field(layout,"Charset")).unwrap_or("UTF-8"))?;
                self.stream_write(self.field(appender,"OutputStream"),&bytes)?;
            }else{self.virtual_call(appender,"append","(Lorg/apache/logging/log4j/core/LogEvent;)V",&[event])?;}
        }
        Ok(additive)
    }
}

fn format_log(mut pattern:&str,level:&str,logger:&str,message:&str)->String{
    let mut output=String::new();
    while let Some((before,tail))=pattern.split_once('%'){
        output.push_str(before);
        let Some(code)=tail.chars().next()else{output.push('%');return output};
        pattern=&tail[code.len_utf8()..];
        match code{
            'd'=>{
                let spec=if let Some((spec,rest))=pattern.strip_prefix('{').and_then(|s|s.split_once('}')){
                    pattern=rest;
                    super::time::pattern(spec).unwrap_or_else(|_|"%F %T".into())
                }else{"%F %T".into()};
                if let Ok(stamp)=super::time::format_pattern(&spec,&jiff::Zoned::now()){output.push_str(&stamp);}
            }
            'm'=>{pattern=pattern.strip_prefix("sg").or_else(||pattern.strip_prefix("essage")).unwrap_or(pattern);output.push_str(message);}
            'n'=>output.push('\n'),
            'p'=>output.push_str(level),
            'c'=>output.push_str(logger),
            't'=>output.push_str(std::thread::current().name().unwrap_or("main")),
            '%'=>output.push('%'),
            _=>{output.push('%');output.push(code);}
        }
    }
    output.push_str(pattern);
    output
}
