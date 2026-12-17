use crate::db::Db;
use crate::models::{DownloadProgress, Video};
use crate::sidecar::{
    cookie_args, is_cookie_db_error, is_throttle_or_bot_error, sidecar_path,
    yt_dlp_runtime_args,
};
use rusqlite::params;
use std::collections::HashSet;
use std::io::Write;
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use tauri::{Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

fn media_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("media");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn emit(app: &tauri::AppHandle, p: DownloadProgress) {
    let _ = app.emit("download-progress", p);
}

/// Append one line to <app-data>/downloads.log so a failed bulk run is
/// diagnosable after the fact (full yt-dlp stderr tail included).
/// Rotates to downloads.log.old past ~2 MB. Best-effort: logging must
/// never fail a download.
fn log_download(app: &tauri::AppHandle, msg: &str) {
    let Ok(dir) = app.path().app_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("downloads.log");
    if std::fs::metadata(&path).map(|m| m.len() > 2_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("downloads.log.old"));
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}

/// Videos with a download currently running in this process. Bulk loops
/// are sequential, but a second flow (send-to-editor racing a download)
/// must never run two yt-dlp processes writing the same output file.
fn in_flight() -> &'static Mutex<HashSet<i64>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

struct InFlightGuard(i64);
impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = in_flight().lock() {
            set.remove(&self.0);
        }
    }
}

/// The useful part of yt-dlp's stderr: its ERROR lines (last three),
/// else the last few non-empty lines. The old code surfaced only the
/// final line plus a generic "try updating yt-dlp", which hid the
/// actual cause (e.g. HTTP 403 throttling) from the user.
fn error_detail(stderr: &str) -> String {
    let errors: Vec<&str> = stderr
        .lines()
        .map(|l| l.trim())
        .filter(|l| l.contains("ERROR:"))
        .collect();
    let picked: Vec<&str> = if errors.is_empty() {
        stderr.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect()
    } else {
        errors
    };
    let tail: Vec<&str> = picked.iter().rev().take(3).rev().cloned().collect();
    if tail.is_empty() {
        "yt-dlp download failed (no error output)".to_string()
    } else {
        tail.join(" | ")
    }
}

/// Retry-worthy? YouTube throttling (403/429), 5xx and network drops
/// are transient — a pause plus a different player client usually
/// clears them. Private/removed/age-gated videos will never succeed,
/// so don't burn minutes retrying those. Unknown errors retry too:
/// in a bulk run a spurious retry costs seconds, a spurious failure
/// costs the user a manual redo.
fn should_retry(detail: &str) -> bool {
    let d = detail.to_lowercase();
    const PERMANENT: &[&str] = &[
        "private video", "video unavailable", "has been removed",
        "account associated with this video has been terminated",
        "sign in to confirm your age", "age-restricted",
        "members-only", "join this channel", "copyright",
        "not available in your country", "blocked it in your country",
        "requested format is not available", "no video formats found",
        "is not a valid url", "unsupported url",
        // Instagram (yt-dlp single-reel): login/private/checkpoint
        // never fix themselves by retrying.
        "login required", "this account is private",
        "requested content is not available", "checkpoint required",
        "could not copy chrome cookie database",
        "could not copy edge cookie database",
        "failed to decrypt",
    ];
    !PERMANENT.iter().any(|m| d.contains(m))
}

/// Human hint appended to cookie-database errors: Chrome/Edge lock
/// their cookie DB while running, which is the #1 cause.
fn cookie_hint(detail: &str, browser: &str) -> Option<&'static str> {
    let d = detail.to_lowercase();
    if (browser == "chrome" || browser == "edge")
        && (d.contains("cookie") || d.contains("decrypt"))
    {
        Some(" — close Chrome/Edge completely (its cookie database is locked while it runs), or pick Firefox in Settings")
    } else {
        None
    }
}

