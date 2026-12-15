use crate::db::Db;
use crate::models::{
    BulkEnqueueItem, BulkEnqueueResult, BulkSkip, QueueItem, QueueStats, UploadProgress,
};
use rusqlite::params;
use tauri::{Emitter, State};

fn queue_row(conn: &rusqlite::Connection, id: i64) -> Result<QueueItem, String> {
    conn.query_row(
        "SELECT q.id, q.draft_id, d.title, q.scheduled_at, q.status, q.attempts,
                q.yt_video_id, q.error, q.created_at, q.note,
                q.comment_id, q.comment_status, q.comment_error
         FROM upload_queue q JOIN drafts d ON d.id=q.draft_id WHERE q.id=?1",
        [id],
        |r| {
            Ok(QueueItem {
                id: r.get(0)?,
                draft_id: r.get(1)?,
                video_title: r.get(2)?,
                scheduled_at: r.get(3)?,
                status: r.get(4)?,
                attempts: r.get(5)?,
                yt_video_id: r.get(6)?,
                error: r.get(7)?,
                created_at: r.get(8)?,
                note: r.get(9)?,
                comment_id: r.get(10)?,
                comment_status: r.get(11)?,
                comment_error: r.get(12)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_queue(db: State<'_, Db>) -> Result<Vec<QueueItem>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let mut stmt = conn
        .prepare(
            "SELECT id FROM upload_queue
             ORDER BY datetime(COALESCE(scheduled_at, '1970-01-01 00:00:00')), sort_order, id",
        )
        .map_err(|e| e.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    ids.iter().map(|id| queue_row(&conn, *id)).collect()
}

fn enqueue(db: &Db, draft_id: i64, scheduled_at: Option<String>) -> Result<QueueItem, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    enqueue_conn(&conn, draft_id, scheduled_at)
}

fn enqueue_conn(
    conn: &rusqlite::Connection,
    draft_id: i64,
    scheduled_at: Option<String>,
) -> Result<QueueItem, String> {
    // A draft must have a downloaded file before it can upload.
    let (local, draft_order): (Option<String>, i64) = conn
        .query_row(
            "SELECT COALESCE(d.edited_path, v.local_path), d.sort_order
             FROM drafts d JOIN videos v ON v.id=d.video_id WHERE d.id=?1",
            [draft_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    if local.is_none() {
        return Err("download the video before queueing it".into());
    }
    // One live queue entry per draft: a double-click (or Post now +
    // Schedule) must never upload the same video twice.
    let live: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM upload_queue
             WHERE draft_id=?1 AND status IN ('queued','uploading')",
            [draft_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if live > 0 {
        return Err("this draft is already in the upload queue".into());
    }
    conn.execute(
        "INSERT INTO upload_queue(draft_id, scheduled_at, sort_order) VALUES(?1,?2,?3)",
        params![draft_id, scheduled_at, draft_order],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    conn.execute(
        "UPDATE videos SET state='queued' WHERE id=(SELECT video_id FROM drafts WHERE id=?1)",
        [draft_id],
    )
    .map_err(|e| e.to_string())?;
    queue_row(conn, id)
}

#[tauri::command]
pub fn enqueue_draft(
    db: State<'_, Db>,
    draft_id: i64,
    scheduled_at: Option<String>,
) -> Result<QueueItem, String> {
    enqueue(&db, draft_id, scheduled_at)
}

/// Post now = queue with no schedule; the worker picks it up immediately.
#[tauri::command]
pub fn post_now(db: State<'_, Db>, draft_id: i64) -> Result<QueueItem, String> {
    enqueue(&db, draft_id, None)
}

/// Bulk post / bulk schedule: enqueue many drafts in ONE transaction, in
/// the order given (rail order from the UI). Drafts that are already
/// queued/uploading or have no downloaded file are skipped and reported,
/// never double-queued — the duplicate guard is the same as single enqueue.
#[tauri::command]
pub fn bulk_enqueue_drafts(
    db: State<'_, Db>,
    items: Vec<BulkEnqueueItem>,
) -> Result<BulkEnqueueResult, String> {
    let mut conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let mut queued = Vec::new();
    let mut skipped = Vec::new();
    for item in &items {
        match enqueue_conn(&tx, item.draft_id, item.scheduled_at.clone()) {
            Ok(q) => queued.push(q),
            Err(reason) => {
                let title: String = tx
                    .query_row("SELECT title FROM drafts WHERE id=?1", [item.draft_id], |r| r.get(0))
                    .unwrap_or_else(|_| "(deleted draft)".into());
                skipped.push(BulkSkip { draft_id: item.draft_id, title, reason });
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(BulkEnqueueResult { queued, skipped })
}

#[tauri::command]
pub fn queue_stats(db: State<'_, Db>) -> Result<QueueStats, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let uploads_per_day = crate::db::get_setting(&conn, "uploads_per_day")
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let count = |sql: &str| -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0)
    };
    Ok(QueueStats {
        uploads_per_day,
        done_today: count(
            "SELECT COUNT(*) FROM upload_queue
             WHERE status='done' AND date(completed_at,'localtime')=date('now','localtime')",
        ),
        due_queued: count(
            "SELECT COUNT(*) FROM upload_queue WHERE status='queued'",
        ),
        scheduled_queued: count(
            "SELECT COUNT(*) FROM upload_queue
             WHERE status='queued' AND scheduled_at IS NOT NULL
               AND datetime(scheduled_at) > datetime('now')",
        ),
        scheduled_on_youtube: count(
            "SELECT COUNT(*) FROM upload_queue
             WHERE status='done' AND scheduled_at IS NOT NULL
               AND datetime(scheduled_at) > datetime('now')",
        ),
    })
}

/// Remove every not-yet-started queue item (bulk-scheduled cleanup).
/// Uploading/done/failed rows are untouched.
#[tauri::command]
pub fn clear_queued(db: State<'_, Db>) -> Result<i64, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let n = conn
        .execute("DELETE FROM upload_queue WHERE status='queued'", [])
        .map_err(|e| e.to_string())?;
    Ok(n as i64)
}

#[tauri::command]
pub fn reorder_queue(db: State<'_, Db>, ids: Vec<i64>) -> Result<(), String> {
    let mut conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::db::set_order(&mut conn, "upload_queue", &ids)
}

#[tauri::command]
pub fn remove_queue_item(db: State<'_, Db>, queue_id: i64) -> Result<(), String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    // Deleting the row mid-upload would not stop the upload; it would
    // only orphan its record. Refuse until it finishes or fails.
    let changed = conn
        .execute(
            "DELETE FROM upload_queue WHERE id=?1 AND status != 'uploading'",
            [queue_id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("this upload is in progress and cannot be removed".into());
    }
    Ok(())
}

/// Retry a failed upload in place, keeping its resumable session URL so
/// the retry resumes from the bytes YouTube already has, and keeping its
/// scheduled publish time (if it has passed by upload time, the worker
/// posts immediately and notes it).
#[tauri::command]
pub fn retry_queue_item(db: State<'_, Db>, queue_id: i64) -> Result<QueueItem, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let changed = conn
        .execute(
            "UPDATE upload_queue SET status='queued', error=NULL, note=NULL, completed_at=NULL
             WHERE id=?1 AND status='failed'",
            [queue_id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("only a failed upload can be retried".into());
    }
    queue_row(&conn, queue_id)
}

/// Render the auto-comment text for one upload. Returns None when
/// there is nothing worth posting (no links and no per-draft text).
/// `{links}` and `{title}` placeholders are substituted; a template
/// without `{links}` gets the links appended so they are never lost.
pub fn render_comment(template: &str, override_text: Option<&str>, title: &str, links: &[String]) -> Option<String> {
    let over = override_text.map(str::trim).filter(|s| !s.is_empty());
    if links.is_empty() && over.is_none() {
        return None;
    }
    let base = over.unwrap_or(template).trim();
    if base.is_empty() {
        return None;
    }
    let mut text = base
        .replace("{links}", &links.join("\n"))
        .replace("{title}", title);
    if !links.is_empty() && !base.contains("{links}") {
        text.push_str("\n");
        text.push_str(&links.join("\n"));
    }
    let text = text.trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// Map a commentThreads.insert failure to a human message. The
/// common one: tokens connected before auto-comments existed lack
/// the youtube.force-ssl scope.
pub fn comment_error_message(status: u16, body: &str) -> String {
    let lower = body.to_lowercase();
    if lower.contains("insufficient") {
        return "Reconnect destination to enable auto-comments (the current connection lacks comment permission)".into();
    }
    if lower.contains("commentsdisabled") || lower.contains("comments are disabled") {
        return "Comments are disabled on this video".into();
    }
    if lower.contains("quota") {
        return "YouTube API quota exhausted for today — retry the comment tomorrow".into();
    }
    format!("comment failed ({status}): {}", body.chars().take(300).collect::<String>())
}

/// Post the auto-comment for a finished upload. Non-fatal by design:
/// outcome is recorded on the queue row, never fails the upload.
/// Pinning is NOT available in the YouTube API — the UI tells the
/// user to pin it in Studio. Scheduled (publishAt) videos get the
/// comment while private; it becomes visible when they publish.
async fn post_auto_comment(db: &Db, queue_id: i64, yt_video_id: &str) {
    let prepared: Option<String> = {
        let conn = match db.0.lock() { Ok(c) => c, Err(_) => return };
        let enabled = crate::db::get_setting(&conn, "auto_comment_enabled")
            .map(|v| v != "0")
            .unwrap_or(true);
        if !enabled {
            return;
        }
        let template = crate::db::get_setting(&conn, "auto_comment_template")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "\u{1F6D2} Product link:\n{links}".into());
        let row = conn.query_row(
            "SELECT d.title, d.links_json, d.comment_text
             FROM upload_queue q JOIN drafts d ON d.id=q.draft_id WHERE q.id=?1",
            [queue_id],
            |r| {
                let links_json: String = r.get(1)?;
                Ok((
                    r.get::<_, String>(0)?,
                    serde_json::from_str::<Vec<String>>(&links_json).unwrap_or_default(),
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        );
        match row {
            Ok((title, links, over)) => render_comment(&template, over.as_deref(), &title, &links),
            Err(_) => None,
        }
    };
    let Some(text) = prepared else { return };

    let result: Result<String, String> = async {
        let access = crate::commands::auth::access_token(db).await?;
        let resp = reqwest::Client::new()
            .post("https://www.googleapis.com/youtube/v3/commentThreads?part=snippet")
            .bearer_auth(&access)
            .json(&serde_json::json!({
                "snippet": {
                    "videoId": yt_video_id,
                    "topLevelComment": { "snippet": { "textOriginal": text } }
                }
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        if status >= 300 {
            return Err(comment_error_message(status, &body.to_string()));
        }
        body["id"].as_str().map(|s| s.to_string())
            .ok_or_else(|| "comment posted but YouTube returned no comment id".into())
    }
    .await;

    if let Ok(conn) = db.0.lock() {
        match result {
            Ok(comment_id) => {
                let _ = conn.execute(
                    "UPDATE upload_queue SET comment_id=?1, comment_status='posted', comment_error=NULL WHERE id=?2",
                    params![comment_id, queue_id],
                );
            }
            Err(e) => {
                let _ = conn.execute(
                    "UPDATE upload_queue SET comment_status='failed', comment_error=?1 WHERE id=?2",
                    params![e, queue_id],
                );
            }
        }
    }
}

/// Retry a failed (or never-attempted) auto-comment for an uploaded
/// queue item. Refuses when one already posted — no duplicates.
#[tauri::command]
pub async fn retry_queue_comment(db: State<'_, Db>, queue_id: i64) -> Result<QueueItem, String> {
    let yt_video_id: String = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let (yt, status, comment_status): (Option<String>, String, Option<String>) = conn
            .query_row(
                "SELECT yt_video_id, status, comment_status FROM upload_queue WHERE id=?1",
                [queue_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|e| e.to_string())?;
        if comment_status.as_deref() == Some("posted") {
            return Err("comment already posted — pin it in YouTube Studio".into());
        }
        match (status.as_str(), yt) {
            ("done", Some(id)) => id,
            _ => return Err("video is not uploaded yet".into()),
        }
    };
    post_auto_comment(&db, queue_id, &yt_video_id).await;
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    queue_row(&conn, queue_id)
}

/// Background worker: every 30s, upload queued items while respecting
/// the per-day pacing cap. Scheduling is YouTube-native: a scheduled
/// item uploads immediately as private with publishAt set, and YouTube
/// publishes it at that time — the app only needs to be open for the
/// upload itself, not at publish time.
pub fn start_worker(app: tauri::AppHandle) {
    use tauri::Manager;
    tauri::async_runtime::spawn(async move {
        // An upload interrupted by app close/crash stays 'uploading' forever
        // unless requeued; its resumable session URL is persisted, so the
        // retry resumes instead of restarting.
        {
            let db = app.state::<Db>();
            if let Ok(conn) = db.0.lock() {
                let _ = conn.execute(
                    "UPDATE upload_queue SET status='queued' WHERE status='uploading'",
                    [],
                );
            };
        }
        loop {
            let db = app.state::<Db>();
            let _ = run_due(&app, &db).await;
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
    });
}

async fn run_due(app: &tauri::AppHandle, db: &Db) -> Result<(), String> {
    let (cap, done_today, due_id): (i64, i64, Option<i64>) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let cap = crate::db::get_setting(&conn, "uploads_per_day")
            .and_then(|v| v.parse().ok())
            .unwrap_or(20);
        let done_today: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM upload_queue
                 WHERE status='done'
                   AND date(completed_at,'localtime')=date('now','localtime')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        // Every queued item is due to UPLOAD now (scheduled ones go up
        // private with publishAt). Post-now first, then earliest publish
        // time, then manual order — so when the daily cap rolls items to
        // tomorrow, the soonest-publishing ones are already on YouTube.
        let due_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM upload_queue
                 WHERE status='queued'
                 ORDER BY datetime(COALESCE(scheduled_at, '1970-01-01 00:00:00')),
                          sort_order, id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok();
        (cap, done_today, due_id)
    };
    if done_today >= cap {
        return Ok(());
    }
    let Some(queue_id) = due_id else { return Ok(()) };

    let mut job = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.execute(
            "UPDATE upload_queue SET status='uploading', attempts=attempts+1 WHERE id=?1",
            [queue_id],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT q.draft_id, d.title, d.description, d.tags_json, d.links_json,
                    d.privacy, d.category_id, d.made_for_kids, d.thumb_path,
                    COALESCE(d.edited_path, v.local_path), q.resumable_session_url,
                    CASE WHEN q.scheduled_at IS NOT NULL
                              AND datetime(q.scheduled_at) > datetime('now')
                         THEN strftime('%Y-%m-%dT%H:%M:%SZ', q.scheduled_at) END,
                    CASE WHEN q.scheduled_at IS NOT NULL
                              AND datetime(q.scheduled_at) <= datetime('now')
                         THEN 1 ELSE 0 END
             FROM upload_queue q
             JOIN drafts d ON d.id=q.draft_id
             JOIN videos v ON v.id=d.video_id
             WHERE q.id=?1",
            [queue_id],
            |r| {
                let tags_json: String = r.get(3)?;
                let links_json: String = r.get(4)?;
                let links: Vec<String> = serde_json::from_str(&links_json).unwrap_or_default();
                let mut description: String = r.get(2)?;
                // Extracted links stay in the description too; only
                // append ones not already present (no duplicates).
                let extra: Vec<&String> =
                    links.iter().filter(|l| !description.contains(l.as_str())).collect();
                if !extra.is_empty() {
                    description.push_str("\n\n");
                    description.push_str(
                        &extra.iter().map(|l| l.as_str()).collect::<Vec<_>>().join("\n"),
                    );
                }
                Ok(crate::commands::upload::UploadJob {
                    queue_id,
                    draft_id: r.get(0)?,
                    title: r.get(1)?,
                    description,
                    tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                    privacy: r.get(5)?,
                    category_id: r.get(6)?,
                    made_for_kids: r.get::<_, i64>(7)? != 0,
                    thumb_path: r.get(8)?,
                    local_path: r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                    session_url: r.get(10)?,
                    publish_at: r.get(11)?,
                    publish_time_passed: r.get::<_, i64>(12)? != 0,
                })
            },
        )
        .map_err(|e| e.to_string())?
    };

    // Shorts guard: a landscape or >3min file uploads as a regular
    // video, not a Short. Auto-normalize to 9:16 (<=3:00) before
    // posting so bulk flow never stalls; failure fails the item
    // loudly instead of posting the wrong format.
    let mut shorts_note: Option<String> = None;
    match crate::commands::video_edit::ensure_shorts_format(app, db, job.draft_id).await {
        Ok(Some(note)) => {
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            if let Ok(path) = conn.query_row(
                "SELECT edited_path FROM drafts WHERE id=?1",
                [job.draft_id],
                |r| r.get::<_, Option<String>>(0),
            ) {
                if let Some(path) = path {
                    job.local_path = path;
                }
            }
            // File changed: any resumable session points at old bytes.
            job.session_url = None;
            let _ = conn.execute(
                "UPDATE upload_queue SET resumable_session_url=NULL, note=?1 WHERE id=?2",
                params![note, queue_id],
            );
            shorts_note = Some(note);
        }
        Ok(None) => {}
        Err(e) => {
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            let _ = conn.execute(
                "UPDATE upload_queue SET status='failed', error=?1 WHERE id=?2",
                params![e, queue_id],
            );
            return Ok(());
        }
    }

    match crate::commands::upload::upload_draft(app, db, &job).await {
        Ok(yt_id) => {
            {
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            let note = match (shorts_note, job.publish_time_passed) {
                (Some(n), true) => Some(format!(
                    "{n}; publish time passed before upload — posted immediately"
                )),
                (Some(n), false) => Some(n),
                (None, true) => {
                    Some("Publish time passed before upload — posted immediately".into())
                }
                (None, false) => None,
            };
            let _ = conn.execute(
                "UPDATE upload_queue SET status='done', yt_video_id=?1, error=NULL, note=?2, completed_at=datetime('now') WHERE id=?3",
                params![yt_id, note, queue_id],
            );
            let _ = conn.execute(
                "UPDATE videos SET state='uploaded'
                 WHERE id=(SELECT video_id FROM drafts WHERE id=?1)",
                [job.draft_id],
            );
            } // conn dropped before await (MutexGuard is not Send)
            // Product-links comment (non-fatal; recorded on the row).
            post_auto_comment(db, queue_id, &yt_id).await;
        }
        Err(e) => {
            // Byte counts unknown here (upload_draft owns them); zeros tell
            // the UI to keep its last-known progress and just flip status.
            let _ = app.emit(
                "upload-progress",
                UploadProgress {
                    queue_id,
                    draft_id: job.draft_id,
                    title: job.title.clone(),
                    sent_bytes: 0,
                    total_bytes: 0,
                    percent: 0.0,
                    speed_bps: 0.0,
                    eta_seconds: None,
                    status: "failed".into(),
                    scheduled: job.publish_at.is_some(),
                    error: Some(e.clone()),
                },
            );
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            let _ = conn.execute(
                "UPDATE upload_queue SET status='failed', error=?1 WHERE id=?2",
                params![e, queue_id],
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod comment_tests {
    use super::{comment_error_message, render_comment};

    #[test]
    fn renders_links_into_template() {
        let links = vec!["https://amzn.to/a".into(), "https://amzn.to/b".into()];
        assert_eq!(
            render_comment("🛒 Product link:\n{links}", None, "Gel review", &links).as_deref(),
            Some("🛒 Product link:\nhttps://amzn.to/a\nhttps://amzn.to/b"),
        );
    }

    #[test]
    fn appends_links_when_template_has_no_placeholder() {
        let links = vec!["https://amzn.to/a".into()];
        assert_eq!(
            render_comment("Buy it here 👇", None, "T", &links).as_deref(),
            Some("Buy it here 👇\nhttps://amzn.to/a"),
        );
    }

    #[test]
    fn override_wins_and_works_without_links() {
        assert_eq!(
            render_comment("tpl {links}", Some("My custom comment"), "T", &[]).as_deref(),
            Some("My custom comment"),
        );
        assert_eq!(
            render_comment("tpl {links}", Some("  "), "T", &[]),
            None,
        );
    }

    #[test]
    fn nothing_to_post_without_links_or_override() {
        assert_eq!(render_comment("🛒 {links}", None, "T", &[]), None);
    }

    #[test]
    fn title_placeholder_and_scope_error() {
        let links = vec!["https://x.co/1".into()];
        assert_eq!(
            render_comment("{title}: {links}", None, "Gel", &links).as_deref(),
            Some("Gel: https://x.co/1"),
        );
        let msg = comment_error_message(403, "{\"error\":{\"errors\":[{\"reason\":\"insufficientPermissions\"}]}}");
        assert!(msg.contains("Reconnect destination"), "{msg}");
    }
}
