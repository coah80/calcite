mod storage;

use std::num::NonZero;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub use turso_core::{LimboError as Error, Result};
use turso_parser::ast::{Cmd, CreateTableBody, Expr, Literal, PragmaBody, Stmt, UnaryOperator};
use turso_core::{Database, DatabaseOpts, IO, MemoryIO, Numeric, OpenOptions, SqliteDialect, Value};

const MAX_SQL: usize = 256 * 1024;
const MAX_COLUMNS: usize = 512;
const MAX_PARAMETERS: usize = 32_766;
const MAX_ROWS: usize = 16_384;
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Cell {
    #[default]
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Cell {
    fn into_value(self) -> Result<Value> {
        Ok(match self {
            Self::Null => Value::Null,
            Self::Integer(n) => Value::from_i64(n),
            Self::Real(n) => Value::from_f64(n),
            Self::Text(s) => Value::from_text(s),
            Self::Blob(bytes) => Value::from_slice(&bytes).map_err(|_| limit())?,
        })
    }

    fn from_value(value: &Value, budget: &mut usize) -> Result<Self> {
        let len = match value {
            Value::Blob(bytes) => bytes.len(),
            Value::Text(text) => text.as_str().len(),
            _ => 0,
        };
        *budget = budget.checked_sub(len.saturating_add(size_of::<Self>())).ok_or_else(limit)?;
        Ok(match value {
            Value::Null => Cell::Null,
            Value::Numeric(Numeric::Integer(n)) => Cell::Integer(*n),
            Value::Numeric(Numeric::Float(n)) => Cell::Real((*n).into()),
            Value::Text(text) => Cell::Text(text.as_str().to_owned()),
            Value::Blob(bytes) => Cell::Blob(bytes.to_vec()),
        })
    }
}

fn numeric_pragma(body: &PragmaBody) -> Result<i32> {
    let (PragmaBody::Equals(value) | PragmaBody::Call(value)) = body;
    let (number, sign) = match &**value {
        Expr::Unary(UnaryOperator::Negative, number) => (number, -1),
        Expr::Unary(UnaryOperator::Positive, number) => (number, 1),
        _ => (value, 1),
    };
    let invalid = || Error::InvalidArgument("numeric pragma requires a number".into());
    let Expr::Literal(Literal::Numeric(text)) = &**number else { return Err(invalid()) };
    Ok(text.parse::<i32>().map_err(|_| invalid())?.saturating_mul(sign))
}

fn limit() -> Error {
    Error::InvalidArgument("plugin database statement exceeds its limit".into())
}

#[derive(Debug)]
pub struct ResultSet {
    pub columns: Vec<String>,
    pub column_types: Vec<Option<String>>,
    pub rows: Vec<Vec<Cell>>,
    pub changed: i64,
    pub last_row_id: i64,
}

impl ResultSet {
    pub fn storage_size(&self) -> usize {
        let names=self.columns.iter().map(|s|s.capacity()+size_of::<String>()).sum::<usize>();
        let types=self.column_types.iter().map(|s|size_of::<Option<String>>()+s.as_ref().map_or(0,String::capacity)).sum::<usize>();
        names+types+self.rows.iter().map(|row|{
            size_of::<Vec<Cell>>()+row.capacity()*size_of::<Cell>()+
                row.iter().map(|value|match value{
                    Cell::Blob(bytes)=>bytes.capacity(),Cell::Text(text)=>text.capacity(),_=>0,
                }).sum::<usize>()
        }).sum::<usize>()
    }
}

pub struct Connection {
    inner: Arc<turso_core::Connection>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection").field("closed", &self.is_closed()).finish()
    }
}

