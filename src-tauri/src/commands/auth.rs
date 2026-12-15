use crate::db::{get_setting, set_setting, Db};
use crate::models::Destination;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};
use tauri::State;

const KEYRING_SERVICE: &str = "instant-yt";
const KEYRING_USER: &str = "youtube-refresh-token";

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

pub fn store_refresh_token(token: &str) -> Result<(), String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|e| e.to_string())?
        .set_password(token)
        .map_err(|e| e.to_string())
}

pub fn load_refresh_token() -> Result<String, String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|e| e.to_string())?
        .get_password()
        .map_err(|_| "destination channel not connected".to_string())
}

pub async fn access_token(db: &Db) -> Result<String, String> {
    let (client_id, client_secret) = oauth_client(db)?;
    let refresh = load_refresh_token()?;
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
        .ok_or_else(|| format!("token refresh failed: {resp}"))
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
        .ok_or_else(|| format!("no refresh token returned: {tokens}"))?;
    store_refresh_token(refresh)?;
    // Record what Google actually granted so the UI can warn when an
    // older connection lacks youtube.force-ssl (auto-comments).
    if let Ok(conn) = db.0.lock() {
        let scopes = tokens["scope"].as_str().unwrap_or_default();
        let _ = set_setting(&conn, "oauth_scopes", scopes);
    }
    let access = tokens["access_token"].as_str().unwrap_or_default();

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
    let dest = Destination {
        yt_channel_id: item["id"].as_str().unwrap_or_default().to_string(),
        title: item["snippet"]["title"].as_str().unwrap_or("My channel").to_string(),
        avatar_url: item["snippet"]["thumbnails"]["default"]["url"]
            .as_str()
            .map(|s| s.to_string()),
    };
    if dest.yt_channel_id.is_empty() {
        return Err("signed-in Google account has no YouTube channel".into());
    }
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "INSERT INTO destination(id, yt_channel_id, title, avatar_url) VALUES(1,?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET yt_channel_id=excluded.yt_channel_id,
           title=excluded.title, avatar_url=excluded.avatar_url",
        rusqlite::params![dest.yt_channel_id, dest.title, dest.avatar_url],
    )
    .map_err(|e| e.to_string())?;
    Ok(dest)
}

#[tauri::command]
pub fn get_destination(db: State<'_, Db>) -> Result<Option<Destination>, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let dest = conn
        .query_row(
            "SELECT yt_channel_id, title, avatar_url FROM destination WHERE id=1",
            [],
            |r| {
                Ok(Destination {
                    yt_channel_id: r.get(0)?,
                    title: r.get(1)?,
                    avatar_url: r.get(2)?,
                })
            },
        )
        .ok();
    Ok(dest)
}

/// Re-fetch channel title/avatar (pfp may be set after connecting).
#[tauri::command]
pub async fn refresh_destination(db: State<'_, Db>) -> Result<Option<Destination>, String> {
    let access = access_token(&db).await?;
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
    if item["id"].as_str().unwrap_or_default().is_empty() {
        return Ok(None);
    }
    let dest = Destination {
        yt_channel_id: item["id"].as_str().unwrap_or_default().to_string(),
        title: item["snippet"]["title"].as_str().unwrap_or("My channel").to_string(),
        avatar_url: item["snippet"]["thumbnails"]["medium"]["url"]
            .as_str()
            .or_else(|| item["snippet"]["thumbnails"]["default"]["url"].as_str())
            .map(|s| s.to_string()),
    };
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute(
        "INSERT INTO destination(id, yt_channel_id, title, avatar_url) VALUES(1,?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET yt_channel_id=excluded.yt_channel_id,
           title=excluded.title, avatar_url=excluded.avatar_url",
        rusqlite::params![dest.yt_channel_id, dest.title, dest.avatar_url],
    )
    .map_err(|e| e.to_string())?;
    Ok(Some(dest))
}

#[tauri::command]
pub fn disconnect_destination(db: State<'_, Db>) -> Result<(), String> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        let _ = entry.delete_credential();
    }
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    conn.execute("DELETE FROM destination WHERE id=1", [])
        .map_err(|e| e.to_string())?;
    let _ = set_setting(&conn, "oauth_scopes", "");
    Ok(())
}
