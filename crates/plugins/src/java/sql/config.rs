use super::{arg,invalid,sql_error,Connection,Data,Execution,Member,Result,Value};

pub(super) const CONFIG:&str="org/sqlite/SQLiteConfig";

impl Execution<'_>{
    pub(super) fn sqlite_config(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let props=self.field(this,"properties");
        Ok(Some(match m.name{
            "<init>"=>{
                let entries=match args.first(){Some(&value)=>self.pairs(value)?.to_vec(),None=>Vec::new()};
                let properties=self.allocate("java/util/Properties",Data::Map(entries))?;
                self.put(this,"properties",properties)?;
                Value::Null
            }
            "toProperties"=>props,
            "createConnection"=>self.open_database(arg(args,0)?,props)?,
            "setEncoding"|"enforceForeignKeys"|"setSynchronous"|"setJournalMode"|"setCacheSize"=>{
                let v=arg(args,0)?;
                let (name,value)=match m.name{
                    "setEncoding"=>("encoding",self.text(v)?.to_owned()),
                    "setSynchronous"=>("synchronous",self.text(v)?.to_owned()),
                    "setJournalMode"=>("journal_mode",self.text(v)?.to_owned()),
                    "setCacheSize"=>("cache_size",v.int()?.to_string()),
                    _=>("foreign_keys",v.truth().to_string())
                };
                let key=self.string(name)?;
                let value=self.string(value)?;
                self.map_put(props,key,value)?;
                Value::Null
            }
            _=>return Ok(None)
        }))
    }

    pub(super) fn configure_database(&self,database:&Connection,properties:Value)->Result<()>{
        if properties==Value::Null{return Ok(());}
        for &(key,value) in self.pairs(properties)?{
            let key=self.text(key)?;
            let raw=self.text(value)?.to_ascii_uppercase();
            let value=match key{
                "encoding" if matches!(raw.as_str(),"UTF8"|"UTF-8")=>continue,
                "foreign_keys"=>match raw.as_str(){
                    "TRUE"|"1"|"ON"=>"ON",
                    "FALSE"|"0"|"OFF"=>"OFF",
                    _=>return Err(invalid("invalid foreign_keys setting"))
                },
                "synchronous" if matches!(raw.as_str(),"OFF"|"NORMAL"|"FULL"|"0"|"1"|"2")=>&raw,
                "journal_mode" if raw=="WAL"=>"WAL",
                "cache_size" if raw.parse::<i32>().is_ok_and(|n|(-8192..=2048).contains(&n))=>&raw,
                "encoding"|"synchronous"|"journal_mode"|"cache_size"=>return Err(invalid(format!("unsupported SQLite {key} setting"))),
                _=>continue
            };
            database.execute(&format!("PRAGMA {key} = {value}"),Vec::new(),1).map_err(sql_error)?;
        }
        Ok(())
    }
}
