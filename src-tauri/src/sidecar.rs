use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::Command;

/// Resolve a bundled sidecar binary. Tauri copies `externalBin` sidecars
/// next to the app executable (target/debug in dev, install dir in
/// release) with the target-triple suffix stripped. Falls back to PATH so
/// `npm run tauri dev` still works with system-installed tools.
pub fn sidecar_path(app: &tauri::AppHandle, name: &str) -> PathBuf {
    use tauri::Manager;
    let file_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(&file_name);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    if let Ok(res) = app.path().resource_dir() {
        let candidate = res.join("binaries").join(&file_name);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(name)
}

/// yt-dlp needs a JS runtime for YouTube extraction and only looks for
/// deno on PATH — the bundled sidecar next to the app exe is not on PATH,
/// so point yt-dlp at it explicitly. Empty when no bundled deno exists
/// (yt-dlp then falls back to a PATH install, if any).
pub fn yt_dlp_runtime_args(app: &tauri::AppHandle) -> Vec<String> {
    let deno = sidecar_path(app, "deno");
    if deno.exists() {
        vec![
            "--js-runtimes".to_string(),
            format!("deno:{}", deno.display()),
        ]
    } else {
        Vec::new()
    }
}

/// `--cookies-from-browser <browser>` when the user enabled browser
/// cookies in Settings. Signed-in cookies make yt-dlp look like a real
/// viewer and largely stop YouTube's 403 throttling of bulk downloads.
/// "none"/unknown values produce no args. Note Chrome/Edge lock their
/// cookie database while running — yt-dlp then errors and the download
/// path surfaces a hint to close the browser or use Firefox.
pub fn cookie_args(browser: &str) -> Vec<String> {
    match browser {
        "chrome" | "edge" | "firefox" | "brave" | "opera" | "vivaldi" | "chromium" => {
            vec!["--cookies-from-browser".to_string(), browser.to_string()]
        }
        _ => Vec::new(),
    }
}

/// Hide the console window Windows would otherwise flash for every
/// sidecar spawn (ffmpeg/ffprobe/yt-dlp are console apps; the GUI app
/// has no console of its own in release builds).
pub fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

pub async fn run_capture(
    app: &tauri::AppHandle,
    name: &str,
    args: &[&str],
) -> Result<String, String> {
    let mut cmd = Command::new(sidecar_path(app, name));
    hide_window(&mut cmd);
    if name == "yt-dlp" {
        cmd.args(yt_dlp_runtime_args(app));
    }
    let out = cmd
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
