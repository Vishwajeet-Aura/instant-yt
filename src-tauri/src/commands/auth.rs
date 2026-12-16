use crate::db::{get_setting, set_setting, Db};
use crate::models::Destination;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};
use tauri::State;

const KEYRING_SERVICE: &str = "instant-yt";
/// Legacy single-destination token key (pre multi-destination builds).
/// Lazily copied to the per-channel key, then deleted.
const KEYRING_USER: &str = "youtube-refresh-token";

fn keyring_user(yt_channel_id: &str) -> String {
    format!("youtube-refresh-token:{yt_channel_id}")
}

// Built-in Desktop OAuth client ships here for convenience. Quota is per
// Google Cloud project (100 uploads/day), so users can override with
// their own client in Settings. Fill these before first release build.
const BUILTIN_CLIENT_ID: &str = "";
const BUILTIN_CLIENT_SECRET: &str = "";

pub fn oauth_client(db: &Db) -> Result<(String, String), String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let id = get_setting(&conn, "oauth_client_id").unwrap_or_default();
    let secret = get_setting(&conn, "oauth_client_secret").unwrap_or_default();
    if !id.is_empty() {
        Ok((id, secret))
    } else if !BUILTIN_CLIENT_ID.is_empty() {
        Ok((BUILTIN_CLIENT_ID.into(), BUILTIN_CLIENT_SECRET.into()))
    } else {
        Err("no Google OAuth client configured — add your own in Settings (see README)".into())
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn store_refresh_token(yt_channel_id: &str, token: &str) -> Result<(), String> {
    keyring::Entry::new(KEYRING_SERVICE, &keyring_user(yt_channel_id))
        .map_err(|e| e.to_string())?
        .set_password(token)
        .map_err(|e| e.to_string())
}

fn load_keyed_token(yt_channel_id: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, &keyring_user(yt_channel_id))
        .ok()?
        .get_password()
        .ok()
}

fn load_legacy_token() -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .ok()?
        .get_password()
        .ok()
}

/// Load a destination's refresh token. The migrated legacy destination
/// may still hold its token under the old single key: copy it to the
/// per-channel key (and delete the legacy entry) on first use, so an
/// existing connection survives the upgrade with no reconnect.
pub fn load_refresh_token(db: &Db, yt_channel_id: &str) -> Result<String, String> {
    if let Some(t) = load_keyed_token(yt_channel_id) {
        return Ok(t);
    }
    // Only the channel that was the legacy single destination may claim
    // the legacy token.
    let is_legacy = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT COUNT(*) FROM destination WHERE id=1 AND yt_channel_id=?1",
            [yt_channel_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
            > 0
    };
    if is_legacy {
        if let Some(t) = load_legacy_token() {
            if store_refresh_token(yt_channel_id, &t).is_ok() {
                if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
                    let _ = entry.delete_credential();
                }
            }
            return Ok(t);
        }
    }
    Err(format!(
        "destination channel {yt_channel_id} is not connected — reconnect it in Destination"
    ))
}

fn delete_refresh_token(yt_channel_id: &str) {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, &keyring_user(yt_channel_id)) {
        let _ = entry.delete_credential();
    }
}

/// Destination row -> model (comment scope derived from stored scopes).
fn destination_row(r: &rusqlite::Row) -> rusqlite::Result<Destination> {
    let scopes: Option<String> = r.get(6)?;
    Ok(Destination {
        id: r.get(0)?,
        yt_channel_id: r.get(1)?,
        handle: r.get(2)?,
        title: r.get(3)?,
        avatar_url: r.get(4)?,
        is_default: r.get::<_, i64>(5)? != 0,
        comment_scope_granted: scopes
            .map(|s| s.contains("youtube.force-ssl"))
            .unwrap_or(false),
    })
}

const DEST_COLS: &str =
    "id, yt_channel_id, handle, title, avatar_url, is_default, scopes";

pub fn destination_by_id(conn: &rusqlite::Connection, id: i64) -> Option<Destination> {
    conn.query_row(
        &format!("SELECT {DEST_COLS} FROM destinations WHERE id=?1"),
        [id],
        destination_row,
    )
    .ok()
}

pub fn default_destination(conn: &rusqlite::Connection) -> Option<Destination> {
    conn.query_row(
        &format!(
            "SELECT {DEST_COLS} FROM destinations ORDER BY is_default DESC, sort_order, id LIMIT 1"
        ),
        [],
        destination_row,
    )
    .ok()
}

/// Access token for one destination (None = the default). Uploads,
/// comments and schedule verification must use the token of the
/// channel the queue row targets — tokens are channel-locked by
/// Google's picker at consent time.
pub async fn access_token_for(db: &Db, destination_id: Option<i64>) -> Result<String, String> {
    let (client_id, client_secret) = oauth_client(db)?;
    let dest = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        match destination_id {
            Some(id) => destination_by_id(&conn, id)
                .ok_or_else(|| "destination channel was removed — reconnect it in Destination".to_string())?,
            None => default_destination(&conn)
                .ok_or_else(|| "no destination channel connected".to_string())?,
        }
    };
    let refresh = load_refresh_token(db, &dest.yt_channel_id)?;
    let resp: serde_json::Value = reqwest::Client::new()
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    resp["access_token"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| format!("token refresh failed for {}: {resp}", dest.title))
}

