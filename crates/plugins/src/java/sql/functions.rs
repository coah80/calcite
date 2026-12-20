use std::cmp::Ordering;
use std::fmt::Write;

use calcite_database::{Cell, ResultSet};

use super::{AGGREGATE, FUNCTION, arg, invalid, rows};
use crate::vm::{Data, Execution, Member, Result, Value};

pub(super) struct FunctionQuery {
    pub(super) sql: String,
    function: Value,
    name: String,
    arity: usize,
    descending: Option<bool>,
    limit: Option<usize>,
}

fn compare(left: &Cell, right: &Cell) -> Ordering {
    use Cell::*;
    match (left, right) {
        (Null, Null) => Ordering::Equal,
        (Null, _) => Ordering::Less,
        (_, Null) => Ordering::Greater,
        (Blob(a), Blob(b)) => a.cmp(b),
        (Blob(_), _) => Ordering::Greater,
        (_, Blob(_)) => Ordering::Less,
        (Text(a), Text(b)) => a.cmp(b),
        (Text(_), _) => Ordering::Greater,
        (_, Text(_)) => Ordering::Less,
        (Integer(a), Integer(b)) => a.cmp(b),
        _ => rows::number(left).total_cmp(&rows::number(right)),
    }
}

fn numbered(sql: &str) -> Option<String> {
    let mut quote = None;
    let mut output = String::with_capacity(sql.len());
    let mut parameter = 0;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        output.push(c);
        if quote == Some(c) { quote = None; }
        else if quote.is_none() {
            match c {
                '\'' | '"' | '`' => quote = Some(c),
                '[' => quote = Some(']'),
                '-' if chars.peek() == Some(&'-') => return None,
                '/' if chars.peek() == Some(&'*') => return None,
                '?' => {
                    if chars.peek().is_some_and(char::is_ascii_digit) { return None; }
                    parameter += 1;
                    write!(output, "{parameter}").ok()?;
                }
                _ => {}
            }
        }
    }
    quote.is_none().then_some(output)
}

