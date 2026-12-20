mod config;
mod functions;
mod metadata;
mod rows;
mod statement;

use std::path::Path;
use std::sync::{Arc, Weak};

use calcite_database::Connection;

use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use super::arg;

const FUNCTION: &str = "org/sqlite/Function";
const AGGREGATE: &str = "org/sqlite/Function$Aggregate";
const PREFIX:&str="jdbc:sqlite:";
const MANAGER:&str="java/sql/DriverManager";
const DRIVER:&str="org/sqlite/JDBC";
const CONNECTION:&str="org/sqlite/jdbc4/JDBC4Connection";
const STATEMENT:&str="org/sqlite/jdbc4/JDBC4Statement";
const PREPARED:&str="org/sqlite/jdbc4/JDBC4PreparedStatement";
const ROWS:&str="org/sqlite/jdbc4/JDBC4ResultSet";
const META:&str="org/sqlite/jdbc4/JDBC4DatabaseMetaData";

pub(crate) fn native(class:&str)->bool{
    config::native(class)||matches!(class,FUNCTION|AGGREGATE|MANAGER|DRIVER|CONNECTION|STATEMENT|PREPARED|ROWS|META|
        "org/sqlite/SQLiteConnection"|"java/sql/Connection"|"java/sql/Statement"|
        "java/sql/PreparedStatement"|"java/sql/ResultSet"|"java/sql/SQLException"|
        "java/sql/Driver"|"java/sql/ResultSetMetaData"|"java/sql/DatabaseMetaData"|"java/sql/ParameterMetaData")
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    match target{
        FUNCTION | "java/lang/Cloneable" if class == AGGREGATE => true,
        "java/sql/Driver"=>class==DRIVER,
        "java/sql/Connection"|"org/sqlite/SQLiteConnection"=>class==CONNECTION,
        "java/sql/Statement"=>matches!(class,PREPARED|STATEMENT|"java/sql/PreparedStatement"),
        "java/sql/PreparedStatement"|"java/sql/ParameterMetaData"=>class==PREPARED,
        "java/sql/ResultSet"|"java/sql/ResultSetMetaData"=>class==ROWS,
        "java/sql/DatabaseMetaData"=>class==META,
        "java/lang/AutoCloseable"=>matches!(class,CONNECTION|STATEMENT|PREPARED|ROWS|"java/sql/Connection"|
            "java/sql/Statement"|"java/sql/PreparedStatement"|"java/sql/ResultSet"),
        "java/sql/Wrapper"=>matches!(class,CONNECTION|STATEMENT|PREPARED|ROWS|META|config::DATA_SOURCE),
        "javax/sql/DataSource"|"javax/sql/CommonDataSource"=>class==config::DATA_SOURCE,
        _=>false
    }
}

fn invalid(message:impl Into<String>)->Fault{
    Fault::new("java/sql/SQLException",message)
}

fn sql_error(error:calcite_database::Error)->Fault{
    invalid(error.to_string())
}

#[derive(Default)]
pub(crate) struct Databases(Vec<(usize,Weak<Connection>)>);

impl Databases{
    pub(crate) fn close(&mut self,owner:usize){
        self.0.retain(|(id,handle)|{
            let Some(db)=handle.upgrade()else{return false};
            if owner==*id{
                let _=db.close();
                return false;
            }
            !db.is_closed()
        });
    }

    fn open(&mut self,owner:usize,path:Option<&Path>)->Result<Arc<Connection>>{
        self.0.retain(|(_,db)|db.upgrade().is_some_and(|db|!db.is_closed()));
        if self.0.len()>=32||self.0.iter().filter(|(id,_)|*id==owner).count()>=12{
            return Err(invalid("too many open plugin databases"));
        }
        let db=Arc::new(Connection::open(path).map_err(sql_error)?);
        self.0.push((owner,Arc::downgrade(&db)));
        Ok(db)
    }
}

