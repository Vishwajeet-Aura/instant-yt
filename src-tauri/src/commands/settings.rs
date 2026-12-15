use crate::db::{get_setting, set_setting, Db};
use crate::models::Settings;
use tauri::State;

#[tauri::command]
pub fn get_settings(db: State<'_, Db>) -> Result<Settings, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    let d = Settings::default();
    Ok(Settings {
        uploads_per_day: get_setting(&conn, "uploads_per_day")
            .and_then(|v| v.parse().ok())
            .unwrap_or(d.uploads_per_day),
        download_quality: get_setting(&conn, "download_quality").unwrap_or(d.download_quality),
        oauth_client_id: get_setting(&conn, "oauth_client_id").unwrap_or_default(),
        oauth_client_secret: get_setting(&conn, "oauth_client_secret").unwrap_or_default(),
    })
}

#[tauri::command]
pub fn save_settings(db: State<'_, Db>, settings: Settings) -> Result<Settings, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    set_setting(&conn, "uploads_per_day", &settings.uploads_per_day.clamp(1, 100).to_string())?;
    set_setting(&conn, "download_quality", &settings.download_quality)?;
    set_setting(&conn, "oauth_client_id", settings.oauth_client_id.trim())?;
    set_setting(&conn, "oauth_client_secret", settings.oauth_client_secret.trim())?;
    drop(conn);
    get_settings(db)
}

/// yt-dlp breaks whenever YouTube changes extraction; self-update is a
/// first-class button, not a support ticket.
#[tauri::command]
pub async fn update_yt_dlp(app: tauri::AppHandle) -> Result<String, String> {
    let out = crate::sidecar::run_capture(&app, "yt-dlp", &["-U"]).await?;
    Ok(out.lines().last().unwrap_or("yt-dlp is up to date").to_string())
}
