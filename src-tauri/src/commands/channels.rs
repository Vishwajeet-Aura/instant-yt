use crate::db::Db;
use crate::models::{Channel, Video};
use crate::sidecar::run_capture;
use rusqlite::params;
use serde_json::Value;
use tauri::State;

fn normalize_channel_url(input: &str) -> String {
    let s = input.trim();
    if s.starts_with('@') {
        format!("https://www.youtube.com/{s}")
    } else if s.starts_with("http") || s.contains("youtube.com/") {
        let no_query = s.split(['?', '#']).next().unwrap_or(s);
        let mut base = no_query.trim_end_matches('/').to_string();
        if !base.starts_with("http") {
            base = format!("https://{base}");
        }
        // Users paste whatever tab they were on; ingest appends tabs itself.
        for tab in ["/videos", "/shorts", "/streams", "/featured", "/playlists", "/community"] {
            if let Some(stripped) = base.strip_suffix(tab) {
                base = stripped.to_string();
                break;
            }
        }
        base
    } else {
        format!("https://www.youtube.com/@{s}")
    }
}

fn channel_row(conn: &rusqlite::Connection, id: i64) -> Result<Channel, String> {
    conn.query_row(
        "SELECT c.id, c.yt_channel_id, c.handle, c.title, c.avatar_url, c.added_at,
                (SELECT COUNT(*) FROM videos v WHERE v.channel_id=c.id AND v.kind='video'),
                (SELECT COUNT(*) FROM videos v WHERE v.channel_id=c.id AND v.kind='short')
         FROM channels c WHERE c.id=?1",
        [id],
        |r| {
            Ok(Channel {
                id: r.get(0)?,
                yt_channel_id: r.get(1)?,
                handle: r.get(2)?,
                title: r.get(3)?,
                avatar_url: r.get(4)?,
                added_at: r.get(5)?,
                video_count: r.get(6)?,
                short_count: r.get(7)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

async fn fetch_tab(
    app: &tauri::AppHandle,
    base_url: &str,
    tab: &str,
) -> Result<Value, String> {
    let url = format!("{base_url}/{tab}");
    let out = run_capture(
        app,
        "yt-dlp",
        &["--flat-playlist", "-J", "--no-warnings", &url],
    )
    .await?;
    serde_json::from_str(&out).map_err(|e| format!("yt-dlp returned invalid JSON: {e}"))
}

fn upsert_entries(
    conn: &rusqlite::Connection,
    channel_id: i64,
    kind: &str,
    tab_json: &Value,
) -> Result<(), String> {
    let entries = tab_json["entries"].as_array().cloned().unwrap_or_default();
    for e in entries {
        let Some(vid) = e["id"].as_str() else { continue };
        let title = e["title"].as_str().unwrap_or("(untitled)");
        let duration = e["duration"].as_f64();
        let views = e["view_count"].as_i64();
        let thumb = e["thumbnails"]
            .as_array()
            .and_then(|t| t.last())
            .and_then(|t| t["url"].as_str())
            .map(|s| s.to_string());
        let url = format!("https://www.youtube.com/watch?v={vid}");
        conn.execute(
            "INSERT INTO videos(channel_id, yt_video_id, kind, title, duration_s, view_count, thumb_url, source_url)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(yt_video_id) DO UPDATE SET
               title=excluded.title, duration_s=excluded.duration_s,
               view_count=excluded.view_count, thumb_url=excluded.thumb_url",
            params![channel_id, vid, kind, title, duration, views, thumb, url],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

async fn ingest(app: &tauri::AppHandle, db: &Db, url: &str) -> Result<Channel, String> {
    let base = normalize_channel_url(url);
    let videos = fetch_tab(app, &base, "videos").await?;
    // Shorts tab may 404 for channels without Shorts — treat as empty.
    let shorts = fetch_tab(app, &base, "shorts").await.unwrap_or(Value::Null);

    let yt_channel_id = videos["channel_id"]
        .as_str()
        .or_else(|| videos["uploader_id"].as_str())
        .ok_or("could not resolve channel id from that link")?
        .to_string();
    let title = videos["channel"]
        .as_str()
        .or_else(|| videos["uploader"].as_str())
        .unwrap_or("Unknown channel")
        .to_string();
    let handle = videos["uploader_id"].as_str().map(|s| s.to_string());
    let avatar = videos["thumbnails"]
        .as_array()
        .and_then(|t| t.last())
        .and_then(|t| t["url"].as_str())
        .map(|s| s.to_string());

    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "INSERT INTO channels(yt_channel_id, handle, title, avatar_url) VALUES(?1,?2,?3,?4)
         ON CONFLICT(yt_channel_id) DO UPDATE SET title=excluded.title, avatar_url=excluded.avatar_url",
        params![yt_channel_id, handle, title, avatar],
    )
    .map_err(|e| e.to_string())?;
    let channel_id: i64 = conn
        .query_row(
            "SELECT id FROM channels WHERE yt_channel_id=?1",
            [&yt_channel_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    upsert_entries(&conn, channel_id, "video", &videos)?;
    if !shorts.is_null() {
        upsert_entries(&conn, channel_id, "short", &shorts)?;
    }
    channel_row(&conn, channel_id)
}

#[tauri::command]
pub async fn add_channel(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    url: String,
) -> Result<Channel, String> {
    ingest(&app, &db, &url).await
}

#[tauri::command]
pub async fn refresh_channel(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    channel_id: i64,
) -> Result<Channel, String> {
    let handle: Option<String> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row("SELECT handle FROM channels WHERE id=?1", [channel_id], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?
    };
    let url = handle.ok_or("channel has no handle stored; re-add it by link")?;
    ingest(&app, &db, &url).await
}

#[tauri::command]
pub fn list_channels(db: State<'_, Db>) -> Result<Vec<Channel>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let mut stmt = conn
        .prepare("SELECT id FROM channels ORDER BY added_at")
        .map_err(|e| e.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    ids.iter().map(|id| channel_row(&conn, *id)).collect()
}

#[tauri::command]
pub fn remove_channel(db: State<'_, Db>, channel_id: i64) -> Result<(), String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute("DELETE FROM channels WHERE id=?1", [channel_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn list_videos(
    db: State<'_, Db>,
    channel_id: i64,
    kind: String,
) -> Result<Vec<Video>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let mut stmt = conn
        .prepare(
            "SELECT id, channel_id, yt_video_id, kind, title, duration_s, view_count,
                    published_at, thumb_url, description, tags_json, state, local_path, source_url
             FROM videos
             WHERE channel_id=?1 AND (?2='all' OR kind=?2)
             ORDER BY COALESCE(published_at,'') DESC, id DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![channel_id, kind], |r| {
            let tags_json: String = r.get(10)?;
            Ok(Video {
                id: r.get(0)?,
                channel_id: r.get(1)?,
                yt_video_id: r.get(2)?,
                kind: r.get(3)?,
                title: r.get(4)?,
                duration_s: r.get(5)?,
                view_count: r.get(6)?,
                published_at: r.get(7)?,
                thumb_url: r.get(8)?,
                description: r.get(9)?,
                tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                state: r.get(11)?,
                local_path: r.get(12)?,
                source_url: r.get(13)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Flat-playlist mode has no description/tags/date; fetch full metadata
/// for one video when it is selected for editing.
#[tauri::command]
pub async fn fetch_video_meta(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    video_id: i64,
) -> Result<Video, String> {
    let (yt_id, channel_id): (String, i64) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT yt_video_id, channel_id FROM videos WHERE id=?1",
            [video_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?
    };
    let url = format!("https://www.youtube.com/watch?v={yt_id}");
    let out = run_capture(&app, "yt-dlp", &["-J", "--no-warnings", &url]).await?;
    let meta: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    let description = meta["description"].as_str().map(|s| s.to_string());
    let tags: Vec<String> = meta["tags"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| t.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let published = meta["upload_date"].as_str().map(|d| {
        if d.len() == 8 {
            format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
        } else {
            d.to_string()
        }
    });
    {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.execute(
            "UPDATE videos SET description=?1, tags_json=?2, published_at=?3 WHERE id=?4",
            params![
                description,
                serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()),
                published,
                video_id
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    let videos = list_videos(db, channel_id, "all".into())?;
    videos
        .into_iter()
        .find(|v| v.id == video_id)
        .ok_or_else(|| "video not found".into())
}
