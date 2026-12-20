use std::sync::Arc;
use calcite_database::{Cell, ResultSet};
use crate::vm::{Data,Execution,Member,Result,Value};
use super::{arg, invalid, ROWS};

pub(super) fn string(value:&Cell)->String{
    match value{
        Cell::Integer(n)=>n.to_string(),
        Cell::Real(n)=>calcite_java_core::number::double_to_string(*n),
        Cell::Blob(data)=>String::from_utf8_lossy(data).into_owned(),
        Cell::Text(text)=>text.clone(),
        Cell::Null=>String::new(),
    }
}

pub(super) fn number(value:&Cell)->f64{
    match value{
        Cell::Integer(n)=>*n as f64,
        Cell::Real(n)=>*n,
        Cell::Text(_) | Cell::Blob(_)=>string(value).trim().parse().unwrap_or_default(),
        Cell::Null=>0.,
    }
}

pub(super) fn integer(value:&Cell)->i64{
    match value{
        Cell::Integer(n)=>*n,
        Cell::Text(s)=>s.trim().parse().unwrap_or_else(|_|number(value) as i64),
        _=>number(value) as i64,
    }
}

fn column_type(data:&ResultSet,col:usize,row:Option<usize>)->String{
    if let Some(name)=data.column_types.get(col).and_then(Option::as_deref).filter(|name|!name.is_empty()){
        return name.split('(').next().unwrap_or(name).trim().to_ascii_uppercase();
    }
    match row.and_then(|i|data.rows.get(i)).and_then(|cells|cells.get(col)){
        Some(Cell::Integer(_))=>"INTEGER",
        Some(Cell::Real(_))=>"FLOAT",
        Some(Cell::Text(_))=>"TEXT",
        Some(Cell::Blob(_))=>"BLOB",
        _=>"NUMERIC",
    }.into()
}

pub(super) fn jdbc_type(name:&str)->(i32,&'static str){
    match name{
        "BIGINT"|"INT8"|"UNSIGNED BIG INT"=>(-5,"java/lang/Long"),
        "INT"|"INTEGER"|"MEDIUMINT"|"INT2"|"INT4"=>(4,"java/lang/Integer"),
        "BOOLEAN"|"BOOL"=>(16,"java/lang/Boolean"),
        "DOUBLE"|"DOUBLE PRECISION"=>(8,"java/lang/Double"),
        "REAL"=>(7,"java/lang/Double"),
        "FLOAT"=>(6,"java/lang/Double"),
        "BLOB"=>(2004,"[B"),
        "NUMERIC"=>(2,"java/lang/Double"),
        "DECIMAL"=>(3,"java/math/BigDecimal"),
        "DATE"=>(91,"java/sql/Date"),
        "TIMESTAMP"|"DATETIME"=>(93,"java/sql/Timestamp"),
        _=>(12,"java/lang/String"),
    }
}

fn sql_time(cell:&Cell)->Result<i64>{
    match cell {
        Cell::Real(julian)=>Ok(((julian-2_440_587.5)*86_400_000.).round() as i64),
        Cell::Text(text)=>{
            if let Ok(number)=text.parse::<i64>() { return Ok(number); }
            if let Ok(at)=text.parse::<jiff::Timestamp>(){return Ok(at.as_millisecond());}
            let at=if let Ok(day)=text.parse::<jiff::civil::Date>(){
                day.at(0,0,0,0)
            }else if let Ok(time)=text.parse::<jiff::civil::Time>(){
                jiff::civil::date(1970,1,1).to_datetime(time)
            }else{
                text.parse::<jiff::civil::DateTime>().map_err(|_|invalid("invalid SQL date"))?
            };
            Ok(at.to_zoned(jiff::tz::TimeZone::system()).map_err(|_|invalid("invalid SQL time"))?.timestamp().as_millisecond())
        }
        _=>Ok(integer(cell)),
    }
}

