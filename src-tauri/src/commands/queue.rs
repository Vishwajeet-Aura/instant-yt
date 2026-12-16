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
                q.comment_id, q.comment_status, q.comment_error,
                q.destination_id, q.dest_title, q.dest_avatar_url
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
                destination_id: r.get(13)?,
                destination_title: r.get(14)?,
                destination_avatar_url: r.get(15)?,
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

/// Resolve which destinations an enqueue targets: explicit selection,
/// else the draft's own selection, else the default destination.
/// Ids of removed destinations are dropped; error when nothing remains
/// (no channel connected / selection pointed at removed channels).
fn resolve_destinations(
    conn: &rusqlite::Connection,
    draft_id: i64,
    requested: &[i64],
) -> Result<Vec<crate::models::Destination>, String> {
    let mut ids: Vec<i64> = requested.to_vec();
    if ids.is_empty() {
        let json: Option<String> = conn
            .query_row(
                "SELECT destination_ids_json FROM drafts WHERE id=?1",
                [draft_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        ids = json
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
    }
    let mut dests: Vec<crate::models::Destination> = Vec::new();
    for id in ids {
        if let Some(d) = crate::commands::auth::destination_by_id(conn, id) {
            if !dests.iter().any(|x| x.id == d.id) {
                dests.push(d);
            }
        }
    }
    if dests.is_empty() {
        if let Some(d) = crate::commands::auth::default_destination(conn) {
            dests.push(d);
        }
    }
    if dests.is_empty() {
        return Err("no destination channel connected — connect one in Destination first".into());
    }
    Ok(dests)
}

fn enqueue(
    db: &Db,
    draft_id: i64,
    scheduled_at: Option<String>,
    destination_ids: &[i64],
) -> Result<Vec<QueueItem>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    enqueue_conn(&conn, draft_id, scheduled_at, destination_ids)
}

/// Fan out: one queue row per destination, same draft details/edit.
/// Each row uploads independently (own token, session, comment,
/// publishAt verify). Destinations where this draft is already live
/// in the queue are skipped; error only when nothing could queue.
fn enqueue_conn(
    conn: &rusqlite::Connection,
    draft_id: i64,
    scheduled_at: Option<String>,
    destination_ids: &[i64],
) -> Result<Vec<QueueItem>, String> {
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
    let dests = resolve_destinations(conn, draft_id, destination_ids)?;
    // Failed rows for this draft may hold resumable sessions whose
    // baked-in metadata no longer matches this enqueue — never let a
    // later retry reuse them.
    let _ = conn.execute(
        "UPDATE upload_queue SET resumable_session_url=NULL, session_publish_at=NULL
         WHERE draft_id=?1 AND status='failed'",
        [draft_id],
    );
    let mut queued = Vec::new();
    let mut already: Vec<String> = Vec::new();
    for dest in &dests {
        // One live queue entry per (draft, destination): a double-click
        // must never upload the same video twice to the same channel,
        // while other channels still get their copy.
        let live: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM upload_queue
                 WHERE draft_id=?1 AND destination_id=?2
                   AND status IN ('queued','uploading')",
                params![draft_id, dest.id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if live > 0 {
            already.push(dest.title.clone());
            continue;
        }
        conn.execute(
            "INSERT INTO upload_queue(draft_id, scheduled_at, sort_order,
                                      destination_id, dest_title, dest_avatar_url)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![draft_id, scheduled_at, draft_order, dest.id, dest.title, dest.avatar_url],
        )
        .map_err(|e| e.to_string())?;
        queued.push(queue_row(conn, conn.last_insert_rowid())?);
    }
    if queued.is_empty() {
        return Err(format!(
            "this draft is already in the upload queue for {}",
            already.join(", ")
        ));
    }
    conn.execute(
        "UPDATE videos SET state='queued' WHERE id=(SELECT video_id FROM drafts WHERE id=?1)",
        [draft_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(queued)
}

#[tauri::command]
pub fn enqueue_draft(
    db: State<'_, Db>,
    draft_id: i64,
    scheduled_at: Option<String>,
    destination_ids: Vec<i64>,
) -> Result<Vec<QueueItem>, String> {
    enqueue(&db, draft_id, scheduled_at, &destination_ids)
}

/// Post now = queue with no schedule; the worker picks it up immediately.
#[tauri::command]
pub fn post_now(
    db: State<'_, Db>,
    draft_id: i64,
    destination_ids: Vec<i64>,
) -> Result<Vec<QueueItem>, String> {
    enqueue(&db, draft_id, None, &destination_ids)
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
        match enqueue_conn(&tx, item.draft_id, item.scheduled_at.clone(), &item.destination_ids) {
            Ok(rows) => queued.extend(rows),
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

/// Retry a failed upload in place. Post-now rows keep their resumable
/// session URL so the retry resumes from the bytes YouTube already
/// has. Scheduled rows start a FRESH session: the old session's
/// baked-in publishAt may be stale/past, and completing it could
/// publish immediately. If the scheduled time has passed, the worker
/// fails the item loudly instead of posting public.
#[tauri::command]
pub fn retry_queue_item(db: State<'_, Db>, queue_id: i64) -> Result<QueueItem, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let changed = conn
        .execute(
            "UPDATE upload_queue SET status='queued', error=NULL, note=NULL, completed_at=NULL,
                    resumable_session_url=CASE WHEN scheduled_at IS NOT NULL THEN NULL ELSE resumable_session_url END,
                    session_publish_at=CASE WHEN scheduled_at IS NOT NULL THEN NULL ELSE session_publish_at END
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
        return "Reconnect this destination channel to enable auto-comments (its connection lacks comment permission)".into();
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
    let prepared: Option<(String, Option<i64>)> = {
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
            "SELECT d.title, d.links_json, d.comment_text, q.destination_id
             FROM upload_queue q JOIN drafts d ON d.id=q.draft_id WHERE q.id=?1",
            [queue_id],
            |r| {
                let links_json: String = r.get(1)?;
                Ok((
                    r.get::<_, String>(0)?,
                    serde_json::from_str::<Vec<String>>(&links_json).unwrap_or_default(),
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            },
        );
        match row {
            Ok((title, links, over, dest_id)) => {
                render_comment(&template, over.as_deref(), &title, &links)
                    .map(|text| (text, dest_id))
            }
            Err(_) => None,
        }
    };
    let Some((text, destination_id)) = prepared else { return };

    let result: Result<String, String> = async {
        // Comment as the channel the video was posted to.
        let access = crate::commands::auth::access_token_for(db, destination_id).await?;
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


/// Does a videos.list status object show the schedule we sent?
/// Private + publishAt within a minute of the target.
pub fn status_matches_schedule(privacy: Option<&str>, publish_at: Option<&str>, want_epoch: i64) -> bool {
    if privacy != Some("private") {
        return false;
    }
    match publish_at.and_then(crate::commands::upload::parse_rfc3339_epoch) {
        Some(got) => (got - want_epoch).abs() <= 60,
        None => false,
    }
}

/// After a scheduled upload, read the video's status back from
/// YouTube. If it is not private with the publishAt we sent, fix it
/// with videos.update (private + publishAt) and re-check. Returns
/// the queue-row note; every outcome is logged to uploads.log.
/// Never fails the upload — the video exists either way, and a
/// retry would duplicate it — but a failed fix is loud in the note.
async fn verify_scheduled(
    app: &tauri::AppHandle,
    db: &Db,
    queue_id: i64,
    destination_id: Option<i64>,
    yt_video_id: &str,
    publish_at: &str,
    made_for_kids: bool,
) -> String {
    use crate::commands::upload::{log_upload, now_epoch, parse_rfc3339_epoch};
    let want_epoch = parse_rfc3339_epoch(publish_at).unwrap_or(0);
    // Publish time arrived while uploading: public is correct now.
    if want_epoch > 0 && now_epoch() >= want_epoch {
        let note = format!("Scheduled publishAt={publish_at} reached during upload — public now as scheduled");
        log_upload(app, &format!("queue={queue_id} verify {note}"));
        return note;
    }
    let fetch_status = |access: String| {
        let id = yt_video_id.to_string();
        async move {
            let resp = reqwest::Client::new()
                .get(format!("https://www.googleapis.com/youtube/v3/videos?part=status&id={id}"))
                .bearer_auth(&access)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let code = resp.status().as_u16();
            let body: serde_json::Value = resp.json().await.unwrap_or_default();
            if code >= 300 {
                return Err(format!("videos.list {code}: {}", body.to_string().chars().take(300).collect::<String>()));
            }
            let st = &body["items"][0]["status"];
            Ok::<(Option<String>, Option<String>), String>((
                st["privacyStatus"].as_str().map(|v| v.to_string()),
                st["publishAt"].as_str().map(|v| v.to_string()),
            ))
        }
    };
    let access = match crate::commands::auth::access_token_for(db, destination_id).await {
        Ok(t) => t,
        Err(e) => {
            let note = format!("Uploaded with publishAt={publish_at} but verification could not run ({e}) — check it in YouTube Studio");
            log_upload(app, &format!("queue={queue_id} verify FAIL {note}"));
            return note;
        }
    };
    match fetch_status(access.clone()).await {
        Ok((privacy, got_publish_at))
            if status_matches_schedule(privacy.as_deref(), got_publish_at.as_deref(), want_epoch) =>
        {
            let note = format!("Scheduled on YouTube: publishAt={publish_at} (verified private)");
            log_upload(app, &format!("queue={queue_id} verify OK {note}"));
            note
        }
        Ok((privacy, got_publish_at)) => {
            log_upload(app, &format!(
                "queue={queue_id} verify MISMATCH want publishAt={publish_at} got privacy={privacy:?} publishAt={got_publish_at:?} — fixing via videos.update"
            ));
            let fix = reqwest::Client::new()
                .put("https://www.googleapis.com/youtube/v3/videos?part=status")
                .bearer_auth(&access)
                .json(&serde_json::json!({
                    "id": yt_video_id,
                    "status": {
                        "privacyStatus": "private",
                        "publishAt": publish_at,
                        "selfDeclaredMadeForKids": made_for_kids,
                    }
                }))
                .send()
                .await;
            let fix_result: Result<(), String> = match fix {
                Ok(resp) if resp.status().is_success() => Ok(()),
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("videos.update {code}: {}", body.chars().take(300).collect::<String>()))
                }
                Err(e) => Err(e.to_string()),
            };
            match fix_result {
                Ok(()) => {
                    // Re-check so the note states verified fact.
                    match fetch_status(access).await {
                        Ok((p2, pa2)) if status_matches_schedule(p2.as_deref(), pa2.as_deref(), want_epoch) => {
                            let note = format!(
                                "⚠ YouTube had it {} without the schedule — fixed to private, publishAt={publish_at} (verified)",
                                privacy.as_deref().unwrap_or("unknown")
                            );
                            log_upload(app, &format!("queue={queue_id} verify FIXED {note}"));
                            note
                        }
                        other => {
                            let note = format!(
                                "⚠ YouTube had it {} without the schedule; fix sent (private, publishAt={publish_at}) but re-check shows {other:?} — confirm in YouTube Studio",
                                privacy.as_deref().unwrap_or("unknown")
                            );
                            log_upload(app, &format!("queue={queue_id} verify FIX-UNCONFIRMED {note}"));
                            note
                        }
                    }
                }
                Err(e) => {
                    let note = format!(
                        "⚠⚠ SCHEDULE NOT APPLIED: video is {} on YouTube and the fix failed ({e}) — set it private/scheduled in YouTube Studio NOW (wanted publishAt={publish_at})",
                        privacy.as_deref().unwrap_or("unknown")
                    );
                    log_upload(app, &format!("queue={queue_id} verify FIX-FAILED {note}"));
                    note
                }
            }
        }
        Err(e) => {
            let note = format!("Uploaded with publishAt={publish_at} but verification failed ({e}) — check it in YouTube Studio");
            log_upload(app, &format!("queue={queue_id} verify ERROR {note}"));
            note
        }
    }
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

    let publish_in_secs: Option<i64> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT CASE WHEN scheduled_at IS NOT NULL
                         THEN CAST(strftime('%s', scheduled_at) AS INTEGER)
                              - CAST(strftime('%s', 'now') AS INTEGER) END
             FROM upload_queue WHERE id=?1",
            [queue_id],
            |r| r.get(0),
        )
        .unwrap_or(None)
    };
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
                    q.scheduled_at,
                    CASE WHEN q.scheduled_at IS NOT NULL
                         THEN CAST(strftime('%s', q.scheduled_at) AS INTEGER)
                              - CAST(strftime('%s', 'now') AS INTEGER) END,
                    q.session_publish_at, q.destination_id, q.dest_title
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
                    scheduled_at: r.get(12)?,
                    session_publish_at: r.get(14)?,
                    destination_id: r.get(15)?,
                    destination_title: r.get(16)?,
                })
            },
        )
        .map_err(|e| e.to_string())?
    };


    // --- Schedule hardening -------------------------------------------
    // A resumable session bakes in the metadata from init time. Reuse
    // it only when the publishAt recorded at init still matches this
    // job's; anything else (edited draft, re-schedule, legacy row)
    // starts a fresh session so stale schedule/privacy can't publish
    // the video immediately.
    if job.session_url.is_some() && job.session_publish_at != job.publish_at {
        crate::commands::upload::log_upload(app, &format!(
            "queue={queue_id} draft={} dropping resumable session: session_publish_at={:?} != publish_at={:?} (scheduled_at={:?})",
            job.draft_id, job.session_publish_at, job.publish_at, job.scheduled_at
        ));
        job.session_url = None;
        job.session_publish_at = None;
        if let Ok(conn) = db.0.lock() {
            let _ = conn.execute(
                "UPDATE upload_queue SET resumable_session_url=NULL, session_publish_at=NULL WHERE id=?1",
                [queue_id],
            );
        }
    }
    crate::commands::upload::log_upload(app, &format!(
        "queue={queue_id} draft={} destination={:?} ({:?}) decision scheduled_at={:?} publish_at={:?} publish_in_secs={publish_in_secs:?} reuse_session={}",
        job.draft_id, job.destination_id, job.destination_title,
        job.scheduled_at, job.publish_at, job.session_url.is_some()
    ));
    // Scheduled item whose publish time is past or <5 min away, with
    // no matching session already registered on YouTube: fail loudly.
    // Posting it now would make it public immediately — the exact bug
    // this guard exists to prevent. (Daily-cap rollover, app closed,
    // long queue backlog all land here instead of going public.)
    if job.scheduled_at.is_some() && job.session_url.is_none() {
        let too_close = match publish_in_secs {
            Some(secs) => secs < crate::commands::upload::MIN_PUBLISH_LEAD_SECS,
            None => true, // unparseable scheduled_at
        };
        if too_close {
            let msg = format!(
                "Scheduled time {} {} — not uploaded, so it cannot go public by accident. Remove it and re-schedule at least 5 minutes ahead, or post now.",
                job.scheduled_at.as_deref().unwrap_or("(unknown)"),
                match publish_in_secs {
                    Some(secs) if secs < 0 => format!("passed {}s ago", -secs),
                    Some(secs) => format!("is only {secs}s away"),
                    None => "could not be parsed".into(),
                }
            );
            crate::commands::upload::log_upload(app, &format!("queue={queue_id} GUARD FAIL {msg}"));
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            let _ = conn.execute(
                "UPDATE upload_queue SET status='failed', error=?1 WHERE id=?2",
                params![msg, queue_id],
            );
            return Ok(());
        }
    }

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
            job.session_publish_at = None;
            let _ = conn.execute(
                "UPDATE upload_queue SET resumable_session_url=NULL, session_publish_at=NULL, note=?1 WHERE id=?2",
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
            // Scheduled uploads are verified against YouTube itself:
            // private + matching publishAt, fixed via videos.update
            // if YouTube has it public/unscheduled.
            let schedule_note = match &job.publish_at {
                Some(publish_at) => {
                    Some(verify_scheduled(app, db, queue_id, job.destination_id, &yt_id, publish_at, job.made_for_kids).await)
                }
                None => None,
            };
            {
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            let note = match (shorts_note, schedule_note) {
                (Some(a), Some(b)) => Some(format!("{a}; {b}")),
                (Some(a), None) => Some(a),
                (None, b) => b,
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
                    destination_id: job.destination_id,
                    destination_title: job.destination_title.clone(),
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
    use super::{comment_error_message, render_comment, status_matches_schedule};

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
    fn schedule_status_matching() {
        let want = crate::commands::upload::parse_rfc3339_epoch("2026-12-15T12:00:00Z").unwrap();
        assert!(status_matches_schedule(Some("private"), Some("2026-12-15T12:00:00Z"), want));
        assert!(status_matches_schedule(Some("private"), Some("2026-12-15T17:30:00+05:30"), want));
        assert!(!status_matches_schedule(Some("public"), Some("2026-12-15T12:00:00Z"), want));
        assert!(!status_matches_schedule(Some("private"), None, want));
        assert!(!status_matches_schedule(Some("private"), Some("2026-12-15T13:00:00Z"), want));
        assert!(!status_matches_schedule(None, None, want));
    }

    #[test]
    fn title_placeholder_and_scope_error() {
        let links = vec!["https://x.co/1".into()];
        assert_eq!(
            render_comment("{title}: {links}", None, "Gel", &links).as_deref(),
            Some("Gel: https://x.co/1"),
        );
        let msg = comment_error_message(403, "{\"error\":{\"errors\":[{\"reason\":\"insufficientPermissions\"}]}}");
        assert!(msg.contains("Reconnect this destination"), "{msg}");
    }
}
