use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct Db(pub Mutex<Connection>);

const SCHEMA: &str = include_str!("../migrations/0001_init.sql");

pub fn open(app_data_dir: &PathBuf) -> Result<Db, String> {
    std::fs::create_dir_all(app_data_dir).map_err(|e| e.to_string())?;
    let conn = Connection::open(app_data_dir.join("instant-yt.db")).map_err(|e| e.to_string())?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
        .map_err(|e| e.to_string())?;
    conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    migrate(&conn)?;
    Ok(Db(Mutex::new(conn)))
}

pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
        .ok()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        rusqlite::params![key, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Additive migrations for databases created before a column existed.
/// Each is guarded by a table_info check so re-running is a no-op.
fn migrate(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(drafts)")
        .map_err(|e| e.to_string())?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    for (name, ddl) in [
        ("edit_json", "ALTER TABLE drafts ADD COLUMN edit_json TEXT"),
        ("edited_path", "ALTER TABLE drafts ADD COLUMN edited_path TEXT"),
    ] {
        if !cols.iter().any(|c| c == name) {
            conn.execute_batch(ddl).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
