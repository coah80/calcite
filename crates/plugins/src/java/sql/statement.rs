use calcite_database::{Cell,ResultSet};
use super::{arg, invalid,sql_error,PREPARED};
use crate::vm::{Data, Execution, Member, Result, Value};

pub(super) struct ColumnChange<'a> {
    pub sql: String,
    table: &'a str,
    column: &'a str,
}

impl ColumnChange<'_> {
    fn execute(self, db: &calcite_database::Connection, params: Vec<Cell>) -> Result<ResultSet> {
        let rename = format!("ALTER TABLE {} RENAME COLUMN __calcite_modified TO {}", self.table, self.column);
        db.execute("SAVEPOINT calcite_modify", vec![], 0).map_err(sql_error)?;
        let result = db.execute(&self.sql, params, 0).and_then(|_| db.execute(&rename, vec![], 0));
        if result.is_err() {
            db.execute("ROLLBACK TO calcite_modify", vec![], 0).map_err(sql_error)?;
        }
        db.execute("RELEASE calcite_modify", vec![], 0).map_err(sql_error)?;
        result.map_err(sql_error)
    }
}

pub(super) fn column_change(sql: &str) -> Option<ColumnChange<'_>> {
    let mut rest = sql.trim_ascii_start();
    let mut word = || {
        let (token, tail) = rest.split_once(char::is_whitespace)?;
        rest = tail.trim_ascii_start();
        Some(token)
    };
    if word().is_some_and(|s| s.eq_ignore_ascii_case("ALTER"))
        && word().is_some_and(|s| s.eq_ignore_ascii_case("TABLE"))
        && let Some(table) = word()
        && word().is_some_and(|s| s.eq_ignore_ascii_case("MODIFY"))
        && word().is_some_and(|s| s.eq_ignore_ascii_case("COLUMN"))
        && let Some(column) = word()
        && !rest.is_empty()
        && [table, column].iter().all(|name| {
            let name = name.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(name);
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        let sql = format!("ALTER TABLE {table} ALTER COLUMN {column} TO __calcite_modified {rest}");
        return Some(ColumnChange { sql, table, column });
    }
    None
}

