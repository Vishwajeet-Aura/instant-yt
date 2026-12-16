//! Instagram source accounts (fetch side).
//!
//! Listing uses gallery-dl (yt-dlp's instagram:user extractor is
//! broken): `-j -o output.jsonl=true` streams one JSON line per post
//! file, so ingest is progressive — rows land in the Library as they
//! arrive, with progress events and cancel. gallery-dl's built-in
//! request pacing (6–12s between requests for Instagram) is never
//! lowered; that pacing is what keeps the cookie account unflagged.
//!
//! Login cookies are mandatory (Instagram closed public access in
//! 2023): the Settings browser-cookies choice is reused. Downloading
//! a single reel still goes through yt-dlp (see download.rs), which
//! handles the muxed MP4 + progress template the bulk machinery
//! already speaks.

use crate::db::Db;
use crate::models::{Channel, IgIngestProgress};
use crate::sidecar::{cookie_args, hide_window, sidecar_path};
use rusqlite::params;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{Emitter, State};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::Notify;

/// Latest N posts per tab on first fetch / refresh; fetch-more walks
/// the next N. Bounds rate-limit exposure on huge accounts.
pub const INGEST_CAP: i64 = 200;

const RESERVED: &[&str] = &[
    "p", "reel", "reels", "tv", "explore", "stories", "accounts", "share",
    "direct", "about", "developer", "legal", "privacy", "terms",
];

fn valid_username(u: &str) -> bool {
    !u.is_empty()
        && u.len() <= 30
        && !u.starts_with('.')
        && !u.ends_with('.')
        && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        && !RESERVED.contains(&u.to_lowercase().as_str())
}

/// Detect an Instagram source input and return the username.
/// Accepts instagram.com/<user>[/reels|/posts|…] URLs and the
/// explicit `ig:<user>` / `ig:@<user>` form. A bare `@handle` stays
/// YouTube (existing behavior), so it is NOT claimed here.
pub fn parse_instagram_input(input: &str) -> Option<String> {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix("ig:") {
        let user = rest.trim().trim_start_matches('@').trim_end_matches('/');
        return valid_username(user).then(|| user.to_string());
    }
    let lower = s.to_lowercase();
    let pos = lower.find("instagram.com/")?;
    let after = &s[pos + "instagram.com/".len()..];
    let user = after.split(['/', '?', '#']).next().unwrap_or("");
    valid_username(user).then(|| user.to_string())
}

fn cookies_browser(db: &Db) -> String {
    db.0.lock()
        .ok()
        .and_then(|conn| crate::db::get_setting(&conn, "cookies_browser"))
        .unwrap_or_else(|| "none".into())
}

fn require_cookies(db: &Db) -> Result<String, String> {
    let browser = cookies_browser(db);
    if browser == "none" {
        return Err(
            "Instagram fetch needs browser cookies: pick a browser in Settings \
             (Use browser cookies) and sign in to Instagram there first. \
             A secondary account is recommended — never the account you post to."
                .into(),
        );
    }
    Ok(browser)
}

/// Ingests currently running, by channel id, with their cancel signal.
fn running() -> &'static Mutex<HashMap<i64, Arc<Notify>>> {
    static RUNNING: OnceLock<Mutex<HashMap<i64, Arc<Notify>>>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn emit(app: &tauri::AppHandle, p: IgIngestProgress) {
    let _ = app.emit("ig-ingest-progress", p);
}

fn channel_video_count(db: &Db, channel_id: i64) -> i64 {
    db.0.lock()
        .ok()
        .and_then(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM videos WHERE channel_id=?1",
                [channel_id],
                |r| r.get::<_, i64>(0),
            )
            .ok()
        })
        .unwrap_or(0)
}

/// Add (or re-add) an Instagram source account and start fetching in
/// the background. Returns the channel row immediately; rows stream
/// into the Library via ig-ingest-progress events.
pub async fn add_instagram_channel(
    app: tauri::AppHandle,
    db: &Db,
    username: &str,
) -> Result<Channel, String> {
    require_cookies(db)?;
    let channel_id = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.execute(
            "INSERT INTO channels(yt_channel_id, handle, title, sort_order, platform)
             VALUES(?1,?2,?3,(SELECT COALESCE(MAX(sort_order),-1)+1 FROM channels),'instagram')
             ON CONFLICT(yt_channel_id) DO UPDATE SET platform='instagram'",
            params![
                format!("ig:{username}"),
                format!("@{username}"),
                format!("@{username}")
            ],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id FROM channels WHERE yt_channel_id=?1",
            [format!("ig:{username}")],
            |r| r.get::<_, i64>(0),
        )
        .map_err(|e| e.to_string())?
    };
    start_ingest(&app, db, channel_id, 1)?;
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::commands::channels::channel_row(&conn, channel_id)
}

