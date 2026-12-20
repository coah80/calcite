use super::{arg, rows::jdbc_type, sql_error};
use crate::vm::{Execution, Result, Value};
use calcite_database::{Cell, Connection, ResultSet};

fn columns(db: &Connection, table: &str, column: &str) -> Result<ResultSet> {
    let mut result=db.execute(
        "SELECT NULL AS TABLE_CAT, NULL AS TABLE_SCHEM, s.name AS TABLE_NAME, p.name AS COLUMN_NAME,
         0 AS DATA_TYPE, p.type AS TYPE_NAME, NULL AS COLUMN_SIZE, NULL AS BUFFER_LENGTH,
         NULL AS DECIMAL_DIGITS, 10 AS NUM_PREC_RADIX,
         CASE WHEN p.[notnull] OR p.pk>0 THEN 0 ELSE 1 END AS NULLABLE,
         NULL AS REMARKS, p.dflt_value AS COLUMN_DEF, NULL AS SQL_DATA_TYPE,
         NULL AS SQL_DATETIME_SUB, NULL AS CHAR_OCTET_LENGTH, p.cid+1 AS ORDINAL_POSITION,
         CASE WHEN p.[notnull] OR p.pk>0 THEN 'NO' ELSE 'YES' END AS IS_NULLABLE,
         NULL AS SCOPE_CATALOG, NULL AS SCOPE_SCHEMA, NULL AS SCOPE_TABLE, NULL AS SOURCE_DATA_TYPE,
         CASE WHEN p.pk=1 AND upper(p.type)='INTEGER' AND instr(upper(s.sql),'AUTOINCREMENT')>0
              THEN 'YES' ELSE 'NO' END AS IS_AUTOINCREMENT, 'NO' AS IS_GENERATEDCOLUMN
         FROM sqlite_schema AS s JOIN pragma_table_info(s.name) AS p
         WHERE s.type IN ('table','view') AND s.name LIKE ? AND p.name LIKE ?
         ORDER BY s.name,p.cid",vec![Cell::Text(table.into()),Cell::Text(column.into())],0
    ).map_err(sql_error)?;
    for row in &mut result.rows {
        if let Cell::Text(name) = &row[5] {
            let ty = name
                .split('(')
                .next()
                .unwrap_or(name)
                .trim()
                .to_ascii_uppercase();
            row[4] = Cell::Integer(jdbc_type(&ty).0.into());
        }
    }
    Ok(result)
}

pub(super) enum Constant {
    Flag(bool),
    Number(i32),
    Text(&'static str),
}

const TRUE_FLAGS: &[&str] = &[
    "allTablesAreSelectable", "isCatalogAtStart", "nullsAreSortedAtStart", "nullsAreSortedHigh",
    "storesMixedCaseIdentifiers", "supportsAlterTableWithAddColumn", "supportsBatchUpdates",
    "supportsColumnAliasing", "supportsCoreSQLGrammar", "supportsExpressionsInOrderBy",
    "supportsGetGeneratedKeys", "supportsGroupBy", "supportsLimitedOuterJoins", "supportsMinimumSQLGrammar",
    "supportsMixedCaseIdentifiers", "supportsMultipleTransactions", "supportsNamedParameters",
    "supportsNonNullableColumns", "supportsOuterJoins", "supportsSavepoints", "supportsSubqueriesInExists",
    "supportsSubqueriesInIns", "supportsTransactions", "supportsUnion", "supportsUnionAll", "usesLocalFiles",
];

const FLAG_PREFIXES: &[&str] =
    &["all", "does", "is", "locators", "nulls", "others", "owns", "stores", "supports", "uses"];

const TEXTS: &[(&str, &str)] = &[
    ("getCatalogSeparator", "."),
    ("getCatalogTerm", "catalog"),
    ("getDatabaseProductName", "SQLite"),
    ("getDriverName", "SQLite JDBC"),
    ("getExtraNameCharacters", ""),
    ("getIdentifierQuoteString", "\""),
    ("getNumericFunctions", ""),
    ("getProcedureTerm", "not_implemented"),
    ("getSchemaTerm", "schema"),
    ("getSearchStringEscape", "\\"),
    ("getSQLKeywords", "ABORT,ACTION,AFTER,ANALYZE,ATTACH,AUTOINCREMENT,BEFORE,CASCADE,CONFLICT,DATABASE,\
        DEFERRABLE,DEFERRED,DESC,DETACH,EXCLUSIVE,EXPLAIN,FAIL,GLOB,IGNORE,INDEX,INDEXED,INITIALLY,INSTEAD,ISNULL,\
        KEY,LIMIT,NOTNULL,OFFSET,PLAN,PRAGMA,QUERY,RAISE,REGEXP,REINDEX,RELEASE,RENAME,REPLACE,RESTRICT,SAVEPOINT,\
        TEMP,TEMPORARY,TRIGGER,VACUUM,VIEW,VIRTUAL"),
    ("getStringFunctions", ""),
    ("getSystemFunctions", ""),
    ("getTimeDateFunctions", "DATE,TIME,DATETIME,JULIANDAY,STRFTIME"),
];

const NUMBERS: &[(&str, i32)] = &[
    ("getDefaultTransactionIsolation", 8),
    ("getJDBCMajorVersion", 4),
    ("getJDBCMinorVersion", 2),
    ("getResultSetHoldability", 2),
    ("getSQLStateType", 2),
];

pub(super) fn constant(name: &str, result: &str) -> Option<Constant> {
    if let Some(&(_, text)) = TEXTS.iter().find(|entry| entry.0 == name) {
        return Some(Constant::Text(text));
    }
    if let Some(&(_, number)) = NUMBERS.iter().find(|entry| entry.0 == name) {
        return Some(Constant::Number(number));
    }
    match result {
        "Z" if FLAG_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) || name.ends_with("AreDetected") =>
            Some(Constant::Flag(TRUE_FLAGS.contains(&name))),
        "I" if name.starts_with("getMax") => Some(Constant::Number(0)),
        _ => None,
    }
}

