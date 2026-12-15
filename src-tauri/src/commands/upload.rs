use crate::db::Db;
use std::io::SeekFrom;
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
    /// Scheduled time already passed before upload (daily-cap rollover):
    /// upload with draft privacy and note it on the queue row.
    pub publish_time_passed: bool,
}

const CHUNK: usize = 16 * 1024 * 1024; // 16 MiB, multiple of 256 KiB

/// Resumable upload: init session (or resume persisted one), chunked PUT,
/// then thumbnails.set. Returns the new YouTube video id.
pub async fn upload_draft(db: &Db, job: &UploadJob) -> Result<String, String> {
    let token = crate::commands::auth::access_token(db).await?;
    let client = reqwest::Client::new();
    let file_len = tokio::fs::metadata(&job.local_path)
        .await
        .map_err(|e| format!("video file missing: {e}"))?
        .len();

    let session_url = match &job.session_url {
        Some(u) => u.clone(),
        None => {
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
                .header("X-Upload-Content-Type", "video/mp4")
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
            // Persist so a crash/restart resumes instead of restarting.
            if let Ok(conn) = db.0.lock() {
                let _ = conn.execute(
                    "UPDATE upload_queue SET resumable_session_url=?1 WHERE id=?2",
                    rusqlite::params![url, job.queue_id],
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
                        "UPDATE upload_queue SET resumable_session_url=NULL WHERE id=?1",
                        rusqlite::params![job.queue_id],
                    );
                }
                let mut retry = job.clone();
                retry.session_url = None;
                return Box::pin(upload_draft(db, &retry)).await;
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
            308 => { offset = end + 1; }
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
    Ok(video_id)
}

