use crate::db::Db;
use crate::models::{DownloadProgress, Video};
use crate::sidecar::{sidecar_path, yt_dlp_runtime_args};
use rusqlite::params;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use std::process::Stdio;
use tauri::{Emitter, Manager, State};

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

#[tauri::command]
pub async fn download_video(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    video_id: i64,
) -> Result<Video, String> {
    let (yt_id, quality): (String, String) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let yt_id: String = conn
            .query_row("SELECT yt_video_id FROM videos WHERE id=?1", [video_id], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        let quality = crate::db::get_setting(&conn, "download_quality")
            .unwrap_or_else(|| "h264".into());
        conn.execute(
            "UPDATE videos SET state='downloading' WHERE id=?1",
            [video_id],
        )
        .map_err(|e| e.to_string())?;
        (yt_id, quality)
    };

    let dir = media_dir(&app)?;
    let out_template = dir.join(format!("{yt_id}.%(ext)s"));
    // Performance-first: parallel fragment downloads, full ffmpeg merge.
    let format = if quality == "best" {
        "bv*+ba/b"
    } else {
        "bv*[vcodec^=avc1]+ba[ext=m4a]/bv*[vcodec^=avc1]+ba/b[ext=mp4]/b"
    };
    let url = format!("https://www.youtube.com/watch?v={yt_id}");
    let ffmpeg = sidecar_path(&app, "ffmpeg");

    let mut cmd = tokio::process::Command::new(sidecar_path(&app, "yt-dlp"));
    cmd.args(yt_dlp_runtime_args(&app));
    let mut child = cmd
        .args([
            "-f", format,
            "--merge-output-format", "mp4",
            "--remux-video", "mp4",
            "--concurrent-fragments", "8",
            "--ffmpeg-location", ffmpeg.to_string_lossy().as_ref(),
            "--progress-template",
            "download:PROGRESS %(progress._percent_str)s %(progress._speed_str)s %(progress._eta_str)s",
            "--no-warnings", "--newline",
            "-o", out_template.to_string_lossy().as_ref(),
            &url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start yt-dlp: {e}"))?;

    if let Some(stdout) = child.stdout.take() {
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
        });
    }

    // Drain stderr concurrently: an undrained pipe fills up and deadlocks
    // yt-dlp, and its last line is the useful error message.
    let stderr_task = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text).await;
            text
        })
    });
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_text = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    let local = dir.join(format!("{yt_id}.mp4"));
    if !status.success() || !local.exists() {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let _ = conn.execute("UPDATE videos SET state='failed' WHERE id=?1", [video_id]);
        let detail = stderr_text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("yt-dlp download failed")
            .trim()
            .to_string();
        emit(&app, DownloadProgress {
            video_id, percent: 0.0, speed: None, eta: None,
            status: "failed".into(), error: Some(detail.clone()),
        });
        return Err(format!(
            "{detail} — try updating yt-dlp in Settings"
        ));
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
