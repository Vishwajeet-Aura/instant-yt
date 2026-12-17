use crate::db::Db;
use crate::models::{Channel, Video};
use crate::sidecar::{cookie_args, run_capture};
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

pub fn channel_row(conn: &rusqlite::Connection, id: i64) -> Result<Channel, String> {
    conn.query_row(
        "SELECT c.id, c.yt_channel_id, c.handle, c.title, c.avatar_url, c.added_at,
                (SELECT COUNT(*) FROM videos v WHERE v.channel_id=c.id AND v.kind='video'),
                (SELECT COUNT(*) FROM videos v WHERE v.channel_id=c.id AND v.kind='short'),
                c.platform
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
                platform: r.get(8)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

fn cookies_browser(db: &Db) -> String {
    db.0.lock()
        .ok()
        .and_then(|conn| crate::db::get_setting(&conn, "cookies_browser"))
        .unwrap_or_else(|| "none".into())
}

async fn fetch_tab(
    app: &tauri::AppHandle,
    base_url: &str,
    tab: &str,
    cookies: &str,
) -> Result<Value, String> {
    let url = format!("{base_url}/{tab}");
    let mut args: Vec<String> = cookie_args(cookies);
    args.extend([
        "--flat-playlist".into(),
        "-J".into(),
        "--no-warnings".into(),
        // Flat entries carry no date otherwise; this asks yt-dlp to
        // approximate upload_date from YouTube's relative labels
        // ("3 weeks ago"), which is what newest/oldest sorting uses.
        "--extractor-args".into(),
        "youtubetab:approximate_date".into(),
        url,
    ]);
    let out = run_capture(
        app,
        "yt-dlp",
        &args.iter().map(|a| a.as_str()).collect::<Vec<_>>(),
    )
    .await?;
    serde_json::from_str(&out).map_err(|e| format!("yt-dlp returned invalid JSON: {e}"))
}

/// YouTube tab fetch with cookie separation: cookieless first, always.
/// Browser cookies only as a last-resort retry on 403/bot-check, and a
/// cookie-DB failure there returns the ORIGINAL YouTube error.
async fn fetch_tab_yt(
    app: &tauri::AppHandle,
    base_url: &str,
    tab: &str,
    cookies: &str,
) -> Result<Value, String> {
    match fetch_tab(app, base_url, tab, "none").await {
        Ok(v) => Ok(v),
        Err(e) => {
            let configured = !matches!(cookies, "" | "none");
            if configured
                && !is_missing_tab_error(&e)
                && crate::sidecar::is_throttle_or_bot_error(&e)
            {
                match fetch_tab(app, base_url, tab, cookies).await {
                    Ok(v) => Ok(v),
                    Err(ce) if crate::sidecar::is_cookie_db_error(&ce) => Err(e),
                    Err(ce) => Err(ce),
                }
            } else {
                Err(e)
            }
        }
    }
}

/// view_count is an integer on the Videos tab but may be absent, a float,
/// or a human string ("1.2K views") elsewhere — accept all three.
fn parse_view_count(e: &Value) -> Option<i64> {
    let v = &e["view_count"];
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    if let Some(n) = v.as_f64() {
        return Some(n as i64);
    }
    let text = v.as_str()?.trim().trim_end_matches(" views").trim();
    let (num, mult) = match text.chars().last()? {
        'K' | 'k' => (&text[..text.len() - 1], 1_000.0),
        'M' | 'm' => (&text[..text.len() - 1], 1_000_000.0),
        'B' | 'b' => (&text[..text.len() - 1], 1_000_000_000.0),
        _ => (text, 1.0),
    };
    num.replace(',', "").parse::<f64>().ok().map(|n| (n * mult) as i64)
}

/// upload_date arrives as YYYYMMDD (exact or approximated); store ISO.
fn parse_published(e: &Value) -> Option<String> {
    let d = e["upload_date"].as_str()?;
    if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
        Some(format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]))
    } else {
        None
    }
}