impl Execution<'_>{
    pub(super) fn new_result(&mut self,stmt:Value,rows:ResultSet)->Result<Value>{
        let result=self.allocate(ROWS,Data::Rows(Arc::new(rows)))?;
        self.put(result,"statement",stmt)?;
        self.put(result,"row",Value::Int(0))?;
        Ok(result)
    }

    pub(super) fn close_result(&mut self,result:Value)->Result<()>{
        let statement=self.field(result,"statement");
        self.object_mut(result)?.data=Data::Empty;
        self.put(result,"statement",Value::Null)?;
        if statement!=Value::Null&&self.field(statement,"closeOnCompletion").truth()&&self.field(statement,"result")==result{
            self.put(statement,"result",Value::Null)?;
            let class=self.vm.heap.class(statement)?.to_owned();
            self.statement_method(Member::new(&class,"close","()V"),statement,&[])?;
        }
        Ok(())
    }

    fn column_index(&self, data:&ResultSet,key:Value)->Result<usize>{
        let index=if let Value::Int(i)=key{
            i.checked_sub(1).map(|n|n as usize)
        }else{
            let name=self.text(key)?;
            data.columns.iter().position(|c|c.eq_ignore_ascii_case(name))
        };
        index.filter(|&i|i<data.columns.len()).ok_or_else(||invalid("unknown result column"))
    }

    fn sql_object(&mut self,cell:&Cell)->Result<Value>{
        match cell{
            Cell::Integer(n)=>match i32::try_from(*n){
                Ok(n)=>self.boxed("java/lang/Integer",Value::Int(n)),
                Err(_)=>self.boxed("java/lang/Long",Value::Long(*n)),
            }
            Cell::Real(n)=>self.boxed("java/lang/Double",Value::Double(*n)),
            Cell::Text(text)=>self.string(text.clone()),
            Cell::Blob(bytes)=>self.allocate("[B",Data::Bytes(bytes.clone())),
            Cell::Null=>Ok(Value::Null),
        }
    }

    pub(super) fn result_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Double,Float,Null};
        let statement=self.field(this,"statement");
        if m.name=="close"{self.close_result(this)?;return Ok(Some(Null));}
        let closed=statement==Null||self.field(statement,"closed").truth()||
            self.database(self.field(statement,"connection")).is_err();
        if m.name=="isClosed"{return Ok(Some(closed.into()));}
        if closed{return Err(invalid("result set closed"));}
        let Data::Rows(data)=&self.object(this)?.data else{return Err(invalid("result set closed"))};
        let data=data.clone();
        let row=self.field(this,"row").int()?;
        let count=data.rows.len() as i32;
        let current=(1..=count).contains(&row);
        let column=||self.column_index(&data,arg(args,0)?);
        let value=match m.name{
            "next"=>{
                let next=(row+1).min(count+1);
                self.put(this,"row",Int(next))?;
                (next<=count).into()
            }
            "getStatement"=>statement,
            "getMetaData"=>this,
            "getColumnCount"=>Int(data.columns.len() as i32),
            "getColumnTypeName"|"getColumnType"|"getColumnClassName"=>{
                let name=column_type(&data,column()?,current.then_some((row-1) as usize));
                let (code,class)=jdbc_type(&name);
                match m.name{
                    "getColumnTypeName"=>self.string(name)?,
                    "getColumnClassName"=>self.string(class.replace('/',"."))?,
                    _=>Int(code),
                }
            }
            "getColumnName"|"getColumnLabel"=>self.string(data.columns[column()?].clone())?,
            "findColumn"=>Int(column()? as i32+1),
            "wasNull"=>self.field(this,"wasNull").truth().into(),
            "getRow"=>Int(if current{row}else{0}),
            "isFirst"=>(current&&row==1).into(),
            "isLast"=>(current&&row==count).into(),
            "isAfterLast"=>(count>0&&row>count).into(),
            "isBeforeFirst"=>(count>0&&row==0).into(),
            "getWarnings"|"clearWarnings"=>Null,
            "getInt"|"getShort"|"getByte"|"getLong"|"getBoolean"|"getDouble"|"getFloat"|"getString"|"getNString"|"getBytes"|"getObject"|"getTimestamp"|"getDate"|"getTime"=>{
                if !current{return Err(invalid("cursor is outside the result set"));}
                let cell=&data.rows[row as usize-1][column()?];
                let null=matches!(cell,Cell::Null);
                self.put(this,"wasNull",null.into())?;
                match m.name{
                    "getInt"=>Int(integer(cell) as i32),
                    "getShort"=>Int(integer(cell) as i16 as i32),
                    "getByte"=>Int(integer(cell) as i8 as i32),
                    "getLong"=>Long(integer(cell)),
                    "getBoolean"=>(integer(cell)!=0).into(),
                    "getDouble"=>Double(number(cell)),
                    "getFloat"=>Float(number(cell) as f32),
                    _ if null=>Null,
                    "getBytes"=>{
                        let bytes=if let Cell::Blob(bytes)=cell{bytes.clone()}else{string(cell).into_bytes()};
                        self.allocate("[B",Data::Bytes(bytes))?
                    }
                    "getTimestamp"|"getDate"|"getTime"=>{
                        let class=match m.name{
                            "getTimestamp"=>super::super::time::SQL_TIMESTAMP,
                            "getTime"=>super::super::time::SQL_TIME,
                            _=>super::super::time::SQL_DATE,
                        };
                        self.date_value(class,sql_time(cell)?)?
                    }
                    "getObject"=>self.sql_object(cell)?,
                    _=>self.string(string(cell))?,
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