/// Remove yt-dlp working files for one video. `include_part` also
/// drops resumable .part/.ytdl state and per-format intermediates —
/// required before retrying with a different player client, whose
/// stream bytes differ (resuming across clients corrupts the file),
/// and when a .part is itself the problem. The finished .mp4 is
/// never touched.
fn cleanup_temps(dir: &std::path::Path, yt_id: &str, include_part: bool) {
    let prefix = format!("{yt_id}.");
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&prefix) || name == format!("{yt_id}.mp4") {
            continue;
        }
        let is_temp = name.contains(".temp.")
            || name.contains(".remux.")
            || name.ends_with(".rotated.mp4");
        let is_part = name.ends_with(".part")
            || name.ends_with(".ytdl")
            || name.contains(".part-Frag");
        // Per-format intermediates: {id}.f137.mp4 / {id}.f140.m4a …
        let is_intermediate = name[prefix.len()..]
            .strip_prefix('f')
            .map(|rest| rest.chars().take_while(|c| c.is_ascii_digit()).count() >= 2)
            .unwrap_or(false);
        if is_temp || (include_part && (is_part || is_intermediate)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

struct AttemptFailure {
    detail: String,
    stderr_tail: String,
}

/// Player clients per attempt. Attempt 1 is yt-dlp's default; a 403
/// means YouTube is throttling that client's stream URLs, so retries
/// rotate clients (each gets differently-signed URLs) before giving up.
fn player_client_arg(attempt: u32) -> Option<&'static str> {
    match attempt {
        0 => None,
        1 => Some("youtube:player_client=android,web"),
        _ => Some("youtube:player_client=tv,ios,web"),
    }
}

/// One yt-dlp run. Ok(()) only when it exited cleanly AND the final
/// .mp4 exists non-empty.
#[allow(clippy::too_many_arguments)]
async fn run_attempt(
    app: &tauri::AppHandle,
    video_id: i64,
    yt_id: &str,
    url: &str,
    quality: &str,
    cookies_browser: &str,
    dir: &std::path::Path,
    attempt: u32,
) -> Result<(), AttemptFailure> {
    let is_instagram = url.contains("instagram.com");
    let out_template = dir.join(format!("{yt_id}.%(ext)s"));
    // Performance-first, but 8 parallel fragments per video back-to-back
    // in a bulk run looks like a bot and earns HTTP 403s; 4 is barely
    // slower on Shorts and much gentler. Retries ease off further.
    let fragments = if attempt >= 2 { "2" } else { "4" };
    // Instagram serves one muxed MP4 per reel (no separate audio
    // stream to merge); YouTube gets the H.264-first ladder.
    let format = if is_instagram {
        "b[ext=mp4]/b"
    } else if quality == "best" {
        "bv*+ba/b"
    } else {
        "bv*[vcodec^=avc1]+ba[ext=m4a]/bv*[vcodec^=avc1]+ba/b[ext=mp4]/b"
    };
    let ffmpeg = sidecar_path(app, "ffmpeg");

    let mut cmd = tokio::process::Command::new(sidecar_path(app, "yt-dlp"));
    crate::sidecar::hide_window(&mut cmd);
    cmd.args(yt_dlp_runtime_args(app));
    cmd.args(cookie_args(cookies_browser));
    if !is_instagram {
        if let Some(client) = player_client_arg(attempt) {
            cmd.args(["--extractor-args", client]);
        }
    }
    let mut child = cmd
        .args([
            "-f", format,
            "--merge-output-format", "mp4",
            "--remux-video", "mp4",
            "--concurrent-fragments", fragments,
            // yt-dlp's own retries first (per-request / per-fragment),
            // then our whole-download retry with client rotation.
            "--retries", "10",
            "--fragment-retries", "10",
            "--retry-sleep", "2",
            "--socket-timeout", "30",
            "--continue",
            "--no-playlist",
            "--ffmpeg-location", ffmpeg.to_string_lossy().as_ref(),
            "--progress-template",
            "download:PROGRESS %(progress._percent_str)s %(progress._speed_str)s %(progress._eta_str)s",
            "--no-warnings", "--newline",
            "-o", out_template.to_string_lossy().as_ref(),
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AttemptFailure {
            detail: format!("failed to start yt-dlp: {e}"),
            stderr_tail: String::new(),
        })?;

    let stdout_task = child.stdout.take().map(|stdout| {
        let app2 = app.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(rest) = line.strip_prefix("PROGRESS ") {
                    let parts: Vec<&str> = rest.split_whitespace().collect();
                    let percent = parts
                        .first()
                        .and_then(|p| p.trim_end_matches('%').parse::<f64>().ok())
                        .unwrap_or(0.0);
                    emit(&app2, DownloadProgress {
                        video_id,
                        percent,
                        speed: parts.get(1).map(|s| s.to_string()),
                        eta: parts.get(2).map(|s| s.to_string()),
                        status: "downloading".into(),
                        error: None,
                    });
                }
            }
        })
    });

    // Drain stderr concurrently: an undrained pipe fills up and deadlocks
    // yt-dlp, and its ERROR lines are the useful error message.
    let stderr_task = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text).await;
            text
        })
    });
    let status = child.wait().await.map_err(|e| AttemptFailure {
        detail: e.to_string(),
        stderr_tail: String::new(),
    })?;
    if let Some(task) = stdout_task {
        let _ = task.await;
    }
    let stderr_text = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    let local = dir.join(format!("{yt_id}.mp4"));
    let have_file = std::fs::metadata(&local).map(|m| m.len() > 0).unwrap_or(false);
    if status.success() && have_file {
        return Ok(());
    }
    let mut detail = error_detail(&stderr_text);
    if status.success() && !have_file {
        detail = format!("yt-dlp finished but produced no {yt_id}.mp4 ({detail})");
    }
    let tail: Vec<&str> = stderr_text.lines().rev().take(15).collect();
    Err(AttemptFailure {
        detail,
        stderr_tail: tail.into_iter().rev().collect::<Vec<_>>().join("\n"),
    })
}

