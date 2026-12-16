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
    // A download interrupted by app close/crash would otherwise sit in
    // 'downloading' forever; mark it failed so it can be retried
    // (yt-dlp resumes the .part file).
    let _ = conn.execute(
        "UPDATE videos SET state='failed' WHERE state='downloading'",
        [],
    );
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

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, String> {
    // Table names here are fixed literals from migrate(), never user input.
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| e.to_string())?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(cols)
}

/// Additive migrations for databases created before a column existed.
/// Each is guarded by a table_info check so re-running is a no-op.
fn migrate(conn: &Connection) -> Result<(), String> {
    let draft_cols = table_columns(conn, "drafts")?;
    for (name, ddl) in [
        ("edit_json", "ALTER TABLE drafts ADD COLUMN edit_json TEXT"),
        ("edited_path", "ALTER TABLE drafts ADD COLUMN edited_path TEXT"),
    ] {
        if !draft_cols.iter().any(|c| c == name) {
            conn.execute_batch(ddl).map_err(|e| e.to_string())?;
        }
    }
    // When an upload actually finished — the daily cap counts this, not
    // created_at (enqueue time), or bulk items rolling past midnight
    // would undercount against the next day's allowance.
    if !table_columns(conn, "upload_queue")?.iter().any(|c| c == "completed_at") {
        conn.execute_batch("ALTER TABLE upload_queue ADD COLUMN completed_at TEXT")
            .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "UPDATE upload_queue SET completed_at = created_at WHERE status='done'",
        )
        .map_err(|e| e.to_string())?;
    }
    // Actual pixel dimensions of the downloaded file (display dims,
    // rotation applied) so Shorts aspect problems are visible/stored.
    for name in ["width", "height"] {
        if !table_columns(conn, "videos")?.iter().any(|c| c == name) {
            conn.execute_batch(&format!("ALTER TABLE videos ADD COLUMN {name} INTEGER"))
                .map_err(|e| e.to_string())?;
        }
    }
    // publishAt baked into the persisted resumable session at init.
    // A session may only be reused when this still matches the job's
    // publishAt — otherwise its metadata (schedule/privacy/title) is
    // stale and completing it could publish immediately.
    if !table_columns(conn, "upload_queue")?.iter().any(|c| c == "session_publish_at") {
        conn.execute_batch("ALTER TABLE upload_queue ADD COLUMN session_publish_at TEXT")
            .map_err(|e| e.to_string())?;
    }
    // Human-readable note on a queue row (e.g. publish time passed
    // before the upload happened, so it posted immediately instead).
    if !table_columns(conn, "upload_queue")?.iter().any(|c| c == "note") {
        conn.execute_batch("ALTER TABLE upload_queue ADD COLUMN note TEXT")
            .map_err(|e| e.to_string())?;
    }
    // Per-draft auto-comment override (null/empty = Settings template).
    if !table_columns(conn, "drafts")?.iter().any(|c| c == "comment_text") {
        conn.execute_batch("ALTER TABLE drafts ADD COLUMN comment_text TEXT")
            .map_err(|e| e.to_string())?;
    }
    // Auto-comment outcome per upload (posted id / failed + error).
    for name in ["comment_id", "comment_status", "comment_error"] {
        if !table_columns(conn, "upload_queue")?.iter().any(|c| c == name) {
            conn.execute_batch(&format!("ALTER TABLE upload_queue ADD COLUMN {name} TEXT"))
                .map_err(|e| e.to_string())?;
        }
    }
    // Manual drag-and-drop order. Backfill preserves the order each list
    // showed before the column existed; new rows append at the end.
    for (table, backfill) in [
        (
            "channels",
            "UPDATE channels SET sort_order = (
               SELECT rn - 1 FROM (
                 SELECT id, ROW_NUMBER() OVER (ORDER BY added_at, id) AS rn FROM channels
               ) WHERE id = channels.id)",
        ),
        (
            "drafts",
            "UPDATE drafts SET sort_order = (
               SELECT rn - 1 FROM (
                 SELECT id, ROW_NUMBER() OVER (ORDER BY updated_at DESC, id DESC) AS rn FROM drafts
               ) WHERE id = drafts.id)",
        ),
        (
            "upload_queue",
            "UPDATE upload_queue SET sort_order = (
               SELECT rn - 1 FROM (
                 SELECT id, ROW_NUMBER() OVER (
                   ORDER BY datetime(COALESCE(scheduled_at, created_at)), id
                 ) AS rn FROM upload_queue
               ) WHERE id = upload_queue.id)",
        ),
    ] {
        if !table_columns(conn, table)?.iter().any(|c| c == "sort_order") {
            conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0"
            ))
            .map_err(|e| e.to_string())?;
            conn.execute_batch(backfill).map_err(|e| e.to_string())?;
        }
    }
    // --- Multiple destination channels ------------------------------
    // destinations: one row per connected channel (tokens stay in the
    // OS credential store, keyed by yt_channel_id). The legacy single
    // `destination` row (id=1) is copied in as the default so existing
    // installs keep their connection; auth.rs lazily moves the legacy
    // keyring token to the per-channel key on first use.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS destinations (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           yt_channel_id TEXT NOT NULL UNIQUE,
           handle TEXT,
           title TEXT NOT NULL,
           avatar_url TEXT,
           sort_order INTEGER NOT NULL DEFAULT 0,
           is_default INTEGER NOT NULL DEFAULT 0,
           scopes TEXT,
           connected_at TEXT NOT NULL DEFAULT (datetime('now'))
         )",
    )
    .map_err(|e| e.to_string())?;
    let dest_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM destinations", [], |r| r.get(0))
        .unwrap_or(0);
    if dest_count == 0 {
        let scopes = get_setting(conn, "oauth_scopes");
        conn.execute(
            "INSERT INTO destinations(yt_channel_id, title, avatar_url, sort_order, is_default, scopes)
             SELECT yt_channel_id, title, avatar_url, 0, 1, ?1 FROM destination WHERE id=1",
            rusqlite::params![scopes],
        )
        .map_err(|e| e.to_string())?;
    }
    // Per-draft destination multi-select (JSON array of destination ids).
    if !table_columns(conn, "drafts")?.iter().any(|c| c == "destination_ids_json") {
        conn.execute_batch("ALTER TABLE drafts ADD COLUMN destination_ids_json TEXT")
            .map_err(|e| e.to_string())?;
    }
    // Existing drafts default to the current (default) destination.
    conn.execute_batch(
        "UPDATE drafts SET destination_ids_json =
           (SELECT '[' || id || ']' FROM destinations WHERE is_default=1 LIMIT 1)
         WHERE (destination_ids_json IS NULL OR destination_ids_json='[]')
           AND EXISTS (SELECT 1 FROM destinations WHERE is_default=1)",
    )
    .map_err(|e| e.to_string())?;
    // Queue rows carry their destination (+ title/avatar snapshot so
    // history survives removing the destination).
    for (name, ddl) in [
        ("destination_id", "ALTER TABLE upload_queue ADD COLUMN destination_id INTEGER"),
        ("dest_title", "ALTER TABLE upload_queue ADD COLUMN dest_title TEXT"),
        ("dest_avatar_url", "ALTER TABLE upload_queue ADD COLUMN dest_avatar_url TEXT"),
    ] {
        if !table_columns(conn, "upload_queue")?.iter().any(|c| c == name) {
            conn.execute_batch(ddl).map_err(|e| e.to_string())?;
        }
    }
    conn.execute_batch(
        "UPDATE upload_queue SET
           destination_id = (SELECT id FROM destinations WHERE is_default=1 LIMIT 1),
           dest_title = (SELECT title FROM destinations WHERE is_default=1 LIMIT 1),
           dest_avatar_url = (SELECT avatar_url FROM destinations WHERE is_default=1 LIMIT 1)
         WHERE destination_id IS NULL
           AND EXISTS (SELECT 1 FROM destinations WHERE is_default=1)",
    )
    .map_err(|e| e.to_string())?;
    // --- Instagram sources -----------------------------------------
    // platform generalizes channels/videos ('youtube' default so
    // existing rows are untouched, 'instagram', 'local'). Instagram
    // ids are stored prefixed ('ig:<username>' / 'ig:<shortcode>') in
    // the existing unique columns, so no table rebuild is needed and
    // an Instagram handle can never collide with a YouTube id or the
    // 'local' pseudo-channel. fetch_count = posts scanned per tab,
    // the cursor fetch-more continues from.
    if !table_columns(conn, "channels")?.iter().any(|c| c == "platform") {
        conn.execute_batch(
            "ALTER TABLE channels ADD COLUMN platform TEXT NOT NULL DEFAULT 'youtube'",
        )
        .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "UPDATE channels SET platform='local' WHERE yt_channel_id='local'",
        )
        .map_err(|e| e.to_string())?;
    }
    if !table_columns(conn, "channels")?.iter().any(|c| c == "fetch_count") {
        conn.execute_batch(
            "ALTER TABLE channels ADD COLUMN fetch_count INTEGER NOT NULL DEFAULT 0",
        )
        .map_err(|e| e.to_string())?;
    }
    if !table_columns(conn, "videos")?.iter().any(|c| c == "platform") {
        conn.execute_batch(
            "ALTER TABLE videos ADD COLUMN platform TEXT NOT NULL DEFAULT 'youtube'",
        )
        .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "UPDATE videos SET platform=(
               SELECT platform FROM channels WHERE channels.id=videos.channel_id)
             WHERE EXISTS (SELECT 1 FROM channels WHERE channels.id=videos.channel_id)",
        )
        .map_err(|e| e.to_string())?;
    }
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS channels_platform_id
           ON channels(platform, yt_channel_id);
         CREATE UNIQUE INDEX IF NOT EXISTS videos_platform_id
           ON videos(platform, yt_video_id)",
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Persist a manual row order: sort_order = position in `ids`.
/// Table is matched against a fixed whitelist; ids are bound parameters.
pub fn set_order(conn: &mut Connection, table: &str, ids: &[i64]) -> Result<(), String> {
    let sql = match table {
        "channels" => "UPDATE channels SET sort_order=?1 WHERE id=?2",
        "drafts" => "UPDATE drafts SET sort_order=?1 WHERE id=?2",
        "upload_queue" => "UPDATE upload_queue SET sort_order=?1 WHERE id=?2",
        "destinations" => "UPDATE destinations SET sort_order=?1 WHERE id=?2",
        _ => return Err(format!("cannot reorder {table}")),
    };
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    for (pos, id) in ids.iter().enumerate() {
        tx.execute(sql, rusqlite::params![pos as i64, id])
            .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}