impl Connection {
    pub fn open(path: Option<&Path>) -> Result<Self> {
        let (io, name): (Arc<dyn IO>, &str) = match path {
            Some(path) => (
                Arc::new(storage::Storage::new(path)?),
                path.to_str().ok_or_else(||Error::InvalidArgument("non-UTF8 database name".into()))?,
            ),
            None => (Arc::new(MemoryIO::new()), ":memory:"),
        };
        let options = DatabaseOpts::new().with_attach(false).with_vacuum(false);
        let database = Database::open(io, name, OpenOptions::new(Arc::new(SqliteDialect)).db_opts(options))?;
        let inner = database.connect()?;
        inner.set_temp_store(turso_core::TempStore::Memory);
        inner.set_load_extension_enabled(false);
        inner.set_query_timeout(Duration::from_secs(2));
        inner.execute("PRAGMA cache_size = -512")?;
        Ok(Self { inner })
    }

    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }

    pub fn close(&self) -> Result<()> {
        if !self.is_closed() {
            self.inner.close()?;
        }
        Ok(())
    }

    pub fn in_transaction(&self) -> bool {
        !self.inner.get_auto_commit()
    }

    fn prepare(&self, sql: &str) -> Result<turso_core::Statement> {
        if sql.len() > MAX_SQL || sql.as_bytes().contains(&0) {
            return Err(limit());
        }
        let (command, _) = self.inner.dialect().parse(sql)?;
        let mut command = command.ok_or_else(|| Error::InvalidArgument("empty statement".into()))?;
        if let Cmd::Stmt(Stmt::CreateTable { body: CreateTableBody::ColumnsAndConstraints { options, .. }, .. }) = &mut command
            && options.without_rowid_text.take().is_some()
        {
            return self.prepare(&command.to_string());
        }
        let stmt = match &command {
            Cmd::Stmt(stmt) | Cmd::Explain(stmt) | Cmd::ExplainQueryPlan { stmt, .. } => stmt,
        };
        let allowed = match stmt {
            Stmt::Attach {..} | Stmt::Detach {..} | Stmt::Vacuum {..} | Stmt::CreateVirtualTable(_) => false,
            Stmt::Pragma { name, body: Some(body) } if name.name.as_str().eq_ignore_ascii_case("cache_size") => {
                let pages = numeric_pragma(body)?.clamp(-8192,2048);
                return self.inner.prepare(&format!("PRAGMA cache_size = {pages}"));
            }
            Stmt::Pragma { name, body: Some(body) } if name.name.as_str().eq_ignore_ascii_case("busy_timeout") => {
                let timeout=numeric_pragma(body)?.clamp(0,50);
                return self.inner.prepare(&format!("PRAGMA busy_timeout = {timeout}"));
            }
            Stmt::Pragma { name, body: Some(_) } if matches!(name.name.as_str().to_ascii_lowercase().as_str(),
                "temp_store" | "mmap_size" | "locking_mode" | "count_changes" | "auto_vacuum" | "page_size" | "journal_size_limit"
                | "wal_autocheckpoint" | "cache_spill" | "threads") => {
                return self.inner.prepare("PRAGMA temp_store = MEMORY");
            }
            Stmt::Pragma { name, body: Some(_) } => matches!(name.name.as_str().to_ascii_lowercase().as_str(),
                "application_id" | "foreign_keys" | "foreign_key_list" | "foreign_key_check" |
                "recursive_triggers" | "table_info" | "table_xinfo" | "index_list" | "index_info" |
                "index_xinfo" | "user_version" | "query_only" | "integrity_check" | "quick_check" |
                "journal_mode" | "synchronous" | "wal_checkpoint" | "case_sensitive_like"),
            _ => true,
        };
        if !allowed {
            return Err(Error::InvalidArgument("operation unavailable on a plugin database".into()));
        }
        let statement = self.inner.prepare_translated_cmd(command, sql)?;
        if statement.num_columns() > MAX_COLUMNS || statement.parameters_count() > MAX_PARAMETERS {
            return Err(limit());
        }
        Ok(statement)
    }

    pub fn version(&self) -> Result<String> {
        match self.execute("SELECT sqlite_version()", Vec::new(), 1)?.rows.pop().and_then(|mut row| row.pop()) {
            Some(Cell::Text(version)) => Ok(version),
            _ => Err(Error::InternalError("missing SQLite version".into())),
        }
    }

    pub fn parameter_count(&self, sql: &str) -> Result<usize> {
        self.prepare(sql).map(|statement| statement.parameters_count())
    }

    pub fn execute(&self, sql: &str, params: Vec<Cell>, max_rows: usize) -> Result<ResultSet> {
        let mut statement = self.prepare(sql)?;
        if params.len() > statement.parameters_count() {
            return Err(Error::InvalidArgument("parameter index out of range".into()));
        }
        for (i, param) in params.into_iter().enumerate() {
            statement.bind_at(NonZero::new(i + 1).unwrap(), param.into_value()?)?;
        }
        let column_types=(0..statement.num_columns()).map(|i|statement.get_column_decltype(i)).collect();
        let columns = (0..statement.num_columns()).map(|i| statement.get_column_name(i).into_owned()).collect();
        let before = self.inner.total_changes();
        let mut rows = Vec::new();
        let mut budget = MAX_BYTES;
        statement.run_with_row_callback(|row| {
            if max_rows != 0 && rows.len() >= max_rows {
                return Ok(());
            }
            if rows.len() >= MAX_ROWS {
                return Err(limit());
            }
            rows.push(row.get_values().map(|v| Cell::from_value(v, &mut budget)).collect::<Result<_>>()?);
            Ok(())
        })?;
        let changed = if before == self.inner.total_changes() { 0 } else { self.inner.changes() };
        Ok(ResultSet { columns, column_types, rows, changed, last_row_id: self.inner.last_insert_rowid() })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests;