#[tauri::command]
pub async fn download_video(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    video_id: i64,
) -> Result<Video, String> {
    {
        let mut set = in_flight().lock().map_err(|_| "download lock poisoned")?;
        if !set.insert(video_id) {
            return Err("this video is already downloading".into());
        }
    }
    let _guard = InFlightGuard(video_id);

    let (yt_id, url, quality, cookies_browser): (String, String, String, String) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let (raw_id, platform, source_url): (String, String, String) = conn
            .query_row(
                "SELECT yt_video_id, platform, source_url FROM videos WHERE id=?1",
                [video_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|e| e.to_string())?;
        // Instagram ids are stored 'ig:<shortcode>'; ':' is illegal in
        // Windows filenames, so the on-disk stem uses '-'.
        let yt_id = raw_id.replace(':', "-");
        let url = if platform == "instagram" {
            source_url
        } else {
            format!("https://www.youtube.com/watch?v={raw_id}")
        };
        let quality = crate::db::get_setting(&conn, "download_quality")
            .unwrap_or_else(|| "h264".into());
        let cookies = crate::db::get_setting(&conn, "cookies_browser")
            .unwrap_or_else(|| "none".into());
        conn.execute(
            "UPDATE videos SET state='downloading' WHERE id=?1",
            [video_id],
        )
        .map_err(|e| e.to_string())?;
        (yt_id, url, quality, cookies)
    };

    let dir = media_dir(&app)?;
    let local = dir.join(format!("{yt_id}.mp4"));

    // Already on disk (re-selected in a bulk run, or a previous run died
    // after yt-dlp finished but before the DB update): don't re-download.
    // Merge/remux writes via temp files, so an existing non-empty final
    // .mp4 is a completed download.
    let already_have = std::fs::metadata(&local).map(|m| m.len() > 0).unwrap_or(false);
    if !already_have {
        // Zero-byte leftover would make yt-dlp think it's done.
        if local.exists() {
            let _ = std::fs::remove_file(&local);
        }
        cleanup_temps(&dir, &yt_id, false);
        log_download(&app, &format!("download start video={video_id} yt={yt_id}"));
        // Initial try + 2 retries (3s / 10s backoff, player-client
        // rotation, gentler fragments). Bulk runs hit YouTube's 403
        // throttling on the 2nd+ video; this rides it out per-video
        // instead of failing the batch.
        let mut last: Option<AttemptFailure> = None;
        // Cookie separation: YouTube attempts are ALWAYS cookieless
        // first (client rotation rides out most 403s). Browser cookies
        // join only as one last-resort attempt after cookieless
        // throttling, and only if the user configured a browser.
        // Instagram is the opposite: cookies are required, so every
        // IG attempt carries them.
        let is_instagram = url.contains("instagram.com");
        let cookies_configured = !matches!(cookies_browser.as_str(), "" | "none");
        let mut plan: Vec<(u32, bool)> = vec![(0, is_instagram), (1, is_instagram), (2, is_instagram)];
        let mut cookie_retry_note: Option<String> = None;
        let mut i = 0usize;
        while i < plan.len() {
            let (attempt, use_cookies) = plan[i];
            if i > 0 {
                let backoff = if i == 1 { 3 } else { 10 };
                if let Some(f) = &last {
                    emit(&app, DownloadProgress {
                        video_id, percent: 0.0, speed: None, eta: None,
                        status: "downloading".into(),
                        error: Some(format!(
                            "Retrying ({}/{}) in {backoff}s after: {}",
                            i + 1, plan.len(), f.detail
                        )),
                    });
                }
                tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
                // New player client = different stream bytes; a .part
                // from the old client must not be resumed into.
                cleanup_temps(&dir, &yt_id, true);
            }
            let browser_arg = if use_cookies { cookies_browser.as_str() } else { "none" };
            match run_attempt(&app, video_id, &yt_id, &url, &quality, browser_arg, &dir, attempt).await {
                Ok(()) => {
                    last = None;
                    break;
                }
                Err(f) => {
                    log_download(&app, &format!(
                        "download attempt {} failed video={video_id} yt={yt_id} cookies={use_cookies}: {}\n{}",
                        i + 1, f.detail, f.stderr_tail
                    ));
                    let retryable = should_retry(&f.detail);
                    // Cookie-DB failure on the last-resort retry must
                    // not mask the original YouTube error: restore it,
                    // cookie problem becomes a secondary note.
                    if use_cookies && !is_instagram && is_cookie_db_error(&f.detail) {
                        if let Some(prev) = last.take() {
                            cookie_retry_note = Some(format!(
                                " (cookie retry couldn't read {cookies_browser} cookies — close it fully or pick Firefox in Settings)"
                            ));
                            last = Some(prev);
                            break;
                        }
                    }
                    let throttle = is_throttle_or_bot_error(&f.detail);
                    last = Some(f);
                    if !retryable {
                        break;
                    }
                    // Append the one cookie attempt only at the end of
                    // the cookieless plan, only for throttling.
                    if i + 1 == plan.len() && !is_instagram && cookies_configured && throttle {
                        plan.push((3, true));
                    }
                }
            }
            i += 1;
        }
        if let Some(f) = last {
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            let _ = conn.execute("UPDATE videos SET state='failed' WHERE id=?1", [video_id]);
            drop(conn);
            let mut detail = f.detail;
            if is_cookie_db_error(&detail) {
                if let Some(hint) = cookie_hint(&detail, &cookies_browser) {
                    detail.push_str(hint);
                }
            }
            if let Some(note) = &cookie_retry_note {
                detail.push_str(note);
            }
            log_download(&app, &format!(
                "download FAILED video={video_id} yt={yt_id}: {detail}"
            ));
            emit(&app, DownloadProgress {
                video_id, percent: 0.0, speed: None, eta: None,
                status: "failed".into(), error: Some(detail.clone()),
            });
            return Err(detail);
        }
        log_download(&app, &format!("download done video={video_id} yt={yt_id}"));
    }

    // Probe actual dimensions. A vertical clip can be stored landscape
    // with rotation metadata, and yt-dlp's merge/remux can drop that
    // metadata — uploading then lands as a landscape regular video
    // instead of a Short. Bake rotation into pixels when present
    // (ffmpeg autorotates on decode) and store display dims.
    let mut dims: (Option<i64>, Option<i64>) = (None, None);
    if let Ok(pr) = crate::commands::video_edit::probe(&app, &local.to_string_lossy()).await {
        dims = pr.display_dims();
        if pr.rotation != 0 {
            let tmp = dir.join(format!("{yt_id}.rotated.mp4"));
            let mut args: Vec<String> = vec![
                "-y".into(), "-i".into(), local.to_string_lossy().into_owned(),
                "-map".into(), "0:v:0".into(),
            ];
            if pr.has_audio {
                args.extend(["-map".into(), "0:a:0".into()]);
            }
            args.extend([
                "-vf".into(), "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
                "-c:v".into(), "libx264".into(), "-crf".into(), "18".into(),
                "-preset".into(), "medium".into(), "-pix_fmt".into(), "yuv420p".into(),
            ]);
            if pr.has_audio {
                args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
            } else {
                args.push("-an".into());
            }
            args.extend([
                "-movflags".into(), "+faststart".into(),
                tmp.to_string_lossy().into_owned(),
            ]);
            let baked = crate::sidecar::run_capture(
                &app, "ffmpeg",
                &args.iter().map(|a| a.as_str()).collect::<Vec<_>>(),
            )
            .await;
            if baked.is_ok() && tmp.exists() {
                let _ = std::fs::rename(&tmp, &local);
            } else {
                // Keep the original; the pre-upload Shorts guard will
                // normalize it before posting instead.
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.execute(
            "UPDATE videos SET state='downloaded', local_path=?1, width=?2, height=?3 WHERE id=?4",
            params![local.to_string_lossy(), dims.0, dims.1, video_id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit(&app, DownloadProgress {
        video_id, percent: 100.0, speed: None, eta: None,
        status: "done".into(), error: None,
    });

    let channel_id: i64 = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row("SELECT channel_id FROM videos WHERE id=?1", [video_id], |r| r.get(0))
            .map_err(|e| e.to_string())?
    };
    crate::commands::channels::list_videos(db, channel_id, "all".into())?
        .into_iter()
        .find(|v| v.id == video_id)
        .ok_or_else(|| "video not found".into())
}

/// Grab evenly spaced frames with ffmpeg for thumbnail picking.
#[tauri::command]
pub async fn extract_frames(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    video_id: i64,
    count: u32,
) -> Result<Vec<String>, String> {
    let local: Option<String> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row("SELECT local_path FROM videos WHERE id=?1", [video_id], |r| r.get(0))
            .map_err(|e| e.to_string())?
    };
    let local = local.ok_or("download the video before picking frames")?;
    let frames_dir = media_dir(&app)?.join("frames").join(video_id.to_string());
    std::fs::create_dir_all(&frames_dir).map_err(|e| e.to_string())?;

    // Duration via ffprobe, then one seek per frame (fast input seeking).
    let probe = crate::sidecar::run_capture(
        &app,
        "ffprobe",
        &["-v", "error", "-show_entries", "format=duration",
          "-of", "default=noprint_wrappers=1:nokey=1", &local],
    )
    .await?;
    let duration: f64 = probe.trim().parse().unwrap_or(0.0);
    if duration <= 0.0 {
        return Err("could not read video duration".into());
    }
    let count = count.max(1);
    let mut paths = Vec::new();
    for i in 0..count {
        let t = duration * (i as f64 + 0.5) / count as f64;
        let out = frames_dir.join(format!("frame-{i}.jpg"));
        crate::sidecar::run_capture(
            &app,
            "ffmpeg",
            &["-y", "-ss", &format!("{t:.2}"), "-i", &local,
              "-frames:v", "1", "-vf", "scale=1280:720:force_original_aspect_ratio=increase,crop=1280:720",
              "-q:v", "3", out.to_string_lossy().as_ref()],
        )
        .await?;
        paths.push(out.to_string_lossy().into_owned());
    }
    Ok(paths)
}

/// Local preview goes through the 127.0.0.1 range server (asset protocol
/// seeking is unreliable for large files).
#[tauri::command]
pub fn preview_url(db: State<'_, Db>, video_id: i64) -> Result<String, String> {
    let local: Option<String> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row("SELECT local_path FROM videos WHERE id=?1", [video_id], |r| r.get(0))
            .map_err(|e| e.to_string())?
    };
    let local = local.ok_or("video not downloaded yet")?;
    Ok(format!(
        "http://127.0.0.1:{}/file?path={}",
        crate::media_server::PORT,
        urlencoding::encode(&local)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_surfaces_403_not_generic() {
        let stderr = "[youtube] abc: Downloading webpage\nERROR: unable to download video data: HTTP Error 403: Forbidden\n";
        assert_eq!(
            error_detail(stderr),
            "ERROR: unable to download video data: HTTP Error 403: Forbidden"
        );
        assert!(should_retry(&error_detail(stderr)));
    }

    #[test]
    fn permanent_errors_do_not_retry() {
        assert!(!should_retry("ERROR: [youtube] x: Private video. Sign in if you've been granted access"));
        assert!(!should_retry("ERROR: [youtube] x: Video unavailable"));
        assert!(should_retry("ERROR: unable to download video data: HTTP Error 429: Too Many Requests"));
        assert!(should_retry("ERROR: [youtube] x: The read operation timed out"));
    }

    #[test]
    fn cookie_db_errors_recognised() {
        assert!(is_cookie_db_error(
            "ERROR: Could not copy Chrome cookie database. See https://github.com/yt-dlp/yt-dlp/issues/7271"
        ));
        assert!(!is_cookie_db_error("ERROR: HTTP Error 403: Forbidden"));
        assert!(is_throttle_or_bot_error("ERROR: HTTP Error 403: Forbidden"));
        assert!(is_throttle_or_bot_error("Sign in to confirm you're not a bot"));
        assert!(!is_throttle_or_bot_error("ERROR: Private video"));
    }

    #[test]
    fn client_rotation() {
        assert_eq!(player_client_arg(0), None);
        assert_eq!(player_client_arg(1), Some("youtube:player_client=android,web"));
        assert_eq!(player_client_arg(2), Some("youtube:player_client=tv,ios,web"));
    }

    #[test]
    fn cleanup_keeps_final_and_part_until_full() {
        let dir = std::env::temp_dir().join(format!("instant-yt-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["abc.mp4", "abc.f137.mp4.part", "abc.f140.m4a", "abc.temp.mp4", "other.mp4.part"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        cleanup_temps(&dir, "abc", false);
        assert!(dir.join("abc.mp4").exists());
        assert!(dir.join("abc.f137.mp4.part").exists());
        assert!(!dir.join("abc.temp.mp4").exists());
        cleanup_temps(&dir, "abc", true);
        assert!(dir.join("abc.mp4").exists());
        assert!(!dir.join("abc.f137.mp4.part").exists());
        assert!(!dir.join("abc.f140.m4a").exists());
        assert!(dir.join("other.mp4.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
