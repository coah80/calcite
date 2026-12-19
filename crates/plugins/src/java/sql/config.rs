use super::{arg,invalid,sql_error,Connection,Data,Execution,Fault,Member,Result,Value};

pub(super) const CONFIG:&str="org/sqlite/SQLiteConfig";
pub(super) const DATA_SOURCE:&str="org/sqlite/SQLiteDataSource";

const ENUMS:&[(&str,&[&str])]=&[
    ("org/sqlite/SQLiteConfig$JournalMode",&["DELETE","TRUNCATE","PERSIST","MEMORY","WAL","OFF"]),
    ("org/sqlite/SQLiteConfig$SynchronousMode",&["OFF","NORMAL","FULL"]),
    ("org/sqlite/SQLiteConfig$TempStore",&["DEFAULT","FILE","MEMORY"]),
    ("org/sqlite/SQLiteConfig$LockingMode",&["NORMAL","EXCLUSIVE"]),
    ("org/sqlite/SQLiteConfig$TransactionMode",&["DEFERRED","IMMEDIATE","EXCLUSIVE"]),
    ("org/sqlite/SQLiteConfig$Encoding",&["UTF8","UTF16","UTF16_LITTLE_ENDIAN","UTF16_BIG_ENDIAN"]),
];

fn variants(class:&str)->Option<&'static [&'static str]>{
    ENUMS.iter().find(|(name,_)|*name==class).map(|(_,names)|*names)
}

pub(super) fn native(class:&str)->bool{
    matches!(class,CONFIG|DATA_SOURCE)||variants(class).is_some()
}

fn setting_key(method:&str)->Option<String>{
    let name=match method{
        "enforceForeignKeys"|"setEnforceForeignKeys"=>return Some("foreign_keys".into()),
        "setUrl"|"setConfig"|"setLogWriter"|"setLoginTimeout"=>return None,
        name=>name.strip_prefix("set")?,
    };
    let mut key=String::new();
    for (index,ch) in name.char_indices(){
        if ch.is_ascii_uppercase()&&index>0{key.push('_');}
        key.push(ch.to_ascii_lowercase());
    }
    Some(key)
}

