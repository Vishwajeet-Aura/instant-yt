use crate::db::Db;
use crate::models::UploadProgress;
use std::io::SeekFrom;
use std::time::Instant;
use std::io::Write;
use tauri::{Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

#[derive(Clone)]
pub struct UploadJob {
    pub queue_id: i64,
    pub draft_id: i64,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub privacy: String,
    pub category_id: String,
    pub made_for_kids: bool,
    pub thumb_path: Option<String>,
    pub local_path: String,
    pub session_url: Option<String>,
    /// YouTube-native scheduling: upload now as private, YouTube
    /// publishes at this RFC3339 UTC time. Overrides draft privacy
    /// (publishAt requires private, and publishing makes it public).
    pub publish_at: Option<String>,
    /// Raw scheduled_at as stored (UTC ISO), for logging/notes.
    pub scheduled_at: Option<String>,
    /// publishAt recorded when the persisted resumable session was
    /// created. The session is reused only if this still equals
    /// `publish_at`; otherwise its baked-in metadata is stale.
    pub session_publish_at: Option<String>,
    /// Destination channel this row uploads to (own token/session).
    pub destination_id: Option<i64>,
    pub destination_title: Option<String>,
}

/// Minimum lead time for a scheduled publish. YouTube needs the
/// upload finished before publishAt; anything closer risks the video
/// going public immediately instead of scheduling.
pub const MIN_PUBLISH_LEAD_SECS: i64 = 300;

pub fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Parse an RFC3339 timestamp ("2026-12-15T12:00:00Z", fractional
/// seconds and ±HH:MM offsets allowed) to epoch seconds. No chrono
/// dependency for one format we control.
pub fn parse_rfc3339_epoch(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> {
        s.get(from..from + len)?.parse().ok()
    };
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hh, mm, ss) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // Offset: trailing Z, or ±HH:MM after optional fractional seconds.
    let rest = &s[19..];
    let offset_secs: i64 = if rest == "Z" || rest.starts_with(".") && rest.ends_with('Z') {
        0
    } else {
        let sign_at = rest.rfind(['+', '-'])?;
        let sign: i64 = if rest.as_bytes()[sign_at] == b'-' { -1 } else { 1 };
        let off = &rest[sign_at + 1..];
        let (oh, om) = off.split_once(':')?;
        sign * (oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60)
    };
    // days-from-civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss - offset_secs)
}

/// Append one line to <app-data>/uploads.log (schedule decisions,
/// session init/reuse, post-upload verification). Best-effort.
pub fn log_upload(app: &tauri::AppHandle, msg: &str) {
    let Ok(dir) = app.path().app_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("uploads.log");
    if std::fs::metadata(&path).map(|m| m.len() > 2_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("uploads.log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{}] {msg}", now_epoch());
    }
}

// 4 MiB (multiple of 256 KiB): small enough that per-chunk progress
// updates feel live even on Shorts, large enough to stay efficient.
const CHUNK: usize = 4 * 1024 * 1024;

/// Emit one "upload-progress" event (mirrors download-progress).
/// `sent` is bytes YouTube has confirmed; speed/ETA are measured from
/// `started_at`/`start_offset` so a resumed upload doesn't claim the
/// already-sent bytes as instant speed.
#[allow(clippy::too_many_arguments)]
fn emit_progress(
    app: &tauri::AppHandle,
    job: &UploadJob,
    sent: u64,
    total: u64,
    started_at: Instant,
    start_offset: u64,
    status: &str,
    error: Option<String>,
) {
    let elapsed = started_at.elapsed().as_secs_f64();
    let moved = sent.saturating_sub(start_offset) as f64;
    let speed_bps = if elapsed > 0.05 && moved > 0.0 { moved / elapsed } else { 0.0 };
    let eta_seconds = if status == "uploading" && speed_bps > 0.0 && sent < total {
        Some((total - sent) as f64 / speed_bps)
    } else {
        None
    };
    let _ = app.emit(
        "upload-progress",
        UploadProgress {
            queue_id: job.queue_id,
            draft_id: job.draft_id,
            title: job.title.clone(),
            sent_bytes: sent,
            total_bytes: total,
            percent: if total > 0 {
                (sent as f64 / total as f64 * 100.0).min(100.0)
            } else {
                0.0
            },
            speed_bps,
            eta_seconds,
            status: status.into(),
            scheduled: job.publish_at.is_some(),
            destination_id: job.destination_id,
            destination_title: job.destination_title.clone(),
            error,
        },
    );
}

/// Upload MIME type from the file extension (local imports may be
/// mov/mkv/webm, not just the mp4 downloads produce).
fn content_type_for(path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    match ext.as_str() {
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "mpg" | "mpeg" => "video/mpeg",
        _ => "video/mp4",
    }
}

/// Resumable upload: init session (or resume persisted one), chunked PUT,
/// then thumbnails.set. Returns the new YouTube video id.
pub async fn upload_draft(
    app: &tauri::AppHandle,
    db: &Db,
    job: &UploadJob,
) -> Result<String, String> {
    let token = crate::commands::auth::access_token_for(db, job.destination_id).await?;
    let client = reqwest::Client::new();
    let file_len = tokio::fs::metadata(&job.local_path)
        .await
        .map_err(|e| format!("video file missing: {e}"))?
        .len();

    let session_url = match &job.session_url {
        Some(u) => {
            log_upload(app, &format!(
                "queue={} draft={} reusing resumable session scheduled_at={:?} publish_at={:?} session_publish_at={:?}",
                job.queue_id, job.draft_id, job.scheduled_at, job.publish_at, job.session_publish_at
            ));
            u.clone()
        }
        None => {
            // Hard guard at init: a publishAt that is past or too close
            // must never be sent — YouTube would publish immediately
            // (or reject) instead of scheduling. Fail loudly instead.
            if let Some(publish_at) = &job.publish_at {
                let lead = parse_rfc3339_epoch(publish_at).map(|t| t - now_epoch());
                match lead {
                    Some(secs) if secs >= MIN_PUBLISH_LEAD_SECS => {}
                    other => {
                        let msg = format!(
                            "scheduled publish time {publish_at} is {} — not uploaded, so it cannot go public by accident. Pick a new time at least 5 minutes ahead and re-schedule, or post now.",
                            match other {
                                Some(secs) if secs < 0 => format!("{}s in the past", -secs),
                                Some(secs) => format!("only {secs}s away"),
                                None => "unparseable".into(),
                            }
                        );
                        log_upload(app, &format!("queue={} draft={} GUARD FAIL {msg}", job.queue_id, job.draft_id));
                        return Err(msg);
                    }
                }
            }
            let status = match &job.publish_at {
                Some(publish_at) => serde_json::json!({
                    "privacyStatus": "private",
                    "publishAt": publish_at,
                    "selfDeclaredMadeForKids": job.made_for_kids,
                }),
                None => serde_json::json!({
                    "privacyStatus": job.privacy,
                    "selfDeclaredMadeForKids": job.made_for_kids,
                }),
            };
            let body = serde_json::json!({
                "snippet": {
                    "title": job.title,
                    "description": job.description,
                    "tags": job.tags,
                    "categoryId": job.category_id,
                },
                "status": status
            });
            let resp = client
                .post("https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status")
                .bearer_auth(&token)
                .header("X-Upload-Content-Length", file_len.to_string())
                .header("X-Upload-Content-Type", content_type_for(&job.local_path))
                .json(&body)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("upload init failed: {}", resp.text().await.unwrap_or_default()));
            }
            let url = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or("upload init returned no session URL")?
                .to_string();
            log_upload(app, &format!(
                "queue={} draft={} destination={:?} ({:?}) session init scheduled_at={:?} publish_at={:?} privacy={}",
                job.queue_id, job.draft_id, job.destination_id, job.destination_title,
                job.scheduled_at, job.publish_at,
                if job.publish_at.is_some() { "private" } else { &job.privacy }
            ));
            // Persist so a crash/restart resumes instead of restarting,
            // together with the publishAt baked into this session.
            if let Ok(conn) = db.0.lock() {
                let _ = conn.execute(
                    "UPDATE upload_queue SET resumable_session_url=?1, session_publish_at=?2 WHERE id=?3",
                    rusqlite::params![url, job.publish_at, job.queue_id],
                );
            }
            url
        }
    };

    // Ask the session how many bytes it already has (resume support).
    let mut offset: u64 = 0;
    let mut video_id: Option<String> = None;
    if job.session_url.is_some() {
        let resp = client
            .put(&session_url)
            .header("Content-Range", format!("bytes */{file_len}"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        match resp.status().as_u16() {
            // Upload already completed before the interruption.
            200 | 201 => {
                let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
                video_id = v["id"].as_str().map(|s| s.to_string());
            }
            // Session expired: clear the persisted URL and start a fresh
            // session instead of failing on the dead URL forever.
            404 | 410 => {
                if let Ok(conn) = db.0.lock() {
                    let _ = conn.execute(
                        "UPDATE upload_queue SET resumable_session_url=NULL, session_publish_at=NULL WHERE id=?1",
                        rusqlite::params![job.queue_id],
                    );
                }
                let mut retry = job.clone();
                retry.session_url = None;
                retry.session_publish_at = None;
                return Box::pin(upload_draft(app, db, &retry)).await;
            }
            _ => {
                if let Some(range) = resp.headers().get("range").and_then(|v| v.to_str().ok()) {
                    if let Some(end) =
                        range.rsplit('-').next().and_then(|s| s.parse::<u64>().ok())
                    {
                        offset = end + 1;
                    }
                }
            }
        }
    }

    let mut file = tokio::fs::File::open(&job.local_path)
        .await
        .map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(offset)).await.map_err(|e| e.to_string())?;

    // Progress clock starts once the resume offset is known, so speed
    // reflects this session's throughput only.
    let started_at = Instant::now();
    let start_offset = offset;
    if video_id.is_none() {
        emit_progress(app, job, offset, file_len, started_at, start_offset, "uploading", None);
    }

    while video_id.is_none() && offset < file_len {
        let mut buf = vec![0u8; CHUNK];
        let n = file.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 { break; }
        buf.truncate(n);
        let end = offset + n as u64 - 1;
        let resp = client
            .put(&session_url)
            .header("Content-Range", format!("bytes {offset}-{end}/{file_len}"))
            .body(buf)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        match resp.status().as_u16() {
            308 => {
                offset = end + 1;
                emit_progress(
                    app, job, offset, file_len, started_at, start_offset, "uploading", None,
                );
            }
            200 | 201 => {
                let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
                video_id = v["id"].as_str().map(|s| s.to_string());
                break;
            }
            code => {
                return Err(format!(
                    "upload chunk failed ({code}): {}",
                    resp.text().await.unwrap_or_default()
                ));
            }
        }
    }
    let video_id = video_id.ok_or("upload finished without a video id")?;

    if let Some(thumb) = &job.thumb_path {
        if let Ok(bytes) = tokio::fs::read(thumb).await {
            let _ = client
                .post(format!(
                    "https://www.googleapis.com/upload/youtube/v3/thumbnails/set?videoId={video_id}"
                ))
                .bearer_auth(&token)
                .header("Content-Type", "image/jpeg")
                .body(bytes)
                .send()
                .await;
        }
    }
    emit_progress(app, job, file_len, file_len, started_at, start_offset, "done", None);
    Ok(video_id)
}


#[cfg(test)]
mod schedule_tests {
    use super::parse_rfc3339_epoch;

    #[test]
    fn parses_utc_z() {
        // 2026-12-15T12:00:00Z
        assert_eq!(parse_rfc3339_epoch("2026-12-15T12:00:00Z"), Some(1_797_336_000));
    }

    #[test]
    fn parses_fractional_and_offsets() {
        let z = parse_rfc3339_epoch("2026-12-15T12:00:00Z").unwrap();
        assert_eq!(parse_rfc3339_epoch("2026-12-15T12:00:00.000Z"), Some(z));
        assert_eq!(parse_rfc3339_epoch("2026-12-15T17:30:00+05:30"), Some(z));
        assert_eq!(parse_rfc3339_epoch("2026-12-15T07:00:00-05:00"), Some(z));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse_rfc3339_epoch("tomorrow"), None);
        assert_eq!(parse_rfc3339_epoch("2026-13-15T12:00:00Z"), None);
        assert_eq!(parse_rfc3339_epoch(""), None);
    }
}