/// Default destination's access token (channel stats backfill etc.).
pub async fn access_token(db: &Db) -> Result<String, String> {
    access_token_for(db, None).await
}

/// Desktop OAuth: system browser + loopback redirect + PKCE.
#[tauri::command]
pub async fn connect_destination(
    db: State<'_, Db>,
) -> Result<Destination, String> {
    let (client_id, client_secret) = oauth_client(&db)?;
    let verifier = random_token();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random_token();

    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| format!("could not start loopback listener: {e}"))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or("loopback listener has no port")?;
    let redirect_uri = format!("http://127.0.0.1:{port}");

    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        urlencoding::encode(&client_id),
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(
            "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly https://www.googleapis.com/auth/youtube.force-ssl"
        ),
        challenge,
        state,
    );
    open::that(&auth_url).map_err(|e| format!("could not open browser: {e}"))?;

    // Wait for Google to redirect back (blocking recv on a worker thread).
    let code = tokio::task::spawn_blocking(move || -> Result<String, String> {
        // Loop: browsers also request /favicon.ico, and that must not
        // consume the one redirect we are waiting for.
        loop {
            let request = server
                .recv_timeout(std::time::Duration::from_secs(300))
                .map_err(|e| e.to_string())?
                .ok_or("timed out waiting for Google sign-in")?;
            let url = request.url().to_string();
            if !url.contains("code=") && !url.contains("error=") {
                let _ = request.respond(tiny_http::Response::empty(404));
                continue;
            }
            let _ = request.respond(tiny_http::Response::from_string(
                "instant-yt is connected. You can close this tab.",
            ));
            let query = url.split('?').nth(1).unwrap_or("");
            let mut code = None;
            let mut returned_state = None;
            let mut error = None;
            for pair in query.split('&') {
                let mut kv = pair.splitn(2, '=');
                match (kv.next(), kv.next()) {
                    (Some("code"), Some(v)) => {
                        code = Some(urlencoding::decode(v).unwrap_or_default().into_owned())
                    }
                    (Some("state"), Some(v)) => returned_state = Some(v.to_string()),
                    (Some("error"), Some(v)) => error = Some(v.to_string()),
                    _ => {}
                }
            }
            if let Some(error) = error {
                return Err(format!("Google sign-in failed: {error}"));
            }
            if returned_state.as_deref() != Some(state.as_str()) {
                return Err("OAuth state mismatch — sign-in aborted".into());
            }
            return code.ok_or_else(|| "Google did not return an auth code".into());
        }
    })
    .await
    .map_err(|e| e.to_string())??;

    let tokens: serde_json::Value = reqwest::Client::new()
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("code", code.as_str()),
            ("code_verifier", verifier.as_str()),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri.as_str()),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let refresh = tokens["refresh_token"]
        .as_str()
        .ok_or_else(|| format!("no refresh token returned: {tokens}"))?
        .to_string();
    let scopes = tokens["scope"].as_str().unwrap_or_default().to_string();
    let access = tokens["access_token"].as_str().unwrap_or_default();

    // Google's picker locks this token to one channel; find out which.
    let channel: serde_json::Value = reqwest::Client::new()
        .get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true")
        .bearer_auth(access)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let item = &channel["items"][0];
    let yt_channel_id = item["id"].as_str().unwrap_or_default().to_string();
    if yt_channel_id.is_empty() {
        return Err("signed-in Google account has no YouTube channel".into());
    }
    let title = item["snippet"]["title"].as_str().unwrap_or("My channel").to_string();
    let handle = item["snippet"]["customUrl"].as_str().map(|v| v.to_string());
    let avatar_url = item["snippet"]["thumbnails"]["medium"]["url"]
        .as_str()
        .or_else(|| item["snippet"]["thumbnails"]["default"]["url"].as_str())
        .map(|v| v.to_string());

    store_refresh_token(&yt_channel_id, &refresh)?;
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    // First connected channel becomes the default; reconnecting an
    // existing channel refreshes its token/scopes/metadata in place.
    conn.execute(
        "INSERT INTO destinations(yt_channel_id, handle, title, avatar_url, sort_order, is_default, scopes)
         VALUES(?1,?2,?3,?4,
                (SELECT COALESCE(MAX(sort_order),-1)+1 FROM destinations),
                CASE WHEN EXISTS (SELECT 1 FROM destinations) THEN 0 ELSE 1 END,
                ?5)
         ON CONFLICT(yt_channel_id) DO UPDATE SET
           handle=excluded.handle, title=excluded.title,
           avatar_url=excluded.avatar_url, scopes=excluded.scopes",
        rusqlite::params![yt_channel_id, handle, title, avatar_url, scopes],
    )
    .map_err(|e| e.to_string())?;
    // Keep the legacy single row + scopes setting in sync for any
    // not-yet-migrated readers; the destinations table is the truth.
    let _ = set_setting(&conn, "oauth_scopes", &scopes);
    let id: i64 = conn
        .query_row(
            "SELECT id FROM destinations WHERE yt_channel_id=?1",
            [&yt_channel_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    destination_by_id(&conn, id).ok_or_else(|| "destination vanished after connect".into())
}

#[tauri::command]
pub fn list_destinations(db: State<'_, Db>) -> Result<Vec<Destination>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {DEST_COLS} FROM destinations ORDER BY sort_order, id"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], destination_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Re-fetch one channel's title/avatar/handle (pfp may be set after
/// connecting). Uses that channel's own token.
#[tauri::command]
pub async fn refresh_destination(
    db: State<'_, Db>,
    destination_id: i64,
) -> Result<Option<Destination>, String> {
    let access = access_token_for(&db, Some(destination_id)).await?;
    let channel: serde_json::Value = reqwest::Client::new()
        .get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true")
        .bearer_auth(&access)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let item = &channel["items"][0];
    let yt_channel_id = item["id"].as_str().unwrap_or_default();
    if yt_channel_id.is_empty() {
        return Ok(None);
    }
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    // The token is locked to the channel picked at consent; only update
    // the row it actually belongs to.
    conn.execute(
        "UPDATE destinations SET title=?1, handle=?2, avatar_url=?3
         WHERE id=?4 AND yt_channel_id=?5",
        rusqlite::params![
            item["snippet"]["title"].as_str().unwrap_or("My channel"),
            item["snippet"]["customUrl"].as_str(),
            item["snippet"]["thumbnails"]["medium"]["url"]
                .as_str()
                .or_else(|| item["snippet"]["thumbnails"]["default"]["url"].as_str()),
            destination_id,
            yt_channel_id,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(destination_by_id(&conn, destination_id))
}

#[tauri::command]
pub fn set_default_destination(db: State<'_, Db>, destination_id: i64) -> Result<(), String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    if destination_by_id(&conn, destination_id).is_none() {
        return Err("destination not found".into());
    }
    conn.execute_batch("UPDATE destinations SET is_default=0")
        .map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE destinations SET is_default=1 WHERE id=?1",
        [destination_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn reorder_destinations(db: State<'_, Db>, ids: Vec<i64>) -> Result<(), String> {
    let mut conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::db::set_order(&mut conn, "destinations", &ids)
}

/// Remove a destination: delete its token + row. Queued (not yet
/// uploading) rows for it fail loudly instead of uploading nowhere;
/// history rows keep their title/avatar snapshot. If it was the
/// default, the next channel in order becomes default. Drafts lose
/// the id from their selection.
#[tauri::command]
pub fn disconnect_destination(db: State<'_, Db>, destination_id: i64) -> Result<(), String> {
    let yt_channel_id = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let dest = destination_by_id(&conn, destination_id)
            .ok_or_else(|| "destination not found".to_string())?;
        let was_default = dest.is_default;
        conn.execute(
            "UPDATE upload_queue SET status='failed',
                    error='Destination channel was removed before this upload started'
             WHERE destination_id=?1 AND status='queued'",
            [destination_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM destinations WHERE id=?1", [destination_id])
            .map_err(|e| e.to_string())?;
        if was_default {
            conn.execute(
                "UPDATE destinations SET is_default=1
                 WHERE id=(SELECT id FROM destinations ORDER BY sort_order, id LIMIT 1)",
                [],
            )
            .map_err(|e| e.to_string())?;
        }
        // Scrub the id from draft selections.
        let mut stmt = conn
            .prepare(
                "SELECT id, destination_ids_json FROM drafts
                 WHERE destination_ids_json IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows: Vec<(i64, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);
        for (draft_id, json) in rows {
            let ids: Vec<i64> = serde_json::from_str(&json).unwrap_or_default();
            if ids.contains(&destination_id) {
                let kept: Vec<i64> = ids.into_iter().filter(|i| *i != destination_id).collect();
                let _ = conn.execute(
                    "UPDATE drafts SET destination_ids_json=?1 WHERE id=?2",
                    rusqlite::params![
                        serde_json::to_string(&kept).unwrap_or_else(|_| "[]".into()),
                        draft_id
                    ],
                );
            }
        }
        dest.yt_channel_id
    };
    delete_refresh_token(&yt_channel_id);
    // If this was the legacy channel, its old single-key token must go too.
    let is_legacy = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT COUNT(*) FROM destination WHERE id=1 AND yt_channel_id=?1",
            [&yt_channel_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
            > 0
    };
    if is_legacy {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
            let _ = entry.delete_credential();
        }
        if let Ok(conn) = db.0.lock() {
            let _ = conn.execute("DELETE FROM destination WHERE id=1", []);
            let _ = set_setting(&conn, "oauth_scopes", "");
        }
    }
    Ok(())
}
