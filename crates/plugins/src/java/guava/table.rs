use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::arg;

const MAP:&str="java/util/LinkedHashMap";

pub(super) fn supported(kind:&str)->bool{
    matches!(kind,"Tables"|"ImmutableTable"|"Table"|"HashBasedTable"|"TreeBasedTable"|"StandardTable")
}

impl Execution<'_>{
    fn table_row(&mut self,table:Value,key:Value,create:bool)->Result<Value>{
        if let Some(index)=self.collection_index(table,key)?{return Ok(self.pairs(table)?[index].1);}
        if !create{return Ok(Value::Null);}
        if key==Value::Null{return Err(Fault::null());}
        let supplier=self.field(table,"supplier");
        let row=if supplier==Value::Null{self.allocate(MAP,Data::Map(Vec::new()))?}
            else{self.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?};
        self.map_put(table,key,row)?;
        Ok(row)
    }

    fn table_cells(&self,table:Value)->Result<Vec<(Value,Value,Value)>>{
        let table=self.object(table)?.get("backing").unwrap_or(table);
        let mut cells=Vec::new();
        for &(row,entries) in self.pairs(table)?{
            for &(column,value) in self.pairs(entries)?{cells.push((row,column,value));}
        }
        Ok(cells)
    }

    pub(super) fn guava_table(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let second=||arg(args,1);
        let builder=m.class.ends_with("$Builder");
        let this=self.object(this).ok().and_then(|o|o.get("backing")).unwrap_or(this);
        if self.field(this,"immutable").truth()&&matches!(m.name,"put"|"remove"|"clear"|"putAll"){
            return Err(Fault::new("java/lang/UnsupportedOperationException","immutable table"));
        }
        let result=match m.name{
            "newCustomTable"=>{
                let map=first()?;
                if !self.pairs(map)?.is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","table backing map must be empty"));}
                let table=self.new_object("com/google/common/collect/StandardTable")?;
                self.put(table,"backing",map)?;
                self.put(map,"supplier",second()?)?;
                table
            }
            "builder"=>self.allocate("com/google/common/collect/ImmutableTable$Builder",Data::Map(Vec::new()))?,
            "build"|"buildOrThrow"|"copyOf"|"of"=>{
                let table=self.allocate("com/google/common/collect/ImmutableTable",Data::Map(Vec::new()))?;
                if m.name=="of"{
                    if !args.is_empty(){
                        let row=self.table_row(table,first()?,true)?;
                        self.map_put(row,second()?,arg(args,2)?)?;
                    }
                }else{
                    let source=if m.name=="copyOf"{first()?}else{this};
                    for (key,source) in self.pairs(source)?.to_vec(){
                        let row=self.guava_copy("com/google/common/collect/ImmutableMap",source,true)?;
                        self.map_put(table,key,row)?;
                    }
                }
                self.put(table,"immutable",true.into())?;
                table
            }
            "create"|"putAll"=>{
                let target=if this==Null{self.allocate(m.class,Data::Map(Vec::new()))?}else{this};
                if m.descriptor.starts_with("(Lcom/google/common/collect/Table;"){
                    for (key,column,value) in self.table_cells(first()?)?{
                        let row=self.table_row(target,key,true)?;
                        self.map_put(row,column,value)?;
                    }
                }
                if m.name=="putAll"&&!builder{Null}else{target}
            }
            "clear"=>{self.pairs_mut(this)?.clear();Null}
            "rowMap"=>this,
            "rowKeySet"=>self.set(self.pairs(this)?.iter().map(|p|p.0).collect())?,
            "values"|"cellSet"|"size"|"isEmpty"|"containsValue"=>{
                let cells=self.table_cells(this)?;
                match m.name{
                    "size"=>Value::Int(cells.len() as i32),
                    "isEmpty"=>cells.is_empty().into(),
                    "containsValue"=>{let value=first()?;cells.iter().any(|p|self.equal(p.2,value)).into()}
                    "cellSet"=>{
                        let mut result=Vec::new();
                        for (row,column,value) in cells{
                            let cell=self.new_object("com/google/common/collect/Table$Cell")?;
                            self.put(cell,"row",row)?;
                            self.put(cell,"column",column)?;
                            self.put(cell,"value",value)?;
                            result.push(cell);
                        }
                        self.set(result)?
                    }
                    _=>self.list(cells.into_iter().map(|p|p.2).collect())?,
                }
            }
            "column"|"containsColumn"|"columnMap"|"columnKeySet"=>{
                let columns=self.allocate(MAP,Data::Map(Vec::new()))?;
                for (row,column,value) in self.table_cells(this)?{
                    let output=self.table_row(columns,column,true)?;
                    self.map_put(output,row,value)?;
                }
                match m.name{
                    "column"=>self.table_row(columns,first()?,true)?,
                    "containsColumn"=>(self.table_row(columns,first()?,false)?!=Null).into(),
                    "columnKeySet"=>self.set(self.pairs(columns)?.iter().map(|p|p.0).collect())?,
                    _=>columns
                }
            }
            "get"|"put"|"row"|"remove"|"contains"|"containsRow"=>{
                let key=first()?;
                let row=self.table_row(this,key,matches!(m.name,"put"|"row")&&!self.field(this,"immutable").truth())?;
                match m.name{
                    "row" if row==Null=>self.allocate("com/google/common/collect/ImmutableMap",Data::Map(Vec::new()))?,
                    "row"=>row,
                    "containsRow"=>(row!=Null&&!self.pairs(row)?.is_empty()).into(),
                    "contains"=>(row!=Null&&self.collection_index(row,second()?)?.is_some()).into(),
                    "put"=>{
                        let value=arg(args,2)?;
                        if value==Null||second()?==Null{return Err(Fault::null());}
                        let old=self.map_put(row,second()?,value)?;
                        if builder{this}else{old}
                    }
                    _ if row==Null=>Null,
                    _=>if let Some(index)=self.collection_index(row,second()?)?{
                        if m.name=="remove"{
                            let result=self.pairs_mut(row)?.remove(index).1;
                            if self.pairs(row)?.is_empty()&&let Some(index)=self.collection_index(this,key)?{
                                self.pairs_mut(this)?.remove(index);
                            }
                            result
                        }else{self.pairs(row)?[index].1}
                    }else{Null}
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