impl Execution<'_>{
    pub(super) fn sql_param(&mut self,value:Value)->Result<Cell>{
        Ok(match value{
            Value::Null=>Cell::Null,
            Value::Int(n)=>Cell::Integer(i64::from(n)),
            Value::Long(n)=>Cell::Integer(n),
            Value::Double(n)=>Cell::Real(n),
            Value::Float(n)=>Cell::Real(f64::from(n)),
            Value::Ref(_)=>match self.vm.heap.class(value)?{
                class if super::super::time::sql_date(class)||class=="java/util/Date"=>Cell::Integer(self.field(value,"millis").long()?),
                "[B"=>Cell::Blob(self.bytes(value)?.to_vec()),
                "java/lang/String"=>Cell::Text(self.text(value)?.to_owned()),
                "java/lang/Boolean"|"java/lang/Integer"|"java/lang/Short"|"java/lang/Byte"|"java/lang/Long"|
                "java/lang/Float"|"java/lang/Double"=>{
                    let inner=self.field(value,"value");
                    if matches!(inner,Value::Ref(_)|Value::Null){return Err(invalid("invalid numeric parameter"));}
                    self.sql_param(inner)?
                }
                _=>Cell::Text(self.describe(value,"")?),
            }
        })
    }

    fn execute_statement(&mut self,stmt:Value,query:Value,bindings:Value)->Result<(bool,i64)>{
        let db=self.database(self.field(stmt,"connection"))?;
        let previous=self.field(stmt,"result");
        if previous!=Value::Null{self.close_result(previous)?;}
        self.put(stmt,"result",Value::Null)?;
        let mut params=Vec::new();
        if bindings!=Value::Null{
            for value in self.vm.heap.values(bindings)?.to_vec(){
                params.push(self.sql_param(value)?);
            }
        }
        let max=self.field(stmt,"MaxRows").int().unwrap_or_default();
        let sql = self.text(query)?;
        let result = if let Some(call) = self.function_query(self.field(stmt, "connection"), sql)? {
            let rows = db.execute(&call.sql, params, 0).map_err(sql_error)?;
            self.apply_function(call, rows, max as usize)?
        } else if let Some(change) = column_change(sql) {
            change.execute(&db, params)?
        } else {
            db.execute(sql, params, max as usize).map_err(sql_error)?
        };
        let has_rows=!result.columns.is_empty();
        let changed=if has_rows{-1}else{result.changed};
        self.put(stmt,"updateCount",Value::Long(changed))?;
        self.put(stmt,"rowId",Value::Long(result.last_row_id))?;
        if has_rows{
            let data=self.new_result(stmt,result)?;
            self.put(stmt,"result",data)?;
        }
        Ok((has_rows,changed))
    }

    pub(super) fn statement_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let first=||arg(args,0);
        let closed=self.field(this,"closed").truth()||self.database(self.field(this,"connection")).is_err();
        if m.name=="isClosed"{return Ok(Some(closed.into()));}
        if m.name=="close"{
            let data=self.field(this,"result");
            if data!=Null{self.close_result(data)?;}
            self.put(this,"closed",true.into())?;
            self.put(this,"result",Null)?;
            self.put(this,"batch",Null)?;
            self.object_mut(this)?.data=Data::Empty;
            return Ok(Some(Null));
        }
        if closed{return Err(invalid("statement closed"));}
        let prepared=self.vm.heap.class(this)?==PREPARED;
        let sql=if prepared{self.field(this,"sql")}else{args.first().copied().unwrap_or_default()};
        let value=match m.name{
            "getConnection"=>self.field(this,"connection"),
            "getWarnings"|"clearWarnings"|"setEscapeProcessing"|"setCursorName"|"setFetchDirection"|"setPoolable"=>Null,
            "setMaxRows"|"setFetchSize"|"setQueryTimeout"=>{
                let n=first()?.int()?;
                if n<0{return Err(invalid("negative statement setting"));}
                self.put(this,&m.name[3..],Int(n))?;
                Null
            }
            "getMaxRows"|"getFetchSize"|"getQueryTimeout"=>Int(self.field(this,&m.name[3..]).int().unwrap_or_default()),
            "closeOnCompletion"=>{self.put(this,"closeOnCompletion",true.into())?;Null}
            "isCloseOnCompletion"=>self.field(this,"closeOnCompletion").truth().into(),
            "setNull"|"setObject"|"setString"|"setNString"|"setBytes"|"setBoolean"|"setByte"|"setShort"|
            "setInt"|"setLong"|"setFloat"|"setDouble"|"setBigDecimal"|"setTimestamp"|"setDate"|"setTime" if prepared=>{
                let i=first()?.int()?.checked_sub(1).ok_or_else(||invalid("parameter index out of bounds"))?;
                let value=if m.name=="setNull"{Null}else{arg(args,1)?};
                *self.vm.heap.values_mut(this)?.get_mut(i as usize).ok_or_else(||invalid("parameter index out of bounds"))?=value;
                Null
            }
            "clearParameters" if prepared=>{self.vm.heap.values_mut(this)?.fill(Null);Null}
            "getParameterMetaData" if prepared=>this,
            "getParameterCount" if prepared=>Int(self.vm.heap.values(this)?.len() as i32),
            "getParameterType"|"getParameterTypeName"|"getParameterClassName"|"isNullable"|"isSigned"|
            "getPrecision"|"getScale"|"getParameterMode" if prepared=>{
                let index=usize::try_from(first()?.int()?).ok().and_then(|i|i.checked_sub(1));
                let values=self.vm.heap.values(this)?;
                let value=*index.and_then(|i|values.get(i)).ok_or_else(||invalid("parameter index out of bounds"))?;
                let class=if let Value::Ref(_)=value{self.vm.heap.class(value)?.to_owned()}else{String::new()};
                let (ty,name)=match (value,class.as_str()){
                    (Null,_)=>(0,"NULL"),
                    (Int(_),_)|(_,"java/lang/Integer"|"java/lang/Short"|"java/lang/Boolean")=>(4,"INTEGER"),
                    (Long(_),_)|(_,"java/lang/Long")=>(-5,"BIGINT"),
                    (Value::Float(_)|Value::Double(_),_)|(_,"java/lang/Float"|"java/lang/Double")=>(7,"REAL"),
                    _=>(12,"VARCHAR"),
                };
                match m.name{
                    "getParameterType"=>Int(ty),
                    "getParameterTypeName"=>self.string(name)?,
                    "getParameterClassName" if class.is_empty()=>Null,
                    "getParameterClassName"=>self.string(class.replace('/',"."))?,
                    "isNullable"|"getParameterMode"=>Int(1),
                    "isSigned"=>true.into(),
                    _=>Int(0),
                }
            }
            "getResultSet"=>self.field(this,"result"),
            "getUpdateCount"=>Int(self.field(this,"updateCount").long()? as i32),
            "getLargeUpdateCount"=>self.field(this,"updateCount"),
            "getGeneratedKeys"=>{
                let rows=self.field(this,"rowId").long().ok().map(|n|vec![Cell::Integer(n)]).into_iter().collect();
                self.new_result(this,ResultSet{columns:vec!["last_insert_rowid()".into()],column_types:vec![Some("INTEGER".into())],rows,changed:0,last_row_id:0})?
            }
            "getMoreResults"=>{
                let result=self.field(this,"result");
                if result!=Null{self.close_result(result)?;}
                self.put(this,"result",Null)?;
                self.put(this,"updateCount",Long(-1))?;
                false.into()
            }
            "execute"|"executeQuery"|"executeUpdate"|"executeLargeUpdate"=>{
                let (has_rows,changed)=self.execute_statement(this,sql,if prepared{this}else{Null})?;
                match m.name{
                    "execute"=>has_rows.into(),
                    "executeQuery" if has_rows=>self.field(this,"result"),
                    "executeQuery"=>return Err(invalid("Query does not return ResultSet")),
                    _=>{
                        let changed=changed.max(0);
                        if has_rows{
                            self.close_result(self.field(this,"result"))?;
                            self.put(this,"result",Null)?;
                            self.put(this,"updateCount",Long(changed))?;
                        }
                        if m.name=="executeUpdate"{Int(changed as i32)}else{Long(changed)}
                    }
                }
            }
            "addBatch"=>{
                let mut list=self.field(this,"batch");
                if list==Null{
                    list=self.list(Vec::new())?;
                    self.put(this,"batch",list)?;
                }
                let value=if prepared{self.list(self.vm.heap.values(this)?.to_vec())?}else{sql};
                self.add_element(list,value,false)?;
                Null
            }
            "clearBatch"=>{self.put(this,"batch",Null)?;Null}
            "executeBatch"|"executeLargeBatch"=>{
                let batch=self.field(this,"batch");
                self.put(this,"batch",Null)?;
                let mut counts=Vec::new();
                let large=m.name=="executeLargeBatch";
                if batch!=Null{
                    for row in self.vm.heap.values(batch)?.to_vec(){
                        let (query,params)=if prepared{(sql,row)}else{(row,Null)};
                        let (has_rows,changed)=self.execute_statement(this,query,params)?;
                        if has_rows{return Err(invalid("batch generated rows"));}
                        counts.push(if large{Long(changed)}else{Int(changed as i32)});
                    }
                }
                self.allocate(m.result(),Data::Values(counts))?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
