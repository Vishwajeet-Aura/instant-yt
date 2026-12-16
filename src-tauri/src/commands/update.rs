//! In-app updates via GitHub Releases.
//!
//! Deliberately NOT tauri-plugin-updater: that needs minisign signing
//! keys kept forever plus a signed latest.json per release. Instead the
//! app asks GitHub for the latest release of Vishwajeet-Aura/instant-yt,
//! and when a newer *setup*.exe asset exists it downloads it (progress
//! events), verifies size and — when GitHub provides one — the asset's
//! SHA-256 digest, then launches the per-user NSIS installer silently
//! (`/S /UPDATE /R`: silent, update mode, relaunch) and exits so the
//! installer can replace files. Tradeoff: no cryptographic signature
//! beyond HTTPS + GitHub's digest; documented in the README.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use tauri::Emitter;
use tokio::io::AsyncWriteExt;

const REPO: &str = "Vishwajeet-Aura/instant-yt";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub current_version: String,
    /// "update" | "current" | "no-release" | "no-installer"
    pub status: String,
    pub latest_version: Option<String>,
    pub release_name: Option<String>,
    pub notes: Option<String>,
    pub release_url: Option<String>,
    pub published_at: Option<String>,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    /// GitHub asset digest, e.g. "sha256:<hex>", when provided.
    pub asset_digest: Option<String>,
    pub message: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    downloaded_bytes: u64,
    total_bytes: u64,
    percent: f64,
    /// "downloading" | "verifying" | "installing"
    status: String,
}

#[tauri::command]
pub fn app_version() -> String {
    CURRENT_VERSION.to_string()
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("instant-yt/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

/// Parse "v1.2.3" / "1.2.3-beta.1" into (core, prerelease).
fn parse_semver(raw: &str) -> Option<((u64, u64, u64), String)> {
    let v = raw.trim().trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (v, String::new()),
    };
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = parts.next().unwrap_or("0").parse().ok()?;
    Some(((major, minor, patch), pre))
}

/// True when `latest` is strictly newer than `current`.
fn is_newer(latest: &str, current: &str) -> bool {
    let (Some((l_core, l_pre)), Some((c_core, c_pre))) =
        (parse_semver(latest), parse_semver(current))
    else {
        return false;
    };
    match l_core.cmp(&c_core) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => match (l_pre.is_empty(), c_pre.is_empty()) {
            (true, false) => true,  // release > prerelease
            (false, true) => false,
            (true, true) => false,
            (false, false) => l_pre > c_pre,
        },
    }
}

/// Pick the Windows NSIS installer asset: name contains "setup", .exe.
fn pick_installer_asset(assets: &[serde_json::Value]) -> Option<&serde_json::Value> {
    assets.iter().find(|a| {
        let name = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        name.contains("setup") && name.ends_with(".exe")
    })
}

#[tauri::command]
pub async fn check_for_update() -> Result<UpdateCheck, String> {
    let base = UpdateCheck {
        current_version: CURRENT_VERSION.to_string(),
        status: "current".into(),
        latest_version: None,
        release_name: None,
        notes: None,
        release_url: None,
        published_at: None,
        asset_name: None,
        asset_url: None,
        asset_size: None,
        asset_digest: None,
        message: format!("You're on the latest version (v{CURRENT_VERSION})."),
    };

    let resp = client()?
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("could not reach GitHub to check for updates: {e}"))?;

    match resp.status().as_u16() {
        404 => {
            return Ok(UpdateCheck {
                status: "no-release".into(),
                message: "No releases published yet — nothing to update to.".into(),
                ..base
            });
        }
        403 | 429 => {
            return Err(
                "GitHub rate-limited the update check. Try again in a few minutes.".into(),
            );
        }
        200 => {}
        code => return Err(format!("GitHub update check failed (HTTP {code}).")),
    }

    let rel: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("could not read GitHub's release response: {e}"))?;

    let tag = rel["tag_name"].as_str().unwrap_or_default().to_string();
    let latest = tag.trim_start_matches('v').to_string();
    let mut check = UpdateCheck {
        latest_version: Some(latest.clone()),
        release_name: rel["name"].as_str().map(|s| s.to_string()),
        notes: rel["body"].as_str().map(|s| s.to_string()),
        release_url: rel["html_url"].as_str().map(|s| s.to_string()),
        published_at: rel["published_at"].as_str().map(|s| s.to_string()),
        ..base
    };

    if !is_newer(&latest, CURRENT_VERSION) {
        return Ok(check);
    }

    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    match pick_installer_asset(&assets) {
        Some(asset) => {
            check.status = "update".into();
            check.asset_name = asset["name"].as_str().map(|s| s.to_string());
            check.asset_url = asset["browser_download_url"]
                .as_str()
                .map(|s| s.to_string());
            check.asset_size = asset["size"].as_u64();
            check.asset_digest = asset["digest"].as_str().map(|s| s.to_string());
            check.message = format!("instant-yt v{latest} is available.");
        }
        None => {
            check.status = "no-installer".into();
            check.message = format!(
                "v{latest} is out, but the release has no Windows setup.exe asset yet."
            );
        }
    }
    Ok(check)
}