/// Refresh = newest INGEST_CAP per tab again (dedupe upsert).
/// Fetch-more = the next INGEST_CAP past what was already scanned.
pub fn refresh_instagram(
    app: &tauri::AppHandle,
    db: &Db,
    channel_id: i64,
) -> Result<(), String> {
    require_cookies(db)?;
    start_ingest(app, db, channel_id, 1)
}

#[tauri::command]
pub fn fetch_more_channel(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    channel_id: i64,
) -> Result<(), String> {
    require_cookies(&db)?;
    let (platform, fetch_count): (String, i64) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT platform, fetch_count FROM channels WHERE id=?1",
            [channel_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?
    };
    if platform != "instagram" {
        return Err("fetch-more is only for Instagram sources".into());
    }
    start_ingest(&app, &db, channel_id, fetch_count.max(INGEST_CAP) + 1)
}

pub fn cancel_ingest(channel_id: i64) {
    if let Ok(map) = running().lock() {
        if let Some(notify) = map.get(&channel_id) {
            notify.notify_waiters();
        }
    }
}

#[tauri::command]
pub fn cancel_ig_ingest(channel_id: i64) -> Result<(), String> {
    cancel_ingest(channel_id);
    Ok(())
}

fn start_ingest(
    app: &tauri::AppHandle,
    db: &Db,
    channel_id: i64,
    range_start: i64,
) -> Result<(), String> {
    let username: String = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let (platform, handle): (String, Option<String>) = conn
            .query_row(
                "SELECT platform, handle FROM channels WHERE id=?1",
                [channel_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        if platform != "instagram" {
            return Err("not an Instagram source".into());
        }
        handle
            .unwrap_or_default()
            .trim_start_matches('@')
            .to_string()
    };
    if username.is_empty() {
        return Err("Instagram channel has no username stored; re-add it by link".into());
    }
    let cancel = Arc::new(Notify::new());
    {
        let mut map = running().lock().map_err(|_| "ingest lock poisoned")?;
        if map.contains_key(&channel_id) {
            return Err("already fetching this Instagram account".into());
        }
        map.insert(channel_id, cancel.clone());
    }
    let app = app.clone();
    // Db is managed state; clone the handle via a raw pointer is not
    // an option — the worker re-acquires it from the AppHandle.
    tokio::spawn(async move {
        use tauri::Manager;
        let db = app.state::<Db>();
        let result = ingest(&app, &db, channel_id, &username, range_start, &cancel).await;
        if let Ok(mut map) = running().lock() {
            map.remove(&channel_id);
        }
        let fetched = channel_video_count(&db, channel_id);
        match result {
            Ok(()) => emit(&app, IgIngestProgress {
                channel_id, fetched, status: "done".into(), error: None,
            }),
            Err(e) if e == CANCELLED => emit(&app, IgIngestProgress {
                channel_id, fetched, status: "cancelled".into(), error: None,
            }),
            Err(e) => emit(&app, IgIngestProgress {
                channel_id, fetched, status: "failed".into(), error: Some(e),
            }),
        }
    });
    Ok(())
}

const CANCELLED: &str = "__cancelled__";

async fn ingest(
    app: &tauri::AppHandle,
    db: &Db,
    channel_id: i64,
    username: &str,
    range_start: i64,
    cancel: &Notify,
) -> Result<(), String> {
    let browser = require_cookies(db)?;
    let range_end = range_start + INGEST_CAP - 1;
    emit(app, IgIngestProgress {
        channel_id,
        fetched: channel_video_count(db, channel_id),
        status: "running".into(),
        error: None,
    });
    // Reels first (kind=short), then feed posts (kind=video). A reel
    // also appears in the feed; the upsert never downgrades short.
    let mut first_error: Option<String> = None;
    let mut any_items = false;
    for (tab, kind) in [("reels", "short"), ("posts", "video")] {
        let url = format!("https://www.instagram.com/{username}/{tab}/");
        match ingest_tab(app, db, channel_id, &url, kind, &browser, range_start, range_end, cancel).await {
            Ok(n) => any_items |= n > 0,
            Err(e) if e == CANCELLED => return Err(e),
            Err(e) => {
                // One tab failing (e.g. no reels) must not kill the
                // other; surface only if nothing arrived at all.
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }
    {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let _ = conn.execute(
            "UPDATE channels SET fetch_count=MAX(fetch_count, ?1) WHERE id=?2",
            params![range_end, channel_id],
        );
    }
    if !any_items {
        if let Some(e) = first_error {
            return Err(e);
        }
        return Err(format!(
            "No videos found for @{username}. The account may be private, \
             empty, or the cookie account isn't signed in to Instagram."
        ));
    }
    Ok(())
}

/// One gallery-dl run for one tab, streaming JSONL. Returns how many
/// video rows it upserted.
#[allow(clippy::too_many_arguments)]
async fn ingest_tab(
    app: &tauri::AppHandle,
    db: &Db,
    channel_id: i64,
    url: &str,
    kind: &str,
    browser: &str,
    range_start: i64,
    range_end: i64,
    cancel: &Notify,
) -> Result<i64, String> {
    let mut cmd = tokio::process::Command::new(sidecar_path(app, "gallery-dl"));
    hide_window(&mut cmd);
    cmd.args(cookie_args(browser));
    let mut child = cmd
        .args([
            "-j",
            "-o", "output.jsonl=true",
            // Pre-merged MP4s only: DASH manifests would need yt-dlp
            // merging at list time; single-reel download re-fetches
            // full quality via yt-dlp anyway.
            "-o", "videos=merged",
            "--range", &format!("{range_start}-{range_end}"),
            "--no-colors",
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start gallery-dl: {e} (run npm run setup)"))?;

    let stderr_task = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text).await;
            text
        })
    });

    let mut upserted: i64 = 0;
    let mut seen_posts: HashSet<String> = HashSet::new();
    let mut stream_error: Option<String> = None;
    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        loop {
            let line = tokio::select! {
                _ = cancel.notified() => {
                    let _ = child.kill().await;
                    return Err(CANCELLED.into());
                }
                line = lines.next_line() => line,
            };
            let Ok(Some(line)) = line else { break };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
            let Some(arr) = entry.as_array() else { continue };
            // [-1, {error, message}] — extractor failure.
            if arr.first().and_then(|v| v.as_i64()) == Some(-1) {
                let msg = arr.get(1).and_then(|e| e["message"].as_str()).unwrap_or("gallery-dl failed");
                stream_error = Some(friendly_error(msg, browser));
                continue;
            }
            // [3, url, metadata] — one file of one post. Directory
            // entries ([2, metadata]) carry no video_url; skip them.
            let Some(meta) = arr.get(2) else { continue };
            if meta["video_url"].as_str().is_none() {
                continue;
            }
            let Some(shortcode) = meta["post_shortcode"].as_str() else { continue };
            // Carousel posts: keep the first video file only (MVP);
            // later files would need per-file download targeting.
            if !seen_posts.insert(shortcode.to_string()) {
                continue;
            }
            upsert_video(db, channel_id, kind, meta)?;
            upserted += 1;
            if upserted % 10 == 0 {
                emit(app, IgIngestProgress {
                    channel_id,
                    fetched: channel_video_count(db, channel_id),
                    status: "running".into(),
                    error: None,
                });
            }
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_text = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    if upserted == 0 {
        if let Some(e) = stream_error {
            return Err(e);
        }
        if !status.success() {
            let tail: Vec<&str> = stderr_text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
            let detail = tail.last().copied().unwrap_or("gallery-dl failed");
            return Err(friendly_error(detail, browser));
        }
    }
    Ok(upserted)
}

fn friendly_error(msg: &str, browser: &str) -> String {
    let m = msg.to_lowercase();
    let mut out = msg.trim().to_string();
    if m.contains("could not be found") || m.contains("not found") {
        out.push_str(" — check the username; Instagram also returns this when the cookie account isn't signed in.");
    } else if m.contains("login") || m.contains("redirect to login") || m.contains("challenge") {
        out.push_str(&format!(
            " — sign in to Instagram in {browser} (secondary account recommended), then retry."
        ));
    } else if m.contains("429") || m.contains("too many") || m.contains("rate") {
        out.push_str(" — Instagram is rate-limiting the cookie account; wait a while before fetching more.");
    } else if m.contains("private") {
        out.push_str(" — private accounts only fetch if the cookie account follows them.");
    } else if m.contains("cookie") {
        out.push_str(" — close Chrome/Edge fully (cookie database locked) or pick Firefox in Settings.");
    }
    out
}

/// Title from caption: first non-empty line, hashtags stripped,
/// capped at YouTube's 100-char title limit.
pub fn title_from_caption(caption: &str, username: &str, date: Option<&str>) -> String {
    for line in caption.lines() {
        let cleaned: String = line
            .split_whitespace()
            .filter(|w| !w.starts_with('#'))
            .collect::<Vec<_>>()
            .join(" ");
        let cleaned = cleaned.trim().to_string();
        if !cleaned.is_empty() {
            return cleaned.chars().take(100).collect();
        }
    }
    match date {
        Some(d) => format!("@{username} reel {d}"),
        None => format!("@{username} reel"),
    }
}

pub fn hashtags(caption: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in caption.split(|c: char| !(c.is_alphanumeric() || c == '#' || c == '_')) {
        if let Some(tag) = token.strip_prefix('#') {
            if !tag.is_empty() && !out.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                out.push(tag.to_string());
            }
        }
    }
    out.truncate(30);
    out
}

