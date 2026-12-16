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
        auto_comment_enabled: get_setting(&conn, "auto_comment_enabled")
            .map(|v| v != "0")
            .unwrap_or(d.auto_comment_enabled),
        auto_comment_template: get_setting(&conn, "auto_comment_template")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(d.auto_comment_template),
        // Default destination's scope (per-channel warnings live in
        // the Destination view); legacy setting as fallback.
        comment_scope_granted: crate::commands::auth::default_destination(&conn)
            .map(|d| d.comment_scope_granted)
            .unwrap_or_else(|| {
                get_setting(&conn, "oauth_scopes")
                    .map(|v| v.contains("youtube.force-ssl"))
                    .unwrap_or(false)
            }),
        cookies_browser: get_setting(&conn, "cookies_browser")
            .filter(|v| ["none", "chrome", "edge", "firefox"].contains(&v.as_str()))
            .unwrap_or(d.cookies_browser),
        bulk_delay_secs: get_setting(&conn, "bulk_delay_secs")
            .and_then(|v| v.parse::<i64>().ok())
            .map(|v| v.clamp(0, 30))
            .unwrap_or(d.bulk_delay_secs),
        auto_update_check: get_setting(&conn, "auto_update_check")
            .map(|v| v != "0")
            .unwrap_or(d.auto_update_check),
        skipped_update_version: get_setting(&conn, "skipped_update_version")
            .unwrap_or_default(),
        oauth_client_id: get_setting(&conn, "oauth_client_id").unwrap_or_default(),
        oauth_client_secret: get_setting(&conn, "oauth_client_secret").unwrap_or_default(),
    })
}

#[tauri::command]
pub fn save_settings(db: State<'_, Db>, settings: Settings) -> Result<Settings, String> {
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    set_setting(&conn, "uploads_per_day", &settings.uploads_per_day.clamp(1, 100).to_string())?;
    set_setting(&conn, "download_quality", &settings.download_quality)?;
    set_setting(&conn, "auto_comment_enabled", if settings.auto_comment_enabled { "1" } else { "0" })?;
    set_setting(&conn, "auto_comment_template", settings.auto_comment_template.trim())?;
    let cookies = if ["none", "chrome", "edge", "firefox"].contains(&settings.cookies_browser.as_str()) {
        settings.cookies_browser.as_str()
    } else {
        "none"
    };
    set_setting(&conn, "cookies_browser", cookies)?;
    set_setting(&conn, "bulk_delay_secs", &settings.bulk_delay_secs.clamp(0, 30).to_string())?;
    set_setting(&conn, "auto_update_check", if settings.auto_update_check { "1" } else { "0" })?;
    set_setting(&conn, "skipped_update_version", settings.skipped_update_version.trim())?;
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

#[tauri::command]
pub async fn update_gallery_dl(app: tauri::AppHandle) -> Result<String, String> {
    let out = crate::sidecar::run_capture(&app, "gallery-dl", &["-U"]).await?;
    Ok(out.lines().last().unwrap_or("gallery-dl is up to date").to_string())
}