static INSTALLING: AtomicBool = AtomicBool::new(false);

struct InstallGuard;
impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, AtomicOrdering::SeqCst);
    }
}

fn emit_progress(app: &tauri::AppHandle, downloaded: u64, total: u64, status: &str) {
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: if total > 0 {
                (downloaded as f64 / total as f64 * 100.0).min(100.0)
            } else {
                0.0
            },
            status: status.into(),
        },
    );
}

/// Download the release installer, verify it, launch it silently and
/// exit so it can replace the running app's files. Only returns on
/// error — success ends the process (the installer relaunches the app).
#[tauri::command]
pub async fn download_and_install_update(
    app: tauri::AppHandle,
    asset_url: String,
    asset_name: String,
    asset_size: Option<u64>,
    asset_digest: Option<String>,
) -> Result<(), String> {
    if !cfg!(target_os = "windows") {
        return Err(
            "In-app install is Windows-only. Download the new version from the release page."
                .into(),
        );
    }
    // Only ever download installers from this repo's releases.
    let allowed_prefix = format!("https://github.com/{REPO}/releases/download/");
    if !asset_url.starts_with(&allowed_prefix) {
        return Err(format!("refusing to download update from unexpected URL: {asset_url}"));
    }
    let safe_name = PathBuf::from(&asset_name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
        .ok_or_else(|| format!("unexpected installer name: {asset_name}"))?;

    if INSTALLING.swap(true, AtomicOrdering::SeqCst) {
        return Err("an update download is already in progress".into());
    }
    let _guard = InstallGuard;

    let dir = std::env::temp_dir().join("instant-yt-update");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("could not create update folder: {e}"))?;
    let dest = dir.join(&safe_name);
    let part = dir.join(format!("{safe_name}.part"));

    let mut resp = client()?
        .get(&asset_url)
        .send()
        .await
        .map_err(|e| format!("update download failed to start: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "update download failed (HTTP {}).",
            resp.status().as_u16()
        ));
    }
    let total = resp.content_length().or(asset_size).unwrap_or(0);

    let mut file = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("could not write update file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit: u64 = 0;
    emit_progress(&app, 0, total, "downloading");
    loop {
        let chunk = resp
            .chunk()
            .await
            .map_err(|e| format!("update download interrupted: {e}"))?;
        let Some(chunk) = chunk else { break };
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("could not write update file: {e}"))?;
        downloaded += chunk.len() as u64;
        if downloaded - last_emit >= 512 * 1024 {
            last_emit = downloaded;
            emit_progress(&app, downloaded, total, "downloading");
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);

    emit_progress(&app, downloaded, total.max(downloaded), "verifying");
    if let Some(expected) = asset_size {
        if downloaded != expected {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(format!(
                "update download incomplete: got {downloaded} bytes, expected {expected}. Try again."
            ));
        }
    }
    if let Some(digest) = asset_digest.as_deref() {
        if let Some(expected_hex) = digest.strip_prefix("sha256:") {
            let actual_hex = format!("{:x}", hasher.finalize());
            if !actual_hex.eq_ignore_ascii_case(expected_hex) {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(
                    "update file failed its SHA-256 check — not installing it. \
                     Try again, or download from the release page."
                        .into(),
                );
            }
        }
    }
    tokio::fs::rename(&part, &dest)
        .await
        .map_err(|e| format!("could not finalise update file: {e}"))?;

    emit_progress(&app, downloaded, total.max(downloaded), "installing");
    // /S silent, /UPDATE update mode (no reinstall prompt), /R relaunch.
    std::process::Command::new(&dest)
        .args(["/S", "/UPDATE", "/R"])
        .spawn()
        .map_err(|e| format!("could not launch the installer: {e}"))?;
    // Give the installer a moment to start, then exit so our exe and
    // sidecars unlock for replacement. Data lives in app-data and is
    // untouched; interrupted uploads resume on next launch.
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_newer() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.2.1", "0.2.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(is_newer("0.2.0", "0.2.0-beta.1"));
        assert!(!is_newer("0.2.0-beta.2", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
    }

    #[test]
    fn picks_setup_exe() {
        let assets = vec![
            serde_json::json!({"name": "instant-yt_0.2.0_x64-setup.exe"}),
            serde_json::json!({"name": "notes.txt"}),
        ];
        assert_eq!(
            pick_installer_asset(&assets).unwrap()["name"],
            "instant-yt_0.2.0_x64-setup.exe"
        );
        assert!(pick_installer_asset(&assets[1..]).is_none());
    }
}
