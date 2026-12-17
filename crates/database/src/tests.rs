use super::*;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("calcite-db-{}-{stamp}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn execute(connection: &Connection, sql: &str) -> ResultSet {
    connection.execute(sql, Vec::new(), 0).unwrap()
}

#[test]
fn binds_dynamic_types_rolls_back_and_reopens() {
    let dir = Directory::new();
    let path = dir.0.join("example.db");
    let db = Connection::open(Some(&path)).unwrap();
    execute(&db, "CREATE TABLE entries(id INTEGER PRIMARY KEY, name TEXT, weight REAL, data BLOB, optional INTEGER)");
    let params = vec![Cell::Integer(43), Cell::Text("Sam's 🧪".into()), Cell::Real(2.5), Cell::Blob(vec![255,0,4]), Cell::Null];
    let sql = "INSERT INTO entries VALUES(?, ?, ?, ?, ?)";
    assert_eq!(db.parameter_count(sql).unwrap(), 5);
    let insert = db.execute(sql, params.clone(), 0).unwrap();
    assert_eq!((insert.changed, insert.last_row_id), (1, 43));
    execute(&db, "BEGIN");
    assert!(db.in_transaction());
    assert_eq!(execute(&db, "DELETE FROM entries").changed, 1);
    execute(&db, "ROLLBACK");
    db.close().unwrap();
    assert!(db.is_closed());
    drop(db);
    assert!(fs::read(&path).unwrap().starts_with(b"SQLite format 3\0"));
    let db = Connection::open(Some(&path)).unwrap();
    let select = execute(&db, "SELECT id, name, weight, data, optional FROM entries");
    assert_eq!(select.columns, ["id","name","weight","data","optional"]);
    assert_eq!(select.rows, [params]);
    assert_eq!(select.changed, 0);
}

#[test]
fn returning_works_for_file_backed_databases() {
    let dir = Directory::new();
    let path = dir.0.join("positions.db");
    let db = Connection::open(Some(&path)).unwrap();
    execute(&db, "CREATE TABLE positions(id INTEGER PRIMARY KEY, name TEXT)");
    let saved = execute(&db, "INSERT INTO positions(name) VALUES ('home'), ('spawn') RETURNING id");
    assert_eq!(saved.rows, [vec![Cell::Integer(1)], vec![Cell::Integer(2)]]);
    let removed = execute(&db,"DELETE FROM positions WHERE id = 1 RETURNING name");
    assert_eq!(removed.rows, [vec![Cell::Text("home".into())]]);
    db.close().unwrap();
    assert_eq!(execute(&Connection::open(Some(&path)).unwrap(),"SELECT name FROM positions").rows, [vec![Cell::Text("spawn".into())]]);
}

#[test]
fn caps_plugin_page_cache_hints() {
    let db = Connection::open(None).unwrap();
    for (requested, actual) in [(10000, 2048), (-100000, -8192), (-1024, -1024)] {
        execute(&db, &format!("PRAGMA cache_size = {requested}"));
        assert_eq!(execute(&db, "PRAGMA cache_size").rows, [vec![Cell::Integer(actual)]]);
    }
}

#[test]
fn private_connections_and_result_limits() {
    let db = Connection::open(None).unwrap();
    execute(&db,"CREATE TABLE log(entry TEXT)");
    execute(&db,"INSERT INTO log VALUES ('a'), ('b')");
    let second = Connection::open(None).unwrap();
    assert!(second.execute("SELECT * FROM log", Vec::new(), 0).is_err());
    assert_eq!(db.execute("SELECT * FROM log",Vec::new(),1).unwrap().rows.len(),1);
    assert!(db.execute("SELECT * FROM log",vec![Cell::Null],0).is_err());
    assert!(db.execute("SELECT ?", vec![Cell::Blob(vec![0; MAX_BYTES])], 0).is_err());
}

#[test]
fn refuses_other_files_and_native_extensions() {
    let dir = Directory::new();
    let db = Connection::open(Some(&dir.0.join("data.db"))).unwrap();
    let other = dir.0.join("other.db");
    for sql in [
        format!("ATTACH DATABASE '{}' AS other",other.display()),
        format!("VACUUM INTO '{}'",other.display()),
        "SELECT load_extension('blocked')".into(),
    ] {
        assert!(db.execute(&sql,Vec::new(),0).is_err(),"{sql}");
    }
    assert!(!other.exists());
}

#[cfg(unix)]
#[test]
fn rejects_redirected_wal() {
    let dir = Directory::new();
    let other = dir.0.join("other");
    fs::write(&other, b"untouched").unwrap();
    std::os::unix::fs::symlink(&other,dir.0.join("data.db-wal")).unwrap();
    let db = Connection::open(Some(&dir.0.join("data.db")));
    assert!(db.and_then(|db| db.execute("CREATE TABLE test(a)",Vec::new(),0)).is_err());
    assert_eq!(fs::read(other).unwrap(), b"untouched");
}