/// ISO-8601 duration from the Data API ("PT1M30S") to seconds.
fn parse_iso_duration(text: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut num = String::new();
    let mut seen = false;
    for c in text.chars() {
        match c {
            '0'..='9' | '.' => num.push(c),
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: f64 = num.parse().ok()?;
                total += n
                    * match c {
                        'W' => 604_800.0,
                        'D' => 86_400.0,
                        'H' => 3_600.0,
                        'M' => 60.0,
                        _ => 1.0,
                    };
                num.clear();
                seen = true;
            }
            'P' | 'T' => {}
            _ => return None,
        }
    }
    seen.then_some(total)
}

/// Exact views/date/duration for every video on a channel via the Data
/// API, using the connected destination's readonly token. Flat yt-dlp
/// entries (Shorts especially) often lack view counts, and most/least
/// watched sorting is meaningless without them. 50 ids per call, 1 quota
/// unit each — a 500-video channel costs ~10 of 10,000 daily units.
/// Best-effort: callers ignore failure (no destination connected yet).
async fn backfill_stats(db: &Db, channel_id: i64) -> Result<(), String> {
    let ids: Vec<String> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let mut stmt = conn
            .prepare("SELECT yt_video_id FROM videos WHERE channel_id=?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([channel_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    if ids.is_empty() {
        return Ok(());
    }
    let access = crate::commands::auth::access_token(db).await?;
    let client = reqwest::Client::new();
    for chunk in ids.chunks(50) {
        let url = format!(
            "https://www.googleapis.com/youtube/v3/videos?part=statistics,snippet,contentDetails&id={}",
            chunk.join(",")
        );
        let resp: Value = client
            .get(&url)
            .bearer_auth(&access)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let items = resp["items"].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            return Err(format!("Data API returned no items: {resp}"));
        }
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        for item in &items {
            let Some(vid) = item["id"].as_str() else { continue };
            let views = item["statistics"]["viewCount"]
                .as_str()
                .and_then(|t| t.parse::<i64>().ok());
            let published = item["snippet"]["publishedAt"].as_str();
            let duration = item["contentDetails"]["duration"]
                .as_str()
                .and_then(parse_iso_duration);
            conn.execute(
                "UPDATE videos SET
                   view_count=COALESCE(?1, view_count),
                   published_at=COALESCE(?2, published_at),
                   duration_s=COALESCE(?3, duration_s)
                 WHERE yt_video_id=?4",
                params![views, published, duration, vid],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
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
        let views = parse_view_count(&e);
        let published = parse_published(&e);
        let thumb = e["thumbnails"]
            .as_array()
            .and_then(|t| t.last())
            .and_then(|t| t["url"].as_str())
            .map(|s| s.to_string());
        let url = format!("https://www.youtube.com/watch?v={vid}");
        conn.execute(
            "INSERT INTO videos(channel_id, yt_video_id, kind, title, duration_s, view_count, published_at, thumb_url, source_url)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(yt_video_id) DO UPDATE SET
               title=excluded.title,
               duration_s=COALESCE(excluded.duration_s, videos.duration_s),
               view_count=COALESCE(excluded.view_count, videos.view_count),
               published_at=COALESCE(excluded.published_at, videos.published_at),
               thumb_url=excluded.thumb_url",
            params![channel_id, vid, kind, title, duration, views, published, thumb, url],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// yt-dlp errors when a channel simply has no such tab (Shorts-only
/// channels have no Videos tab and vice versa). That is an empty tab,
/// not a failure — it must never reach the UI as a raw yt-dlp error.
fn is_missing_tab_error(err: &str) -> bool {
    let e = err.to_lowercase();
    e.contains("does not have a") && e.contains("tab")
}

/// Turn a raw yt-dlp failure into something a person can act on.
/// Strips the "yt-dlp failed: ERROR: [youtube:tab] @handle:" prefix
/// chain and maps the common cases to plain guidance.
fn friendly_fetch_error(err: &str) -> String {
    let e = err.to_lowercase();
    if e.contains("sign in to confirm") || e.contains("not a bot") {
        return "YouTube is asking for a sign-in check. Pick a browser under \
                Settings → Use browser cookies (signed in to YouTube there), \
                then try again."
            .into();
    }
    if e.contains("404") || e.contains("does not exist") || e.contains("unable to find") {
        return "Couldn't find that YouTube channel — check the link or handle. \
                For Instagram, paste an instagram.com link or ig:@handle instead."
            .into();
    }
    if e.contains("private") {
        return "That channel is private, so its videos can't be fetched.".into();
    }
    if e.contains("403") || e.contains("forbidden") {
        return "YouTube refused the fetch (403). Wait a minute and try again; \
                browser cookies in Settings help if it keeps happening."
            .into();
    }
    // Generic: keep yt-dlp's own words, minus the prefix chain.
    let mut msg = err.trim();
    for prefix in ["yt-dlp failed:", "ERROR:"] {
        if let Some(rest) = msg.strip_prefix(prefix) {
            msg = rest.trim();
        }
    }
    if let Some(rest) = msg.strip_prefix("[youtube:tab]") {
        msg = rest.trim();
        // Drop the "@handle:" / "@handle/shorts:" locator that follows.
        if let Some((_, tail)) = msg.split_once(": ") {
            msg = tail.trim();
        }
    }
    format!("Couldn't fetch that channel: {msg}")
}

/// Handle for messages, e.g. "@houseofgadgetco" from the base URL.
fn handle_label(base: &str) -> String {
    base.rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("That channel")
        .to_string()
}

async fn ingest(app: &tauri::AppHandle, db: &Db, url: &str) -> Result<Channel, String> {
    let base = normalize_channel_url(url);
    let cookies = cookies_browser(db);
    // Either tab may be missing (Shorts-only or videos-only channels):
    // one tab answering is enough, the other counts as empty.
    let videos_res = fetch_tab_yt(app, &base, "videos", &cookies).await;
    let shorts_res = fetch_tab_yt(app, &base, "shorts", &cookies).await;
    let (videos, shorts) = match (videos_res, shorts_res) {
        (Ok(v), Ok(s)) => (v, s),
        (Ok(v), Err(_)) => (v, Value::Null),
        (Err(_), Ok(s)) => (Value::Null, s),
        (Err(v_err), Err(s_err)) => {
            let v_missing = is_missing_tab_error(&v_err);
            let s_missing = is_missing_tab_error(&s_err);
            if v_missing && s_missing {
                // Channel exists but has neither tab: nothing to add.
                // Common when an Instagram handle is typed bare, so
                // point at the Instagram form instead of raw yt-dlp.
                let handle = handle_label(&base);
                return Err(format!(
                    "{handle} has no videos or Shorts on YouTube yet, so \
                     there's nothing to add. If you meant the Instagram \
                     account, paste instagram.com/{} or ig:{} instead.",
                    handle.trim_start_matches('@'),
                    handle
                ));
            }
            // Exactly one tab is missing and the other failed for a
            // real reason (often a transient refusal on the second
            // rapid request). Retry the surviving tab once before
            // giving up, and surface ITS error — never the missing
            // tab's, which is what misled users before.
            if v_missing != s_missing {
                let (tab, first_err) = if v_missing {
                    ("shorts", s_err)
                } else {
                    ("videos", v_err)
                };
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                match fetch_tab_yt(app, &base, tab, &cookies).await {
                    Ok(json) if tab == "shorts" => (Value::Null, json),
                    Ok(json) => (json, Value::Null),
                    Err(retry_err) => {
                        return Err(friendly_fetch_error(if is_missing_tab_error(&retry_err) {
                            &first_err
                        } else {
                            &retry_err
                        }))
                    }
                }
            } else {
                return Err(friendly_fetch_error(&v_err));
            }
        }
    };
    // Channel metadata from whichever tab answered.
    let meta = if videos.is_null() { &shorts } else { &videos };

    let yt_channel_id = meta["channel_id"]
        .as_str()
        .or_else(|| meta["uploader_id"].as_str())
        .ok_or("could not resolve channel id from that link")?
        .to_string();
    let title = meta["channel"]
        .as_str()
        .or_else(|| meta["uploader"].as_str())
        .unwrap_or("Unknown channel")
        .to_string();
    let handle = meta["uploader_id"].as_str().map(|s| s.to_string());
    let avatar = meta["thumbnails"]
        .as_array()
        .and_then(|t| t.last())
        .and_then(|t| t["url"].as_str())
        .map(|s| s.to_string());

    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "INSERT INTO channels(yt_channel_id, handle, title, avatar_url, sort_order)
         VALUES(?1,?2,?3,?4,(SELECT COALESCE(MAX(sort_order),-1)+1 FROM channels))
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
    if !videos.is_null() {
        upsert_entries(&conn, channel_id, "video", &videos)?;
    }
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
    if let Some(username) = crate::commands::instagram::parse_instagram_input(&url) {
        return crate::commands::instagram::add_instagram_channel(app, &db, &username).await;
    }
    let channel = ingest(&app, &db, &url).await?;
    let _ = backfill_stats(&db, channel.id).await;
    Ok(channel)
}

#[tauri::command]
pub async fn refresh_channel(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    channel_id: i64,
) -> Result<Channel, String> {
    let (handle, platform): (Option<String>, String) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT handle, platform FROM channels WHERE id=?1",
            [channel_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?
    };
    if platform == "instagram" {
        crate::commands::instagram::refresh_instagram(&app, &db, channel_id)?;
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        return channel_row(&conn, channel_id);
    }
    let url = handle.ok_or("channel has no handle stored; re-add it by link")?;
    let channel = ingest(&app, &db, &url).await?;
    let _ = backfill_stats(&db, channel.id).await;
    Ok(channel)
}

#[tauri::command]
pub fn list_channels(db: State<'_, Db>) -> Result<Vec<Channel>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let mut stmt = conn
        .prepare("SELECT id FROM channels ORDER BY sort_order, id")
        .map_err(|e| e.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    ids.iter().map(|id| channel_row(&conn, *id)).collect()
}

#[tauri::command]
pub fn reorder_channels(db: State<'_, Db>, ids: Vec<i64>) -> Result<(), String> {
    let mut conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::db::set_order(&mut conn, "channels", &ids)
}

#[tauri::command]
pub fn remove_channel(db: State<'_, Db>, channel_id: i64) -> Result<(), String> {
    // Stop a running Instagram fetch first, or its upserts would hit
    // the deleted channel's foreign key.
    crate::commands::instagram::cancel_ingest(channel_id);
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let is_local: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM channels WHERE id=?1 AND yt_channel_id='local'",
            [channel_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if is_local > 0 {
        return Err("Local files can't be removed — delete its drafts instead".into());
    }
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
                    published_at, thumb_url, description, tags_json, state, local_path, source_url, width, height, platform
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
                width: r.get(14)?,
                height: r.get(15)?,
                platform: r.get(16)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn video_row(conn: &rusqlite::Connection, id: i64) -> Result<Video, String> {
    conn.query_row(
        "SELECT id, channel_id, yt_video_id, kind, title, duration_s, view_count,
                published_at, thumb_url, description, tags_json, state, local_path,
                source_url, width, height, platform
         FROM videos WHERE id=?1",
        [id],
        |r| {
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
                width: r.get(14)?,
                height: r.get(15)?,
                platform: r.get(16)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

/// Flat-playlist mode has no description/tags/date; fetch full metadata
/// for one video when it is selected for editing.
#[tauri::command]
pub async fn fetch_video_meta(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    video_id: i64,
) -> Result<Video, String> {
    let (yt_id, channel_id, platform, source_url, has_desc): (String, i64, String, String, bool) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT yt_video_id, channel_id, platform, source_url,
                    description IS NOT NULL AND description<>''
             FROM videos WHERE id=?1",
            [video_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)? != 0)),
        )
        .map_err(|e| e.to_string())?
    };
    if platform != "youtube" {
        // Instagram rows arrive with caption/tags from gallery-dl;
        // local files have nothing to fetch. Only a caption-less IG
        // row needs a yt-dlp look-up on its reel URL.
        if platform == "local" || has_desc {
            let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
            return video_row(&conn, video_id);
        }
    }
    let url = if platform == "instagram" {
        source_url
    } else {
        format!("https://www.youtube.com/watch?v={yt_id}")
    };
    // Cookie separation: Instagram meta needs cookies; YouTube meta is
    // cookieless first, cookies only as last-resort on 403/bot-check,
    // and a cookie-DB failure surfaces the original YouTube error.
    let browser = cookies_browser(&db);
    async fn run_meta(
        app: &tauri::AppHandle,
        url: &str,
        browser: &str,
        use_cookies: bool,
    ) -> Result<String, String> {
        let mut args: Vec<String> = if use_cookies {
            cookie_args(browser)
        } else {
            Vec::new()
        };
        args.extend(["-J".into(), "--no-warnings".into(), url.to_string()]);
        run_capture(
            app,
            "yt-dlp",
            &args.iter().map(|a| a.as_str()).collect::<Vec<_>>(),
        )
        .await
    }
    let out = if platform == "instagram" {
        run_meta(&app, &url, &browser, true).await?
    } else {
        match run_meta(&app, &url, &browser, false).await {
            Ok(o) => o,
            Err(e) => {
                let configured = !matches!(browser.as_str(), "" | "none");
                if configured && crate::sidecar::is_throttle_or_bot_error(&e) {
                    match run_meta(&app, &url, &browser, true).await {
                        Ok(o) => o,
                        Err(ce) if crate::sidecar::is_cookie_db_error(&ce) => return Err(e),
                        Err(ce) => return Err(ce),
                    }
                } else {
                    return Err(e);
                }
            }
        }
    };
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
            "UPDATE videos SET description=COALESCE(?1, description), tags_json=?2, published_at=COALESCE(?3, published_at) WHERE id=?4",
            params![
                description,
                serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()),
                published,
                video_id
            ],
        )
        .map_err(|e| e.to_string())?;
        // Draft already exists but links field empty (meta arrived
        // after draft creation): extract embedded links into it.
        if let Some(desc) = &description {
            let links = crate::commands::drafts::extract_links(desc);
            if !links.is_empty() {
                let _ = conn.execute(
                    "UPDATE drafts SET links_json=?1
                     WHERE video_id=?2 AND (links_json IS NULL OR links_json='[]' OR links_json='')",
                    params![
                        serde_json::to_string(&links).unwrap_or_else(|_| "[]".into()),
                        video_id
                    ],
                );
            }
        }
    }
    let videos = list_videos(db, channel_id, "all".into())?;
    videos
        .into_iter()
        .find(|v| v.id == video_id)
        .ok_or_else(|| "video not found".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tab_errors_are_recognised() {
        // Exact screenshot error: Shorts-only channel, no Videos tab.
        assert!(is_missing_tab_error(
            "yt-dlp failed: ERROR: [youtube:tab] @houseofgadgetco: This channel does not have a videos tab"
        ));
        assert!(is_missing_tab_error(
            "ERROR: [youtube:tab] @someone/shorts: This channel does not have a shorts tab"
        ));
        assert!(!is_missing_tab_error(
            "yt-dlp failed: ERROR: [youtube:tab] @someone: HTTP Error 403: Forbidden"
        ));
        assert!(!is_missing_tab_error("failed to run yt-dlp: not found"));
    }

    #[test]
    fn friendly_errors_drop_the_raw_prefix_chain() {
        let msg = friendly_fetch_error(
            "yt-dlp failed: ERROR: [youtube:tab] @houseofgadgetco/shorts: Unable to download API page",
        );
        assert_eq!(msg, "Couldn't fetch that channel: Unable to download API page");
        assert!(friendly_fetch_error("ERROR: Sign in to confirm you're not a bot")
            .contains("browser cookies"));
        assert!(friendly_fetch_error("HTTP Error 404: Not Found").contains("ig:@handle"));
    }

    #[test]
    fn handle_label_extracts_handle() {
        assert_eq!(
            handle_label("https://www.youtube.com/@houseofgadgetco"),
            "@houseofgadgetco"
        );
    }
}