fn imported_keys(db: &Connection, table: &str) -> Result<ResultSet> {
    db.execute(
        "SELECT NULL AS PKTABLE_CAT, NULL AS PKTABLE_SCHEM, f.[table] AS PKTABLE_NAME, f.[to] AS PKCOLUMN_NAME,
         NULL AS FKTABLE_CAT, NULL AS FKTABLE_SCHEM, ?1 AS FKTABLE_NAME, f.[from] AS FKCOLUMN_NAME,
         f.seq+1 AS KEY_SEQ, CASE f.on_update WHEN 'CASCADE' THEN 0 WHEN 'RESTRICT' THEN 1 WHEN 'SET NULL' THEN 2
         WHEN 'SET DEFAULT' THEN 4 ELSE 3 END AS UPDATE_RULE, CASE f.on_delete WHEN 'CASCADE' THEN 0
         WHEN 'RESTRICT' THEN 1 WHEN 'SET NULL' THEN 2 WHEN 'SET DEFAULT' THEN 4 ELSE 3 END AS DELETE_RULE,
         'FK_' || ?1 || '_' || f.id AS FK_NAME, 'PK_' || f.[table] AS PK_NAME, 7 AS DEFERRABILITY
         FROM pragma_foreign_key_list(?1) AS f ORDER BY PKTABLE_NAME, KEY_SEQ",
        vec![Cell::Text(table.into())], 0
    ).map_err(sql_error)
}

fn indexes(db: &Connection, table: &str, unique: bool) -> Result<ResultSet> {
    db.execute(
        "SELECT NULL AS TABLE_CAT, NULL AS TABLE_SCHEM, ? AS TABLE_NAME,
         CASE WHEN il.[unique] THEN 0 ELSE 1 END AS NON_UNIQUE, NULL AS INDEX_QUALIFIER,
         il.name AS INDEX_NAME, 3 AS TYPE, ii.seqno+1 AS ORDINAL_POSITION, ii.name AS COLUMN_NAME,
         NULL AS ASC_OR_DESC, 0 AS CARDINALITY, 0 AS PAGES, NULL AS FILTER_CONDITION
         FROM pragma_index_list(?) AS il, pragma_index_info(il.name) AS ii
         WHERE il.[unique] OR NOT ?
         ORDER BY NON_UNIQUE, INDEX_NAME, ORDINAL_POSITION",
        vec![Cell::Text(table.into()), Cell::Text(table.into()), Cell::Integer(unique.into())], 0
    ).map_err(sql_error)
}

