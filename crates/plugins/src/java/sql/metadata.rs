use super::{arg, rows::jdbc_type, sql_error};
use crate::vm::{Execution, Result, Value};
use calcite_database::{Cell, Connection, ResultSet};

fn columns(db: &Connection, table: &str, column: &str) -> Result<ResultSet> {
    let mut result=db.execute(
        "SELECT NULL AS TABLE_CAT, NULL AS TABLE_SCHEM, s.name AS TABLE_NAME, p.name AS COLUMN_NAME,
         0 AS DATA_TYPE, p.type AS TYPE_NAME, NULL AS COLUMN_SIZE, NULL AS BUFFER_LENGTH,
         NULL AS DECIMAL_DIGITS, 10 AS NUM_PREC_RADIX, 1-p.[notnull] AS NULLABLE,
         NULL AS REMARKS, p.dflt_value AS COLUMN_DEF, NULL AS SQL_DATA_TYPE,
         NULL AS SQL_DATETIME_SUB, NULL AS CHAR_OCTET_LENGTH, p.cid+1 AS ORDINAL_POSITION,
         CASE WHEN p.[notnull]=1 THEN 'NO' ELSE 'YES' END AS IS_NULLABLE,
         NULL AS SCOPE_CATALOG, NULL AS SCOPE_SCHEMA, NULL AS SCOPE_TABLE, NULL AS SOURCE_DATA_TYPE,
         '' AS IS_AUTOINCREMENT, '' AS IS_GENERATEDCOLUMN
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