impl Execution<'_> {
    pub(super) fn sqlite_function(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        Ok(Some(match m.name {
            "<init>" => {
                self.put(this, "sqlArgs", Null)?;
                Null
            }
            "create" | "destroy" => {
                let connection = first()?;
                self.database(connection)?;
                let name = self.text(arg(args, 1)?)?;
                if name.is_empty() || name.len() > 255 || name.contains('\0') {
                    return Err(invalid("invalid SQLite function name"));
                }
                let key = format!("function:{}", name.to_ascii_lowercase());
                let function = if m.name == "create" {
                    let function = arg(args, 2)?;
                    if !self.is_instance(function, FUNCTION)? { return Err(invalid("invalid SQLite function")); }
                    let arity = if args.len() == 5 { args[3].int()? } else { -1 };
                    if !(-1..=127).contains(&arity) { return Err(invalid("invalid function arity")); }
                    self.put(function, "sqlArity", Int(arity))?;
                    function
                } else { Null };
                self.put(connection, &key, function)?;
                self.put(connection, "hasFunctions", true.into())?;
                Null
            }
            "args" => Int(self.vm.heap.values(self.field(this, "sqlArgs"))?.len() as i32),
            "error" => return Err(invalid(self.text(first()?)?)),
            "result" => {
                self.put(this, "sqlResult", args.first().copied().unwrap_or(Null))?;
                Null
            }
            "value_text" | "value_blob" | "value_int" | "value_long" | "value_double" | "value_type" => {
                let index = first()?.int()? as usize;
                let value = self.vm.heap.values(self.field(this, "sqlArgs"))?.get(index).copied()
                    .ok_or_else(|| invalid("function argument index out of bounds"))?;
                if m.name == "value_text" && (value == Null || self.vm.heap.class(value).ok() == Some("java/lang/String"))
                    || m.name == "value_blob" && (value == Null || self.vm.heap.class(value).ok() == Some("[B"))
                { return Ok(Some(value)); }
                let cell = self.sql_param(value)?;
                match m.name {
                    "value_type" => Int(match cell {
                        Cell::Integer(_) => 1, Cell::Real(_) => 2, Cell::Text(_) => 3, Cell::Blob(_) => 4, Cell::Null => 5,
                    }),
                    "value_text" => self.string(rows::string(&cell))?,
                    "value_blob" => self.allocate("[B", Data::Bytes(rows::string(&cell).into_bytes()))?,
                    "value_long" => Value::Long(rows::integer(&cell)),
                    "value_int" => Int(rows::integer(&cell) as i32),
                    _ => Value::Double(rows::number(&cell)),
                }
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn function_query(&self, connection: Value, query: &str) -> Result<Option<FunctionQuery>> {
        if !self.field(connection, "hasFunctions").truth() { return Ok(None); }
        let query = query.trim().trim_end_matches(';').trim_end();
        if !query.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("select")) { return Ok(None); }
        let Some(sql) = numbered(query) else { return Ok(None) };
        let upper = sql.to_ascii_uppercase();
        let order = upper.rfind("ORDER BY ");
        let start = order.map_or(6, |i| i + 9);
        let expression = sql[start..].trim_start();
        let Some((name, rest)) = expression.split_once('(') else { return Ok(None) };
        let function = self.field(connection, &format!("function:{}", name.trim().to_ascii_lowercase()));
        if function == Value::Null { return Ok(None); }
        let (arguments, tail) = rest.split_once(')').ok_or_else(|| invalid("missing closing parenthesis"))?;
        let arity = if arguments.trim().is_empty() { 0 } else { arguments.split(',').count() };
        let expected = self.field(function, "sqlArity").int()?;
        if arity > 127 || expected >= 0 && arity != expected as usize { return Err(invalid("wrong function arity")); }
        let args = if arity == 0 { "NULL" } else { arguments };
        let mut limit = None;
        let mut label = expression[..expression.len()-tail.len()].to_owned();
        let (sql, descending) = if let Some(order) = order {
            let from = upper[..order].find("FROM ").ok_or_else(|| invalid("missing source table"))?;
            let mut words = tail.split_whitespace().peekable();
            let descending = words.next_if(|s| s.eq_ignore_ascii_case("desc")).is_some();
            if !descending { words.next_if(|s| s.eq_ignore_ascii_case("asc")); }
            if words.next_if(|s| s.eq_ignore_ascii_case("limit")).is_some() {
                limit = Some(words.next().and_then(|s| s.parse().ok()).ok_or_else(|| invalid("invalid limit"))?);
            }
            if words.next().is_some() { return Err(invalid("unsupported function ordering")); }
            (format!("{}, {args} {}", &sql[..from], &sql[from..order]), Some(descending))
        } else {
            let tail = tail.trim();
            let source = if tail.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("as ")) {
                let (alias, source) = tail[3..].trim_start().split_once(char::is_whitespace).unwrap_or((&tail[3..], ""));
                label = alias.trim_matches(['`', '"']).to_owned();
                source
            } else { tail };
            (format!("SELECT {args} {source}"), None)
        };
        Ok(Some(FunctionQuery { sql, function, name: label, arity, descending, limit }))
    }

    pub(super) fn apply_function(&mut self, call: FunctionQuery, mut rows: ResultSet, max: usize) -> Result<ResultSet> {
        let aggregate = self.is_instance(call.function, AGGREGATE)?;
        let function = if aggregate {
            let class = self.object(call.function)?.class.clone();
            self.copy_object(call.function, &class)?
        } else { call.function };
        let columns = rows.columns.len().checked_sub(call.arity.max(1)).ok_or_else(|| invalid("invalid arguments"))?;
        if call.descending.is_none() && columns != 0 || aggregate && call.descending.is_some() {
            return Err(invalid("unsupported function projection"));
        }
        rows.columns.truncate(columns);
        rows.column_types.truncate(columns);
        let args = self.allocate("[Ljava/lang/Object;", Data::Values(vec![Value::Null; call.arity]))?;
        self.put(function, "sqlArgs", args)?;
        let result = (|| {
            for row in &mut rows.rows {
                for (i, cell) in row.drain(columns..).take(call.arity).enumerate() {
                    let value = match cell {
                        Cell::Null => Value::Null,
                        Cell::Integer(n) => Value::Long(n),
                        Cell::Real(n) => Value::Double(n),
                        Cell::Text(s) => self.string(s)?,
                        Cell::Blob(b) => self.allocate("[B", Data::Bytes(b))?,
                    };
                    self.vm.heap.values_mut(args)?[i] = value;
                }
                self.put(function, "sqlResult", Value::Null)?;
                self.virtual_call(function, if aggregate { "xStep" } else { "xFunc" }, "()V", &[])?;
                if !aggregate { row.push(self.sql_param(self.field(function, "sqlResult"))?); }
            }
            if aggregate {
                self.virtual_call(function, "xFinal", "()V", &[])?;
                rows.rows = vec![vec![self.sql_param(self.field(function, "sqlResult"))?]];
            }
            if let Some(descending) = call.descending {
                rows.rows.sort_by(|a, b| {
                    let order = compare(&a[columns], &b[columns]);
                    if descending { order.reverse() } else { order }
                });
                if let Some(limit) = call.limit { rows.rows.truncate(limit); }
                for row in &mut rows.rows { row.pop(); }
            } else {
                rows.columns.push(call.name);
                rows.column_types.push(None);
            }
            if max != 0 { rows.rows.truncate(max); }
            Ok(rows)
        })();
        self.put(function, "sqlArgs", Value::Null)?;
        self.put(function, "sqlResult", Value::Null)?;
        result
    }
}
