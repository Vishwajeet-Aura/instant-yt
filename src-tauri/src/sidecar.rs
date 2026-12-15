use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::Command;

/// Resolve a bundled sidecar binary. In dev, falls back to PATH so
/// `npm run tauri dev` works before `npm run fetch-sidecars`.
pub fn sidecar_path(app: &tauri::AppHandle, name: &str) -> PathBuf {
    use tauri::Manager;
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_string()
            });
            if candidate.exists() {
                return candidate;
            }
        }
    }
    if let Ok(res) = app.path().resource_dir() {
        let candidate = res.join("binaries").join(name);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(name)
}

pub async fn run_capture(
    app: &tauri::AppHandle,
    name: &str,
    args: &[&str],
) -> Result<String, String> {
    let out = Command::new(sidecar_path(app, name))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("failed to run {name}: {e} (did you run npm run fetch-sidecars?)"))?;
    if !out.status.success() {
        return Err(format!(
            "{name} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