impl Execution<'_>{
    pub(in crate::java) fn sqlite_enum(&mut self,field:Member<'_>)->Result<Option<Value>>{
        let Some(names)=variants(field.class)else{return Ok(None)};
        if !names.contains(&field.name){return Ok(None);}
        self.library_enum(field.class,field.name,names).map(Some)
    }

    fn setting_text(&mut self,value:Value,descriptor:&str)->Result<String>{
        Ok(match descriptor{
            "Z"=>value.truth().to_string(),
            "I"|"S"|"B"=>value.int()?.to_string(),
            "J"=>value.long()?.to_string(),
            _=>self.text(value)?.to_owned(),
        })
    }

    pub(super) fn sqlite_config(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if let Some(names)=variants(m.class){
            return Ok(Some(match m.name{
                "valueOf"=>{
                    let name=self.text(arg(args,0)?)?.to_owned();
                    if !names.contains(&name.as_str()){return Err(Fault::new("java/lang/IllegalArgumentException",name));}
                    self.library_enum(m.class,&name,names)?
                }
                "name"|"toString"|"getValue"=>{
                    let name=self.text(this)?.to_owned();
                    self.string(name)?
                }
                "ordinal"=>self.field(this,"ordinal"),
                _=>return Ok(None)
            }));
        }
        let props=self.field(this,"properties");
        Ok(Some(match m.name{
            "<init>"=>{
                let entries=match args.first(){
                    Some(&value) if m.class==DATA_SOURCE=>self.pairs(self.field(value,"properties"))?.to_vec(),
                    Some(&value)=>self.pairs(value)?.to_vec(),
                    None=>Vec::new(),
                };
                let properties=self.allocate("java/util/Properties",Data::Map(entries))?;
                self.put(this,"properties",properties)?;
                Value::Null
            }
            "toProperties"=>props,
            "createConnection"=>self.open_database(arg(args,0)?,props)?,
            "getConnection" if m.class==DATA_SOURCE=>{
                let url=self.field(this,"url");
                if url==Value::Null{return Err(invalid("no database URL configured"));}
                self.open_database(url,props)?
            }
            "setUrl" if m.class==DATA_SOURCE=>{self.put(this,"url",arg(args,0)?)?;Value::Null}
            "getUrl" if m.class==DATA_SOURCE=>self.field(this,"url"),
            "setConfig" if m.class==DATA_SOURCE=>{
                let entries=self.pairs(self.field(arg(args,0)?,"properties"))?.to_vec();
                let properties=self.allocate("java/util/Properties",Data::Map(entries))?;
                self.put(this,"properties",properties)?;
                Value::Null
            }
            "getConfig" if m.class==DATA_SOURCE=>{
                let config=self.new_object(CONFIG)?;
                let entries=self.pairs(props)?.to_vec();
                let properties=self.allocate("java/util/Properties",Data::Map(entries))?;
                self.put(config,"properties",properties)?;
                config
            }
            "setLogWriter"|"setLoginTimeout" if m.class==DATA_SOURCE=>Value::Null,
            "getLogWriter" if m.class==DATA_SOURCE=>Value::Null,
            "getLoginTimeout" if m.class==DATA_SOURCE=>Value::Int(0),
            "unwrap"|"isWrapperFor" if m.class==DATA_SOURCE=>{
                let target=self.text(arg(args,0)?)?.to_owned();
                let matches=self.is_instance(this,&target)?;
                if m.name=="isWrapperFor"{matches.into()}
                else if matches{this}
                else{return Err(invalid("cannot unwrap to requested type"));}
            }
            "getBusyTimeout"=>{
                let mut timeout=3000;
                for &(key,value) in self.pairs(props)?{
                    if self.text(key)?=="busy_timeout"{timeout=self.text(value)?.parse().unwrap_or(timeout);}
                }
                Value::Int(timeout)
            }
            name if args.len()==1&&let Some(key)=setting_key(name)=>{
                let descriptor=m.arguments().next().unwrap_or_default();
                let value=self.setting_text(args[0],descriptor)?;
                let key=self.string(key)?;
                let value=self.string(value)?;
                self.map_put(props,key,value)?;
                Value::Null
            }
            _=>return Ok(None)
        }))
    }

    pub(super) fn database_settings(&mut self,properties:Value)->Result<Vec<(String,String)>>{
        if properties==Value::Null{return Ok(Vec::new());}
        let mut settings=Vec::new();
        for (key,value) in self.pairs(properties)?.to_vec(){
            settings.push((self.describe(key,"")?,self.describe(value,"")?));
        }
        Ok(settings)
    }

    pub(super) fn configure_database(&self,database:&Connection,settings:&[(String,String)])->Result<()>{
        for (key,value) in settings{
            let raw=value.to_ascii_uppercase();
            let value=match key.as_str(){
                "encoding" if matches!(raw.as_str(),"UTF8"|"UTF-8"|"'UTF-8'")=>continue,
                "foreign_keys"=>match raw.as_str(){
                    "TRUE"|"1"|"ON"=>"ON",
                    "FALSE"|"0"|"OFF"=>"OFF",
                    _=>return Err(invalid("invalid foreign_keys setting"))
                },
                "synchronous" if matches!(raw.as_str(),"OFF"|"NORMAL"|"FULL"|"0"|"1"|"2")=>&raw,
                "journal_mode" if matches!(raw.as_str(),"DELETE"|"TRUNCATE"|"PERSIST"|"MEMORY"|"WAL"|"OFF")=>"WAL",
                "cache_size"|"busy_timeout" if raw.parse::<i32>().is_ok()=>&raw,
                "temp_store" if matches!(raw.as_str(),"DEFAULT"|"FILE"|"MEMORY"|"0"|"1"|"2")=>"MEMORY",
                "encoding"|"synchronous"|"journal_mode"|"cache_size"|"busy_timeout"|"temp_store"=>return Err(invalid(format!("unsupported SQLite {key} setting"))),
                _=>continue
            };
            database.execute(&format!("PRAGMA {key} = {value}"),Vec::new(),1).map_err(sql_error)?;
        }
        Ok(())
    }
}
