use crate::db::Db;
use crate::models::Draft;
use rusqlite::params;
use tauri::{Manager, State};

pub fn draft_row(conn: &rusqlite::Connection, id: i64) -> Result<Draft, String> {
    conn.query_row(
        "SELECT id, video_id, title, description, tags_json, links_json, thumb_path,
                trim_start_s, trim_end_s, privacy, category_id, made_for_kids, updated_at,
                edit_json, edited_path
         FROM drafts WHERE id=?1",
        [id],
        |r| {
            let tags_json: String = r.get(4)?;
            let links_json: String = r.get(5)?;
            Ok(Draft {
                id: r.get(0)?,
                video_id: r.get(1)?,
                title: r.get(2)?,
                description: r.get(3)?,
                tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                links: serde_json::from_str(&links_json).unwrap_or_default(),
                thumb_path: r.get(6)?,
                trim_start_s: r.get(7)?,
                trim_end_s: r.get(8)?,
                privacy: r.get(9)?,
                category_id: r.get(10)?,
                made_for_kids: r.get::<_, i64>(11)? != 0,
                updated_at: r.get(12)?,
                edit_json: r.get(13)?,
                edited_path: r.get(14)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_drafts(db: State<'_, Db>) -> Result<Vec<Draft>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let mut stmt = conn
        .prepare("SELECT id FROM drafts ORDER BY sort_order, id")
        .map_err(|e| e.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    ids.iter().map(|id| draft_row(&conn, *id)).collect()
}

/// Create a draft prefilled from the source video's metadata.
/// Idempotent per video: re-sending returns the existing draft.
#[tauri::command]
pub fn create_draft(db: State<'_, Db>, video_id: i64) -> Result<Draft, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let (title, description, tags_json): (String, Option<String>, String) = conn
        .query_row(
            "SELECT title, description, tags_json FROM videos WHERE id=?1",
            [video_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO drafts(video_id, title, description, tags_json, sort_order)
         VALUES(?1,?2,?3,?4,(SELECT COALESCE(MAX(sort_order),-1)+1 FROM drafts))
         ON CONFLICT(video_id) DO NOTHING",
        params![video_id, title, description.unwrap_or_default(), tags_json],
    )
    .map_err(|e| e.to_string())?;
    conn.execute("UPDATE videos SET state='drafted' WHERE id=?1", [video_id])
        .map_err(|e| e.to_string())?;
    let id: i64 = conn
        .query_row("SELECT id FROM drafts WHERE video_id=?1", [video_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    draft_row(&conn, id)
}

#[tauri::command]
pub fn reorder_drafts(db: State<'_, Db>, ids: Vec<i64>) -> Result<(), String> {
    let mut conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::db::set_order(&mut conn, "drafts", &ids)
}

#[tauri::command]
pub fn save_draft(db: State<'_, Db>, draft: Draft) -> Result<Draft, String> {
    if draft.title.chars().count() > 100 {
        return Err("title is over YouTube's 100 character limit".into());
    }
    if draft.description.chars().count() > 5000 {
        return Err("description is over YouTube's 5000 character limit".into());
    }
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "UPDATE drafts SET title=?1, description=?2, tags_json=?3, links_json=?4,
                trim_start_s=?5, trim_end_s=?6, privacy=?7, category_id=?8,
                made_for_kids=?9, updated_at=datetime('now')
         WHERE id=?10",
        params![
            draft.title,
            draft.description,
            serde_json::to_string(&draft.tags).unwrap_or_else(|_| "[]".into()),
            serde_json::to_string(&draft.links).unwrap_or_else(|_| "[]".into()),
            draft.trim_start_s,
            draft.trim_end_s,
            draft.privacy,
            draft.category_id,
            draft.made_for_kids as i64,
            draft.id
        ],
    )
    .map_err(|e| e.to_string())?;
    draft_row(&conn, draft.id)
}

#[tauri::command]
pub fn delete_draft(db: State<'_, Db>, draft_id: i64) -> Result<(), String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute("DELETE FROM drafts WHERE id=?1", [draft_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Bulk delete drafts in one transaction. Downloaded files stay on disk;
/// queued uploads for these drafts cascade away with them.
#[tauri::command]
pub fn delete_drafts(db: State<'_, Db>, draft_ids: Vec<i64>) -> Result<i64, String> {
    let mut conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let mut n = 0i64;
    for id in &draft_ids {
        n += tx
            .execute("DELETE FROM drafts WHERE id=?1", [id])
            .map_err(|e| e.to_string())? as i64;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(n)
}

/// Copy an uploaded image or extracted frame into app data as the draft
/// thumbnail, normalised to 1280x720 JPEG via ffmpeg.
#[tauri::command]
pub async fn set_draft_thumbnail(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    draft_id: i64,
    source_path: String,
) -> Result<Draft, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("thumbnails");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("draft-{draft_id}.jpg"));
    crate::sidecar::run_capture(
        &app,
        "ffmpeg",
        &["-y", "-i", &source_path,
          "-vf", "scale=1280:720:force_original_aspect_ratio=increase,crop=1280:720",
          "-q:v", "3", out.to_string_lossy().as_ref()],
    )
    .await?;
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "UPDATE drafts SET thumb_path=?1, updated_at=datetime('now') WHERE id=?2",
        params![out.to_string_lossy(), draft_id],
    )
    .map_err(|e| e.to_string())?;
    draft_row(&conn, draft_id)
}
