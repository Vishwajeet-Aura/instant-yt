use crate::db::Db;
use crate::models::{Draft, ImportFailure, ImportResult};
use rusqlite::params;
use tauri::{Manager, State};

/// Extensions YouTube accepts for upload; anything else is rejected
/// per-file with a clear reason instead of failing at upload time.
pub const VIDEO_EXTS: [&str; 10] = [
    "mp4", "mov", "mkv", "webm", "avi", "wmv", "flv", "m4v", "mpg", "mpeg",
];

/// Shorts classification for a local file: vertical/square and
/// ≤3 minutes lands as a Short, everything else as a regular video.
pub fn classify_kind(width: Option<i64>, height: Option<i64>, duration_s: f64) -> &'static str {
    match (width, height) {
        (Some(w), Some(h)) if h >= w && duration_s <= 180.5 => "short",
        _ => "video",
    }
}

fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", std::process::id(), nanos)
}

/// Import local video files as drafts. Each file is probed with
/// ffprobe, copied into the app media dir (moving/deleting the
/// original can't break the draft), given a thumbnail frame, and
/// created as a draft titled from the filename. Failures are
/// per-file: one bad file never blocks the rest of the batch.
#[tauri::command]
pub async fn import_local_files(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    paths: Vec<String>,
) -> Result<ImportResult, String> {
    let media = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("media")
        .join("local");
    std::fs::create_dir_all(&media).map_err(|e| e.to_string())?;

    let mut drafts: Vec<Draft> = Vec::new();
    let mut failures: Vec<ImportFailure> = Vec::new();
    let mut copied_bytes: u64 = 0;

    for path in &paths {
        match import_one(&app, &db, &media, path).await {
            Ok((draft, bytes)) => {
                copied_bytes += bytes;
                drafts.push(draft);
            }
            Err(error) => failures.push(ImportFailure {
                path: path.clone(),
                error,
            }),
        }
    }
    Ok(ImportResult { drafts, failures, copied_bytes })
}

async fn import_one(
    app: &tauri::AppHandle,
    db: &Db,
    media: &std::path::Path,
    path: &str,
) -> Result<(Draft, u64), String> {
    let src = std::path::Path::new(path);
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if !VIDEO_EXTS.contains(&ext.as_str()) {
        return Err(format!(
            "unsupported file type .{ext} — use {}",
            VIDEO_EXTS.join(", ")
        ));
    }
    let meta = tokio::fs::metadata(src)
        .await
        .map_err(|e| format!("cannot read file: {e}"))?;
    if !meta.is_file() {
        return Err("not a file".into());
    }

    let probe = crate::commands::video_edit::probe(app, path).await?;
    let (width, height) = probe.display_dims();
    if width.is_none() || height.is_none() {
        return Err("no video stream found (ffprobe could not read dimensions)".into());
    }
    if probe.duration_s <= 0.0 {
        return Err("could not read video duration".into());
    }
    let kind = classify_kind(width, height, probe.duration_s);
    let title = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Local video")
        .chars()
        .take(100)
        .collect::<String>();

    // Copy into app media (unique name; original untouched).
    let stored_name = format!("local-{}-{}.{}", unique_suffix(), drafts_sanitize(&title), ext);
    let stored = media.join(&stored_name);
    let bytes = tokio::fs::copy(src, &stored)
        .await
        .map_err(|e| format!("could not copy file into the app: {e}"))?;
    let stored_str = stored.to_string_lossy().into_owned();

    // Thumbnail frame at ~10% in, aspect-matched to the kind.
    let thumb = media.join(format!("{stored_name}.jpg"));
    let (tw, th) = if kind == "short" { (720, 1280) } else { (1280, 720) };
    let seek = (probe.duration_s * 0.1).max(0.1);
    let thumb_ok = crate::sidecar::run_capture(
        app,
        "ffmpeg",
        &[
            "-y",
            "-ss",
            &format!("{seek:.2}"),
            "-i",
            &stored_str,
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={tw}:{th}:force_original_aspect_ratio=increase,crop={tw}:{th}"),
            "-q:v",
            "3",
            thumb.to_string_lossy().as_ref(),
        ],
    )
    .await
    .is_ok()
        && thumb.exists();

    let draft = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        // Local imports live under a pseudo source channel so the
        // Library lists them beside fetched channels.
        conn.execute(
            "INSERT INTO channels(yt_channel_id, handle, title, sort_order)
             VALUES('local', NULL, 'Local files',
                    (SELECT COALESCE(MAX(sort_order),-1)+1 FROM channels))
             ON CONFLICT(yt_channel_id) DO NOTHING",
            [],
        )
        .map_err(|e| e.to_string())?;
        let channel_id: i64 = conn
            .query_row("SELECT id FROM channels WHERE yt_channel_id='local'", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let yt_video_id = format!("local-{}", unique_suffix());
        conn.execute(
            "INSERT INTO videos(channel_id, yt_video_id, kind, title, duration_s,
                                state, local_path, source_url, width, height)
             VALUES(?1,?2,?3,?4,?5,'drafted',?6,?7,?8,?9)",
            params![
                channel_id,
                yt_video_id,
                kind,
                title,
                probe.duration_s,
                stored_str,
                path,
                width,
                height
            ],
        )
        .map_err(|e| e.to_string())?;
        let video_id = conn.last_insert_rowid();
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
            "INSERT INTO drafts(video_id, title, thumb_path, sort_order, destination_ids_json)
             VALUES(?1,?2,?3,(SELECT COALESCE(MAX(sort_order),-1)+1 FROM drafts),?4)",
            params![
                video_id,
                title,
                if thumb_ok { Some(thumb.to_string_lossy().into_owned()) } else { None },
                dest_json
            ],
        )
        .map_err(|e| e.to_string())?;
        crate::commands::drafts::draft_row(&conn, conn.last_insert_rowid())?
    };
    Ok((draft, bytes))
}

/// Filesystem-safe slug fragment for the stored copy's name.
fn drafts_sanitize(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let slug = slug.trim_matches('-');
    let slug: String = slug.chars().take(40).collect();
    if slug.is_empty() { "video".into() } else { slug }
}

#[cfg(test)]
mod tests {
    use super::{classify_kind, drafts_sanitize};

    #[test]
    fn classifies_shorts_vs_videos() {
        assert_eq!(classify_kind(Some(1080), Some(1920), 59.0), "short");
        assert_eq!(classify_kind(Some(1080), Some(1080), 180.0), "short");
        assert_eq!(classify_kind(Some(1080), Some(1920), 240.0), "video");
        assert_eq!(classify_kind(Some(1920), Some(1080), 59.0), "video");
        assert_eq!(classify_kind(None, None, 59.0), "video");
    }

    #[test]
    fn sanitizes_titles() {
        assert_eq!(drafts_sanitize("My Video! (final)"), "My-Video---final");
        assert_eq!(drafts_sanitize("***"), "video");
    }
}