fn primary_keys(db: &Connection, table: &str) -> Result<ResultSet> {
    db.execute(
        "SELECT NULL AS TABLE_CAT, NULL AS TABLE_SCHEM, ?1 AS TABLE_NAME, name AS COLUMN_NAME,
         pk AS KEY_SEQ, 'PK_' || ?1 AS PK_NAME FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk",
        vec![Cell::Text(table.into())], 0
    ).map_err(sql_error)
}

impl Execution<'_> {
    pub(super) fn schema_metadata(&mut self, connection: Value, method: &str, args: &[Value]) -> Result<Value> {
        let pattern = |index| -> Result<&str> {
            let value = arg(args, index)?;
            if value == Value::Null {
                Ok("%")
            } else {
                self.text(value)
            }
        };
        let db = self.database(connection)?;
        let result = if method == "getTables" {
            let mut result = db.execute(
                "SELECT NULL AS TABLE_CAT, NULL AS TABLE_SCHEM, name AS TABLE_NAME,
                 upper(type) AS TABLE_TYPE, NULL AS REMARKS, NULL AS TYPE_CAT, NULL AS TYPE_SCHEM,
                 NULL AS TYPE_NAME, NULL AS SELF_REFERENCING_COL_NAME, NULL AS REF_GENERATION
                 FROM sqlite_schema WHERE type IN ('table','view') AND name LIKE ?
                 ORDER BY TABLE_TYPE, TABLE_NAME",
                vec![Cell::Text(pattern(2)?.into())], 0
            ).map_err(sql_error)?;
            let types = arg(args, 3)?;
            if types != Value::Null {
                let allowed = self.vm.heap.values(types)?;
                result.rows.retain(|row| matches!(&row[3],Cell::Text(name) if allowed.iter().any(|&ty|self.text(ty).is_ok_and(|t|t.eq_ignore_ascii_case(name)))));
            }
            result
        } else if method == "getCatalogs" {
            db.execute("SELECT NULL AS TABLE_CAT LIMIT 0", Vec::new(), 0).map_err(sql_error)?
        } else if method == "getSchemas" {
            db.execute("SELECT NULL AS TABLE_SCHEM, NULL AS TABLE_CATALOG LIMIT 0", Vec::new(), 0).map_err(sql_error)?
        } else if method == "getTableTypes" {
            db.execute("SELECT 'TABLE' AS TABLE_TYPE UNION ALL SELECT 'VIEW'", Vec::new(), 0).map_err(sql_error)?
        } else if method == "getImportedKeys" {
            imported_keys(&db, self.text(arg(args, 2)?)?)?
        } else if method == "getIndexInfo" {
            indexes(&db, self.text(arg(args, 2)?)?, arg(args, 3)?.truth())?
        } else if method == "getPrimaryKeys" {
            primary_keys(&db, self.text(arg(args, 2)?)?)?
        } else {
            columns(&db, pattern(2)?, pattern(3)?)?
        };
        self.charge(128 + result.rows.len() * 24)?;
        let statement =
            self.virtual_call(connection, "createStatement", "()Ljava/sql/Statement;", &[])?;
        self.new_result(statement, result)
    }
}

#[cfg(test)]
#[test]
fn columns_follow_schema_changes_and_patterns() {
    let db = Connection::open(None).unwrap();
    db.execute(
        "CREATE TABLE accounts(name TEXT NOT NULL,created INTEGER)",
        vec![],
        0,
    )
    .unwrap();
    let result = columns(&db, "acc%", "na_e").unwrap();
    assert_eq!(result.rows.len(), 1);
    assert!(matches!(&result.rows[0][3],Cell::Text(name) if name=="name"));
    assert!(matches!(result.rows[0][10], Cell::Integer(0)));
    assert!(
        columns(&db, "accounts", "last_login")
            .unwrap()
            .rows
            .is_empty()
    );
    db.execute(
        "ALTER TABLE accounts ADD COLUMN last_login INTEGER",
        vec![],
        0,
    )
    .unwrap();
    let result = columns(&db, "accounts", "last_login").unwrap();
    assert!(matches!(result.rows[0][4], Cell::Integer(4)));
    assert!(matches!(result.rows[0][16], Cell::Integer(3)));
}