impl Execution<'_>{
    fn open_database(&mut self,url:Value,properties:Value)->Result<Value>{
        let location=self.text(url)?.strip_prefix(PREFIX).ok_or_else(||invalid("no suitable JDBC driver"))?.to_owned();
        let (name,query)=location.split_once('?').unwrap_or((&location,""));
        let name=name.strip_prefix("file://").or_else(||name.strip_prefix("file:")).unwrap_or(name);
        let mut settings=self.database_settings(properties)?;
        settings.extend(query.split('&').filter(|pair|!pair.is_empty()).map(|pair|{
            let (key,value)=pair.split_once('=').unwrap_or((pair,""));
            (key.to_owned(),value.to_owned())
        }));
        let memory=matches!(name,""|":memory:")||settings.iter().any(|(key,value)|key=="mode"&&value=="memory");
        let path=if memory{None}else{
            let path=self.writable_path(name).and_then(|path|self.private_path(self.principal,&path)).map_err(|e|invalid(e.message))?;
            if path==std::path::absolute(&self.vm.plugins[self.principal].data_dir)?{
                return Err(invalid("expected a database file inside the plugin folder"));
            }
            let requested=std::path::absolute(name)?;
            if let Some(parent)=path.parent()&&requested!=path&&requested.parent().is_some_and(Path::is_dir)&&!parent.exists(){
                super::io::create_directory(parent,true)?;
            }
            Some(path)
        };
        let database=self.vm.databases.open(self.principal,path.as_deref())?;
        self.configure_database(&database,&settings)?;
        let conn=self.allocate(CONNECTION,Data::Database(database))?;
        self.put(conn,"url",url)?;
        self.put(conn,"autoCommit",true.into())?;
        Ok(conn)
    }

    fn database(&self,connection:Value)->Result<Arc<Connection>>{
        match &self.object(connection)?.data{
            Data::Database(db) if !db.is_closed()=>Ok(db.clone()),
            _=>Err(invalid("database connection closed")),
        }
    }

    fn custom_driver(&mut self,name:&str,args:&[Value])->Result<Value>{
        let url=arg(args,0)?;
        let props=if args.len()==2{args[1]}else{
            let props=self.allocate("java/util/Properties",Data::Map(Vec::new()))?;
            for (key,value) in ["user","password"].into_iter().zip(args.iter().skip(1).copied()){
                if value!=Value::Null{
                    let key=self.string(key)?;
                    self.map_put(props,key,value)?;
                }
            }
            props
        };
        let mut error=None;
        for driver in self.vm.plugins[self.principal].drivers.clone(){
            let result=if name=="getDriver"{
                self.virtual_call(driver,"acceptsURL","(Ljava/lang/String;)Z",&[url])
                    .map(|accepted|if accepted.truth(){driver}else{Value::Null})
            }else{
                self.virtual_call(driver,"connect","(Ljava/lang/String;Ljava/util/Properties;)Ljava/sql/Connection;",&[url,props])
            };
            match result{
                Ok(Value::Null)=>{}
                Err(fault) if fault.class.starts_with("java/sql/")=>{
                    if error.is_none(){error=Some(fault);}
                }
                other=>return other
            }
        }
        if let Some(error)=error{return Err(error);}
        Err(invalid(if name=="getDriver"{"No suitable driver".to_owned()}else{format!("No suitable driver found for {}",self.text(url)?)}))
    }

    pub(super) fn jdbc(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        if matches!(m.class, FUNCTION | AGGREGATE) { return self.sqlite_function(m, this, args); }
        if config::native(m.class){return self.sqlite_config(m,this,args);}
        if m.class==MANAGER||m.class==DRIVER{
            if m.class==MANAGER&&matches!(m.name,"getConnection"|"getDriver")&&first()?==Null{
                return Err(invalid("The url cannot be null"));
            }
            return Ok(Some(match m.name{
                "<init>"=>Null,
                "setLoginTimeout"=>{self.vm.plugins[self.principal].login_timeout=first()?.int()?;Null}
                "getLoginTimeout"=>Int(self.vm.plugins[self.principal].login_timeout),
                "registerDriver"=>{
                    let driver=first()?;
                    self.object(driver)?;
                    let drivers=&mut self.vm.plugins[self.principal].drivers;
                    if !drivers.contains(&driver){drivers.push(driver);}
                    Null
                }
                "deregisterDriver"=>{
                    let driver=first()?;
                    self.vm.plugins[self.principal].drivers.retain(|&entry|entry!=driver);
                    Null
                }
                "getDrivers"|"drivers"=>{
                    let mut drivers=vec![self.named(DRIVER,"SQLite")?];
                    drivers.extend_from_slice(&self.vm.plugins[self.principal].drivers);
                    if m.name=="getDrivers"{self.enumeration(drivers)?}else{self.value_stream(super::streams::STREAM,drivers)?}
                }
                "acceptsURL"|"isValidURL"=>self.text(first()?)?.starts_with(PREFIX).into(),
                "connect" if !self.text(first()?)?.starts_with(PREFIX)=>Null,
                "getDriver" if self.text(first()?)?.starts_with(PREFIX)=>self.named(DRIVER,"SQLite")?,
                "getConnection"|"getDriver" if !self.text(first()?)?.starts_with(PREFIX)=>self.custom_driver(m.name,args)?,
                "connect"|"getConnection"=>self.open_database(first()?,if args.len()==2{args[1]}else{Null})?,
                _=>return Ok(None),
            }));
        }
        let Ok(class)=self.vm.heap.class(this)else{return Ok(None)};
        if !matches!(class,CONNECTION|STATEMENT|PREPARED|ROWS|META){return Ok(None);}
        if matches!(m.name,"unwrap"|"isWrapperFor"){
            let target=self.text(first()?)?.to_owned();
            let matches=self.is_instance(this,&target)?;
            if m.name=="isWrapperFor"{return Ok(Some(matches.into()));}
            return if matches{Ok(Some(this))}else{Err(invalid("cannot unwrap to requested type"))};
        }
        if class==ROWS{return self.result_method(m,this,args);}
        if matches!(class,STATEMENT|PREPARED){return self.statement_method(m,this,args);}
        if class==META{
            let connection=self.field(this,"connection");
            return Ok(Some(match m.name{
                "getConnection"=>connection,
                "getURL"=>self.field(connection,"url"),
                "getUserName"=>Null,
                "getColumns"|"getTables"|"getIndexInfo"|"getPrimaryKeys"|"getImportedKeys"|"getCatalogs"|"getSchemas"|
                "getTableTypes"=>self.schema_metadata(connection,m.name,args)?,
                "getDatabaseProductVersion"|"getDriverVersion"=>{
                    let version=self.database(connection)?.version().map_err(sql_error)?;
                    self.string(version)?
                }
                "getDatabaseMajorVersion"|"getDatabaseMinorVersion"|"getDriverMajorVersion"|"getDriverMinorVersion"=>{
                    let version=self.database(connection)?.version().map_err(sql_error)?;
                    let mut parts=version.split('.').map(|part|part.parse::<i32>().unwrap_or_default());
                    let major=parts.next().unwrap_or_default();
                    Int(if m.name.ends_with("MajorVersion"){major}else{parts.next().unwrap_or_default()})
                }
                "isReadOnly"=>self.virtual_call(connection,"isReadOnly","()Z",&[])?,
                "supportsResultSetType"|"supportsResultSetHoldability"|"supportsTransactionIsolationLevel"|
                "supportsResultSetConcurrency"=>{
                    let value=first()?.int()?;
                    match m.name{
                        "supportsResultSetType"=>value==1003,
                        "supportsResultSetHoldability"=>value==2,
                        "supportsTransactionIsolationLevel"=>matches!(value,1|8),
                        _=>value==1003&&arg(args,1)?.int()?==1007,
                    }.into()
                }
                name=>match metadata::constant(name,m.result()){
                    Some(metadata::Constant::Flag(flag))=>flag.into(),
                    Some(metadata::Constant::Number(number))=>Int(number),
                    Some(metadata::Constant::Text(text))=>self.string(text)?,
                    None=>return Ok(None),
                },
            }));
        }
        if matches!(m.name,"isClosed"|"isValid"|"close"|"abort"){
            let open=self.database(this).ok();
            return Ok(Some(match m.name{
                "isClosed"=>open.is_none().into(),
                "isValid"=>{
                    if first()?.int()?<0{return Err(invalid("negative timeout"));}
                    open.is_some().into()
                }
                _=>{
                    if let Some(db)=open{db.close().map_err(sql_error)?;}
                    self.object_mut(this)?.data=Data::Empty;
                    Null
                }
            }));
        }
        let db=self.database(this)?;
        let auto=self.field(this,"autoCommit").truth();
        Ok(Some(match m.name{
            "getMetaData"=>{
                let metadata=self.new_object(META)?;
                self.put(metadata,"connection",this)?;
                metadata
            }
            "createStatement"|"prepareStatement"=>{
                let prepared=m.name=="prepareStatement";
                let count=if prepared{
                    let sql = self.text(first()?)?;
                    let call = self.function_query(this, sql)?;
                    let rewritten = call.map(|call| call.sql).or_else(|| statement::column_change(sql).map(|change| change.sql));
                    db.parameter_count(rewritten.as_deref().unwrap_or(sql)).map_err(sql_error)?
                }else{0};
                let stmt=self.allocate(if prepared{PREPARED}else{STATEMENT},Data::Values(vec![Null;count]))?;
                self.put(stmt,"connection",this)?;
                self.put(stmt,"updateCount",Value::Long(-1))?;
                if prepared{self.put(stmt,"sql",first()?)?;}
                stmt
            }
            "getNetworkTimeout"=>Int(self.field(this,"networkTimeout").int().unwrap_or_default()),
            "setNetworkTimeout"=>{
                let timeout=arg(args,1)?.int()?;
                if timeout<0||first()?==Null{return Err(invalid("invalid network timeout or executor"));}
                self.put(this,"networkTimeout",Int(timeout))?;
                Null
            }
            "getAutoCommit"=>auto.into(),
            "setAutoCommit"=>{
                let value=first()?.truth();
                if auto!=value{
                    db.execute(if value{"COMMIT"}else{"BEGIN"},Vec::new(),0).map_err(sql_error)?;
                    self.put(this,"autoCommit",value.into())?;
                }
                Null
            }
            "commit"|"rollback" if args.is_empty()=>{
                if auto{return Err(invalid("automatic commit is enabled"));}
                db.execute(if m.name=="commit"{"COMMIT"}else{"ROLLBACK"},Vec::new(),0).map_err(sql_error)?;
                db.execute("BEGIN",Vec::new(),0).map_err(sql_error)?;
                Null
            }
            "nativeSQL"=>first()?,
            "getWarnings"|"clearWarnings"|"getCatalog"|"getSchema"=>Null,
            "getTransactionIsolation"=>Int(self.field(this,"transactionIsolation").int().unwrap_or(8)),
            "setTransactionIsolation"=>{
                let level=first()?.int()?;
                if !matches!(level,1|8){return Err(invalid("unsupported transaction isolation level"));}
                self.put(this,"transactionIsolation",Int(level))?;
                Null
            }
            "isReadOnly"=>self.field(this,"readOnly").truth().into(),
            "setReadOnly"=>{
                let value=first()?.truth();
                if self.field(this,"readOnly").truth()!=value{
                    db.execute(if value{"PRAGMA query_only = 1"}else{"PRAGMA query_only = 0"},Vec::new(),0).map_err(sql_error)?;
                    self.put(this,"readOnly",value.into())?;
                }
                Null
            }
            _=>return Ok(None)
        }))
    }
}
