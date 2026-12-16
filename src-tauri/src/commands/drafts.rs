use crate::db::Db;
use crate::models::Draft;
use rusqlite::params;
use tauri::{Manager, State};

/// Extract http(s) URLs from a description, in order, deduped.
/// Trailing sentence punctuation and unmatched closing brackets are
/// trimmed ("(see https://x.com/a)." -> "https://x.com/a").
/// Bare domains without a scheme are intentionally not matched —
/// too many false positives (file names, "youtu.be" in prose is fine
/// to miss; real affiliate links carry https://).
pub fn extract_links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"' || c == '\'') {
        let Some(start) = token.find("http://").or_else(|| token.find("https://")) else { continue };
        let mut url = &token[start..];
        loop {
            let trimmed = url.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let trimmed = if trimmed.ends_with(')') && !trimmed.contains('(') {
                &trimmed[..trimmed.len() - 1]
            } else if trimmed.ends_with(']') && !trimmed.contains('[') {
                &trimmed[..trimmed.len() - 1]
            } else {
                trimmed
            };
            if trimmed.len() == url.len() { break; }
            url = trimmed;
        }
        // Must have something after the scheme and a dot in the host.
        let host = url.split("://").nth(1).unwrap_or("");
        if host.len() > 3 && host.contains('.') && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
    }
    out
}

pub fn draft_row(conn: &rusqlite::Connection, id: i64) -> Result<Draft, String> {
    conn.query_row(
        "SELECT id, video_id, title, description, tags_json, links_json, thumb_path,
                trim_start_s, trim_end_s, privacy, category_id, made_for_kids, updated_at,
                edit_json, edited_path, comment_text, destination_ids_json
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
                comment_text: r.get(15)?,
                destination_ids: r
                    .get::<_, Option<String>>(16)?
                    .and_then(|j| serde_json::from_str(&j).ok())
                    .unwrap_or_default(),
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
    let (title, description, tags_json, platform, source_url, handle): (
        String, Option<String>, String, String, String, Option<String>,
    ) = conn
        .query_row(
            "SELECT v.title, v.description, v.tags_json, v.platform, v.source_url, c.handle
             FROM videos v JOIN channels c ON c.id=v.channel_id WHERE v.id=?1",
            [video_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .map_err(|e| e.to_string())?;
    let mut description = description.unwrap_or_default();
    // Instagram drafts carry a source credit (caption alone doesn't
    // say where it came from once it lands on YouTube).
    if platform == "instagram" && !description.contains(&source_url) {
        let credit = match &handle {
            Some(h) => format!("Source: {h} on Instagram\n{source_url}"),
            None => format!("Source: {source_url}"),
        };
        description = if description.trim().is_empty() {
            credit
        } else {
            format!("{description}\n\n{credit}")
        };
    }
    // Affiliate/extra links embedded in the original description are
    // extracted into the links field. They also stay in the description
    // (no content loss); upload skips appending ones already present.
    let links = extract_links(&description);
    let links_json = serde_json::to_string(&links).unwrap_or_else(|_| "[]".into());
    // New drafts start aimed at the default destination.
    let default_dest: Option<i64> = conn
        .query_row(
            "SELECT id FROM destinations ORDER BY is_default DESC, sort_order, id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();
    let dest_json = serde_json::to_string(
        &default_dest.map(|id| vec![id]).unwrap_or_default(),
    )
    .unwrap_or_else(|_| "[]".into());
    conn.execute(
        "INSERT INTO drafts(video_id, title, description, tags_json, links_json, sort_order, destination_ids_json)
         VALUES(?1,?2,?3,?4,?5,(SELECT COALESCE(MAX(sort_order),-1)+1 FROM drafts),?6)
         ON CONFLICT(video_id) DO NOTHING",
        params![video_id, title, description, tags_json, links_json, dest_json],
    )
    .map_err(|e| e.to_string())?;
    // Existing draft created before extraction (or before meta was
    // fetched): backfill links only if the field is still empty, so
    // user edits are never overwritten.
    if !links.is_empty() {
        conn.execute(
            "UPDATE drafts SET links_json=?1
             WHERE video_id=?2 AND (links_json IS NULL OR links_json='[]' OR links_json='')",
            params![links_json, video_id],
        )
        .map_err(|e| e.to_string())?;
    }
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
    // Keep only ids of destinations that still exist, deduped, in order.
    let mut dest_ids: Vec<i64> = Vec::new();
    for id in &draft.destination_ids {
        let exists = conn
            .query_row("SELECT COUNT(*) FROM destinations WHERE id=?1", [id], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            > 0;
        if exists && !dest_ids.contains(id) {
            dest_ids.push(*id);
        }
    }
    conn.execute(
        "UPDATE drafts SET title=?1, description=?2, tags_json=?3, links_json=?4,
                trim_start_s=?5, trim_end_s=?6, privacy=?7, category_id=?8,
                made_for_kids=?9, comment_text=?10, destination_ids_json=?11,
                updated_at=datetime('now')
         WHERE id=?12",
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
            draft.comment_text.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            serde_json::to_string(&dest_ids).unwrap_or_else(|_| "[]".into()),
            draft.id
        ],
    )
    .map_err(|e| e.to_string())?;
    // Edited metadata (privacy/title/…) invalidates any resumable
    // session created from the old draft — completing it would upload
    // with stale metadata. Uploading rows are left alone.
    let _ = conn.execute(
        "UPDATE upload_queue SET resumable_session_url=NULL, session_publish_at=NULL
         WHERE draft_id=?1 AND status IN ('queued','failed')",
        [draft.id],
    );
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

#[cfg(test)]
mod tests {
    use super::extract_links;

    #[test]
    fn extracts_in_order_deduped() {
        let d = "Buy here https://amzn.to/3abc and https://example.com/x?y=1\nAgain https://amzn.to/3abc";
        assert_eq!(extract_links(d), vec!["https://amzn.to/3abc", "https://example.com/x?y=1"]);
    }

    #[test]
    fn trims_punctuation_and_brackets() {
        let d = "(see https://shop.example.com/item). Also https://a.co/b, ok?";
        assert_eq!(extract_links(d), vec!["https://shop.example.com/item", "https://a.co/b"]);
    }

    #[test]
    fn ignores_hashtags_timestamps_bare_domains() {
        let d = "#shorts 0:42 intro example.com/nope www.foo.com";
        assert!(extract_links(d).is_empty());
    }

    #[test]
    fn keeps_balanced_parens_in_url() {
        let d = "wiki https://en.wikipedia.org/wiki/X_(disambiguation) end";
        assert_eq!(extract_links(d), vec!["https://en.wikipedia.org/wiki/X_(disambiguation)"]);
    }
}