fn parse_date(meta: &Value) -> Option<String> {
    // gallery-dl serializes datetimes as "YYYY-MM-DD HH:MM:SS".
    let d = meta["date"].as_str().or_else(|| meta["post_date"].as_str())?;
    let day = d.get(..10)?;
    let bytes = day.as_bytes();
    if bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        Some(day.to_string())
    } else {
        None
    }
}

fn upsert_video(db: &Db, channel_id: i64, kind: &str, meta: &Value) -> Result<(), String> {
    let shortcode = meta["post_shortcode"].as_str().unwrap_or_default();
    let username = meta["username"].as_str().unwrap_or_default();
    let caption = meta["description"].as_str().unwrap_or_default();
    let published = parse_date(meta);
    let title = title_from_caption(caption, username, published.as_deref());
    let tags = if meta["tags"].is_array() {
        meta["tags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|t| t.as_str().map(|s| s.trim_start_matches('#').to_string()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    } else {
        hashtags(caption)
    };
    let source_url = meta["post_url"]
        .as_str()
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://www.instagram.com/reel/{shortcode}/"));
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "INSERT INTO videos(channel_id, yt_video_id, kind, title, duration_s, view_count,
                            published_at, thumb_url, description, tags_json, source_url,
                            width, height, platform)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,'instagram')
         ON CONFLICT(yt_video_id) DO UPDATE SET
           kind=CASE WHEN videos.kind='short' THEN 'short' ELSE excluded.kind END,
           title=excluded.title,
           duration_s=COALESCE(excluded.duration_s, videos.duration_s),
           view_count=COALESCE(excluded.view_count, videos.view_count),
           published_at=COALESCE(excluded.published_at, videos.published_at),
           thumb_url=COALESCE(excluded.thumb_url, videos.thumb_url),
           description=COALESCE(excluded.description, videos.description),
           tags_json=excluded.tags_json,
           width=COALESCE(excluded.width, videos.width),
           height=COALESCE(excluded.height, videos.height)",
        params![
            channel_id,
            format!("ig:{shortcode}"),
            kind,
            title,
            meta["duration"].as_f64(),
            meta["views"].as_i64(),
            published,
            meta["display_url"].as_str(),
            if caption.is_empty() { None } else { Some(caption) },
            serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()),
            source_url,
            meta["width"].as_i64().filter(|w| *w > 0),
            meta["height"].as_i64().filter(|h| *h > 0),
        ],
    )
    .map_err(|e| e.to_string())?;
    // Channel display name from the first item that carries it.
    if let Some(full) = meta["fullname"].as_str().filter(|s| !s.trim().is_empty()) {
        let _ = conn.execute(
            "UPDATE channels SET title=?1 WHERE id=?2 AND title LIKE '@%'",
            params![full, channel_id],
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_instagram_inputs() {
        assert_eq!(parse_instagram_input("https://www.instagram.com/mohit.burad/"), Some("mohit.burad".into()));
        assert_eq!(parse_instagram_input("instagram.com/some_user/reels/"), Some("some_user".into()));
        assert_eq!(parse_instagram_input("https://www.instagram.com/some_user?hl=en"), Some("some_user".into()));
        assert_eq!(parse_instagram_input("ig:@some_user"), Some("some_user".into()));
        assert_eq!(parse_instagram_input("ig:some_user"), Some("some_user".into()));
        // Bare @handle stays YouTube; post URLs are not sources.
        assert_eq!(parse_instagram_input("@some_user"), None);
        assert_eq!(parse_instagram_input("https://www.instagram.com/reel/ABC123/"), None);
        assert_eq!(parse_instagram_input("https://www.youtube.com/@some_user"), None);
        assert_eq!(parse_instagram_input("https://www.instagram.com/explore/"), None);
    }

    #[test]
    fn title_and_hashtags_from_caption() {
        let caption = "This ₹300 wiper is CRAZY 🔥 #amazonfinds #cool-gadgets\nLink in bio #amazonfinds";
        assert_eq!(title_from_caption(caption, "user", None), "This ₹300 wiper is CRAZY 🔥");
        assert_eq!(hashtags(caption), vec!["amazonfinds", "cool"]);
        assert_eq!(title_from_caption("#only #tags", "user", Some("2026-12-01")), "@user reel 2026-12-01");
        assert_eq!(title_from_caption("", "user", None), "@user reel");
    }
}
