//! Basic video editing for a draft: trim, crop/aspect, rotate/flip,
//! speed, volume/mute, brightness/contrast/saturation, fades.
//!
//! Apply renders a NEW file under app-data/edited/ via the ffmpeg
//! sidecar (the downloaded original is never overwritten) and points
//! the draft at it; the upload queue prefers `edited_path` over the
//! original. Settings persist as JSON on the draft row.

use crate::db::Db;
use crate::models::{Draft, DraftMediaInfo, VideoEditProgress};
use crate::sidecar::sidecar_path;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use tauri::{Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct EditSettings {
    pub trim_start_s: f64,
    /// None = to the end of the source.
    pub trim_end_s: Option<f64>,
    /// "original" | "9:16" | "1:1" | "4:5" | "16:9" | "free"
    pub crop_preset: String,
    pub crop_left_pct: f64,
    pub crop_right_pct: f64,
    pub crop_top_pct: f64,
    pub crop_bottom_pct: f64,
    /// Clockwise degrees: 0 | 90 | 180 | 270.
    pub rotate_deg: i64,
    pub flip_horizontal: bool,
    pub speed: f64,
    /// 0..=1.5 (1 = unchanged).
    pub volume: f64,
    pub muted: bool,
    /// ffmpeg eq ranges: brightness -1..1, contrast/saturation 0..3 (1 = unchanged).
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub fade_in: bool,
    pub fade_out: bool,
    /// Text overlays burned in at render (drawtext). Absent in
    /// settings saved before this feature — defaults to none.
    pub text_layers: Vec<TextLayer>,
}

/// One text overlay. Position is the CENTER of the text block as
/// % of the output frame; size is % of output height, so a layer
/// looks the same at any resolution. Times are output-timeline
/// seconds (0 = start of the trimmed clip, after speed).
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct TextLayer {
    pub id: String,
    pub text: String,
    /// Font family id (see font_candidates): arial, verdana, ...
    pub font_family: String,
    pub size_pct: f64,
    /// #RRGGBB
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub outline_color: String,
    /// Outline width in px at 1080p reference height (0 = none).
    pub outline_width: f64,
    pub bg_enabled: bool,
    pub bg_color: String,
    pub bg_opacity: f64,
    pub x_pct: f64,
    pub y_pct: f64,
    /// "left" | "center" | "right" (multi-line alignment)
    pub align: String,
    pub start_s: f64,
    /// None = until the end of the clip.
    pub end_s: Option<f64>,
    pub fade: bool,
}

impl Default for TextLayer {
    fn default() -> Self {
        Self {
            id: String::new(),
            text: String::new(),
            font_family: "arial".into(),
            size_pct: 6.0,
            color: "#ffffff".into(),
            bold: true,
            italic: false,
            outline_color: "#000000".into(),
            outline_width: 3.0,
            bg_enabled: false,
            bg_color: "#000000".into(),
            bg_opacity: 0.45,
            x_pct: 50.0,
            y_pct: 82.0,
            align: "center".into(),
            start_s: 0.0,
            end_s: None,
            fade: false,
        }
    }
}

impl Default for EditSettings {
    fn default() -> Self {
        Self {
            trim_start_s: 0.0,
            trim_end_s: None,
            crop_preset: "original".into(),
            crop_left_pct: 0.0,
            crop_right_pct: 0.0,
            crop_top_pct: 0.0,
            crop_bottom_pct: 0.0,
            rotate_deg: 0,
            flip_horizontal: false,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            fade_in: false,
            fade_out: false,
            text_layers: Vec::new(),
        }
    }
}

const FADE_S: f64 = 0.5;

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_nan() { lo } else { v.max(lo).min(hi) }
}

/// Font files for a family id: [regular, bold, italic, bold-italic]
/// file names per platform. Fonts are resolved from the OS at render
/// time (Windows ships all of these; Linux/macOS fall back to metric
/// cousins) — no font binaries are bundled in the repo.
fn font_file_names(family: &str) -> ([&'static str; 4], [&'static str; 4]) {
    // (windows/mac-supplemental names, linux names)
    match family {
        "verdana" => (["verdana.ttf", "verdanab.ttf", "verdanai.ttf", "verdanaz.ttf"],
                      ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
        "tahoma" => (["tahoma.ttf", "tahomabd.ttf", "tahoma.ttf", "tahomabd.ttf"],
                     ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
        "georgia" => (["georgia.ttf", "georgiab.ttf", "georgiai.ttf", "georgiaz.ttf"],
                      ["DejaVuSerif.ttf", "DejaVuSerif-Bold.ttf", "DejaVuSerif-Italic.ttf", "DejaVuSerif-BoldItalic.ttf"]),
        "times" => (["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
                    ["LiberationSerif-Regular.ttf", "LiberationSerif-Bold.ttf", "LiberationSerif-Italic.ttf", "LiberationSerif-BoldItalic.ttf"]),
        "courier" => (["cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf"],
                      ["LiberationMono-Regular.ttf", "LiberationMono-Bold.ttf", "LiberationMono-Italic.ttf", "LiberationMono-BoldItalic.ttf"]),
        "impact" => (["impact.ttf", "impact.ttf", "impact.ttf", "impact.ttf"],
                     ["DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf"]),
        "comic" => (["comic.ttf", "comicbd.ttf", "comic.ttf", "comicbd.ttf"],
                    ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
        "segoe" => (["segoeui.ttf", "segoeuib.ttf", "segoeuii.ttf", "segoeuiz.ttf"],
                    ["NotoSans-Regular.ttf", "NotoSans-Bold.ttf", "NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf"]),
        "trebuchet" => (["trebuc.ttf", "trebucbd.ttf", "trebucit.ttf", "trebucbi.ttf"],
                        ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
        "calibri" => (["calibri.ttf", "calibrib.ttf", "calibrii.ttf", "calibriz.ttf"],
                      ["Carlito-Regular.ttf", "Carlito-Bold.ttf", "Carlito-Italic.ttf", "Carlito-BoldItalic.ttf"]),
        "arial-black" => (["ariblk.ttf", "ariblk.ttf", "ariblk.ttf", "ariblk.ttf"],
                          ["DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf"]),
        "dejavu" => (["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"],
                     ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
        "noto" => (["segoeui.ttf", "segoeuib.ttf", "segoeuii.ttf", "segoeuiz.ttf"],
                   ["NotoSans-Regular.ttf", "NotoSans-Bold.ttf", "NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf"]),
        // "arial" and anything unknown
        _ => (["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"],
              ["LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf", "LiberationSans-Italic.ttf", "LiberationSans-BoldItalic.ttf"]),
    }
}

/// Candidate absolute paths for a layer's font, best first.
pub fn font_candidates(family: &str, bold: bool, italic: bool) -> Vec<std::path::PathBuf> {
    let idx = match (bold, italic) {
        (true, true) => 3,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 0,
    };
    let (win_names, linux_names) = font_file_names(family);
    let mut out: Vec<std::path::PathBuf> = Vec::new();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    // Exact style first, then regular of the same family as fallback.
    for i in [idx, 0] {
        out.push(std::path::PathBuf::from(&windir).join("Fonts").join(win_names[i]));
        out.push(std::path::PathBuf::from("/System/Library/Fonts/Supplemental").join(win_names[i]));
        out.push(std::path::PathBuf::from("/Library/Fonts").join(win_names[i]));
        for dir in [
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/truetype/liberation",
            "/usr/share/fonts/truetype/noto",
            "/usr/share/fonts/truetype/crosextra",
            "/usr/share/fonts",
        ] {
            out.push(std::path::PathBuf::from(dir).join(linux_names[i]));
        }
    }
    out.dedup();
    out
}

pub fn resolve_font(layer: &TextLayer) -> Result<std::path::PathBuf, String> {
    font_candidates(&layer.font_family, layer.bold, layer.italic)
        .into_iter()
        .find(|p| p.exists())
        .ok_or_else(|| format!(
            "font '{}' not found on this system — pick another font for the text layer",
            layer.font_family
        ))
}

/// Escape a file path for use inside an ffmpeg filtergraph argument
/// (Windows drive colons and backslashes are the classic trap).
pub fn escape_filter_path(path: &str) -> String {
    path.replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

fn hex_color(s: &str, fallback: &str) -> String {
    let t = s.trim().trim_start_matches('#');
    if t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("0x{}", t.to_uppercase())
    } else {
        fallback.into()
    }
}

/// Output frame size after crop + rotate (even dims), for scaling
/// text size/outline to the real render height.
pub fn output_dims(s: &EditSettings, src_w: i64, src_h: i64) -> (i64, i64) {
    let (mut w, mut h) = (src_w.max(2), src_h.max(2));
    match s.crop_preset.as_str() {
        "9:16" | "1:1" | "4:5" | "16:9" => {
            let r = match s.crop_preset.as_str() {
                "9:16" => 9.0 / 16.0,
                "1:1" => 1.0,
                "4:5" => 4.0 / 5.0,
                _ => 16.0 / 9.0,
            };
            w = ((src_w as f64).min(src_h as f64 * r) / 2.0).trunc() as i64 * 2;
            h = ((src_h as f64).min(src_w as f64 / r) / 2.0).trunc() as i64 * 2;
        }
        "free" => {
            let l = clamp(s.crop_left_pct, 0.0, 45.0);
            let r = clamp(s.crop_right_pct, 0.0, 45.0);
            let t = clamp(s.crop_top_pct, 0.0, 45.0);
            let b = clamp(s.crop_bottom_pct, 0.0, 45.0);
            w = (src_w as f64 * (100.0 - l - r) / 100.0 / 2.0).trunc() as i64 * 2;
            h = (src_h as f64 * (100.0 - t - b) / 100.0 / 2.0).trunc() as i64 * 2;
        }
        _ => {}
    }
    if matches!(((s.rotate_deg % 360) + 360) % 360, 90 | 270) {
        std::mem::swap(&mut w, &mut h);
    }
    (w.max(2), h.max(2))
}

/// One drawtext filter for a layer. Text itself lives in a textfile
/// (expansion=none) so user text needs zero escaping. Pure.
pub fn build_drawtext(
    layer: &TextLayer,
    fontfile: &str,
    textfile: &str,
    output_height: i64,
    out_duration_s: f64,
) -> String {
    let h = output_height.max(2) as f64;
    let fontsize = (clamp(layer.size_pct, 1.0, 40.0) / 100.0 * h).round().max(8.0);
    let borderw = (clamp(layer.outline_width, 0.0, 30.0) * h / 1080.0).round();
    let x = clamp(layer.x_pct, 0.0, 100.0) / 100.0;
    let y = clamp(layer.y_pct, 0.0, 100.0) / 100.0;
    let start = clamp(layer.start_s, 0.0, out_duration_s.max(0.0));
    let end = layer
        .end_s
        .map(|e| clamp(e, start + 0.1, out_duration_s.max(start + 0.1)))
        .unwrap_or(out_duration_s.max(start + 0.1));
    let align = match layer.align.as_str() {
        "left" => "left",
        "right" => "right",
        _ => "center",
    };
    let mut f = format!(
        "drawtext=fontfile='{}':textfile='{}':expansion=none:fontsize={:.0}:fontcolor={}:text_align={}:x='w*{:.4}-text_w/2':y='h*{:.4}-text_h/2'",
        escape_filter_path(fontfile),
        escape_filter_path(textfile),
        fontsize,
        hex_color(&layer.color, "0xFFFFFF"),
        align,
        x,
        y,
    );
    if borderw >= 1.0 {
        f.push_str(&format!(
            ":borderw={:.0}:bordercolor={}",
            borderw,
            hex_color(&layer.outline_color, "0x000000")
        ));
    }
    if layer.bg_enabled {
        f.push_str(&format!(
            ":box=1:boxcolor={}@{:.2}:boxborderw={:.0}",
            hex_color(&layer.bg_color, "0x000000"),
            clamp(layer.bg_opacity, 0.0, 1.0),
            (fontsize * 0.28).round().max(2.0),
        ));
    }
    if layer.fade {
        let d = 0.5f64.min((end - start) / 2.0).max(0.05);
        f.push_str(&format!(
            ":alpha='if(lt(t,{:.3}),(t-{:.3})/{:.3},if(gt(t,{:.3}),({:.3}-t)/{:.3},1))'",
            start + d, start, d, end - d, end, d
        ));
    }
    f.push_str(&format!(":enable='between(t,{start:.3},{end:.3})'"));
    f
}

/// Pure filtergraph builder (unit-testable): given validated settings,
/// the source duration and whether it has audio, returns
/// (video_filter, audio_filter, output_duration_s).
/// Trim is handled by input seeking (-ss/-t) in the caller, so the
/// graph itself starts at t=0 of the trimmed region.
/// `text` = resolved layers as (layer, fontfile, textfile) triples;
/// `output_height` scales font size/outline to the render.
pub fn build_filters(
    s: &EditSettings,
    source_duration_s: f64,
    has_audio: bool,
    text: &[(TextLayer, String, String)],
    output_height: i64,
) -> (String, Option<String>, f64) {
    let start = clamp(s.trim_start_s, 0.0, source_duration_s.max(0.0));
    let end = s
        .trim_end_s
        .map(|e| clamp(e, start + 0.1, source_duration_s.max(start + 0.1)))
        .unwrap_or(source_duration_s);
    let clip_s = (end - start).max(0.1);
    let speed = clamp(s.speed, 0.25, 4.0);
    let out_s = clip_s / speed;

    let mut vf: Vec<String> = Vec::new();

    // Crop (in source orientation, matching the preview overlay).
    match s.crop_preset.as_str() {
        "9:16" | "1:1" | "4:5" | "16:9" => {
            let (rw, rh) = match s.crop_preset.as_str() {
                "9:16" => (9.0, 16.0),
                "1:1" => (1.0, 1.0),
                "4:5" => (4.0, 5.0),
                _ => (16.0, 9.0),
            };
            let r = rw / rh;
            // Center crop to the aspect; trunc to even dims for yuv420p.
            vf.push(format!(
                "crop='trunc(min(iw,ih*{r:.6})/2)*2':'trunc(min(ih,iw/{r:.6})/2)*2'"
            ));
        }
        "free" => {
            let l = clamp(s.crop_left_pct, 0.0, 45.0);
            let r = clamp(s.crop_right_pct, 0.0, 45.0);
            let t = clamp(s.crop_top_pct, 0.0, 45.0);
            let b = clamp(s.crop_bottom_pct, 0.0, 45.0);
            if l + r > 0.0 || t + b > 0.0 {
                vf.push(format!(
                    "crop='trunc(iw*{:.6}/2)*2':'trunc(ih*{:.6}/2)*2':'trunc(iw*{:.6}/2)*2':'trunc(ih*{:.6}/2)*2'",
                    (100.0 - l - r) / 100.0,
                    (100.0 - t - b) / 100.0,
                    l / 100.0,
                    t / 100.0,
                ));
            }
        }
        _ => {}
    }

    // Rotate / flip. transpose: 1 = 90° clockwise, 2 = 90° counter-clockwise.
    match ((s.rotate_deg % 360) + 360) % 360 {
        90 => vf.push("transpose=1".into()),
        180 => vf.push("hflip,vflip".into()),
        270 => vf.push("transpose=2".into()),
        _ => {}
    }
    if s.flip_horizontal {
        vf.push("hflip".into());
    }

    // Colour. eq is a no-op at defaults; only add when changed.
    let brightness = clamp(s.brightness, -1.0, 1.0);
    let contrast = clamp(s.contrast, 0.0, 3.0);
    let saturation = clamp(s.saturation, 0.0, 3.0);
    if brightness.abs() > 0.001 || (contrast - 1.0).abs() > 0.001 || (saturation - 1.0).abs() > 0.001 {
        vf.push(format!(
            "eq=brightness={brightness:.3}:contrast={contrast:.3}:saturation={saturation:.3}"
        ));
    }

    // Fades operate on output timeline (after speed), so they come
    // after setpts below; collect and append in order.
    let mut fades: Vec<String> = Vec::new();
    if s.fade_in {
        fades.push(format!("fade=t=in:st=0:d={FADE_S}"));
    }
    if s.fade_out && out_s > FADE_S {
        fades.push(format!("fade=t=out:st={:.3}:d={FADE_S}", out_s - FADE_S));
    }

    // Guarantee even dimensions for libx264/yuv420p whatever came before.
    vf.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
    if (speed - 1.0).abs() > 0.001 {
        vf.push(format!("setpts=PTS/{speed:.4}"));
    }
    // Text overlays on the output timeline (after trim+speed), so
    // layer start/end are seconds into the finished clip.
    for (layer, fontfile, textfile) in text {
        if !layer.text.trim().is_empty() {
            vf.push(build_drawtext(layer, fontfile, textfile, output_height, out_s));
        }
    }
    vf.extend(fades);

    let af = if has_audio {
        let mut chain: Vec<String> = Vec::new();
        if (speed - 1.0).abs() > 0.001 {
            // atempo accepts 0.5..=100 per stage in modern ffmpeg;
            // chain anyway so any build handles 0.25x..4x.
            let mut remaining = speed;
            while remaining > 2.0 {
                chain.push("atempo=2.0".into());
                remaining /= 2.0;
            }
            while remaining < 0.5 {
                chain.push("atempo=0.5".into());
                remaining /= 0.5;
            }
            chain.push(format!("atempo={remaining:.4}"));
        }
        let volume = if s.muted { 0.0 } else { clamp(s.volume, 0.0, 1.5) };
        if (volume - 1.0).abs() > 0.001 {
            chain.push(format!("volume={volume:.3}"));
        }
        if s.fade_in {
            chain.push(format!("afade=t=in:st=0:d={FADE_S}"));
        }
        if s.fade_out && out_s > FADE_S {
            chain.push(format!("afade=t=out:st={:.3}:d={FADE_S}", out_s - FADE_S));
        }
        if chain.is_empty() {
            chain.push("anull".into());
        }
        Some(chain.join(","))
    } else {
        None
    };

    (vf.join(","), af, out_s)
}

pub(crate) struct Probe {
    pub duration_s: f64,
    /// Stored pixel dimensions (before rotation metadata).
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub has_audio: bool,
    /// Rotation metadata, degrees clockwise (0 when absent).
    pub rotation: i64,
}

impl Probe {
    /// Dimensions as displayed once rotation metadata is applied.
    /// A phone-shot vertical clip is often stored 1920x1080 with
    /// rotation=90; players that ignore the metadata (and remuxes
    /// that drop it) show/upload it landscape — the exact failure
    /// behind a Short landing as a regular landscape video.
    pub fn display_dims(&self) -> (Option<i64>, Option<i64>) {
        display_dims(self.width, self.height, self.rotation)
    }
}

pub fn display_dims(w: Option<i64>, h: Option<i64>, rotation: i64) -> (Option<i64>, Option<i64>) {
    if ((rotation % 180) + 180) % 180 != 0 {
        (h, w)
    } else {
        (w, h)
    }
}

/// Why a file would not be classified as a Short by YouTube
/// (landscape aspect or longer than 3 minutes), if applicable.
pub fn shorts_issue(kind: &str, width: Option<i64>, height: Option<i64>, duration_s: f64) -> Option<String> {
    if kind != "short" {
        return None;
    }
    let mut issues = Vec::new();
    if let (Some(w), Some(h)) = (width, height) {
        if w > h {
            issues.push(format!("landscape {w}x{h}"));
        }
    }
    if duration_s > 180.5 {
        issues.push(format!("{:.0}s long (Shorts max 3:00)", duration_s));
    }
    if issues.is_empty() {
        None
    } else {
        Some(format!("Not Shorts format: {}", issues.join(", ")))
    }
}

pub(crate) async fn probe(app: &tauri::AppHandle, path: &str) -> Result<Probe, String> {
    let out = crate::sidecar::run_capture(
        app,
        "ffprobe",
        &[
            "-v", "error",
            "-show_entries",
            "format=duration:stream=codec_type,width,height:stream_tags=rotate:stream_side_data=rotation",
            "-of", "json",
            path,
        ],
    )
    .await?;
    let v: serde_json::Value =
        serde_json::from_str(&out).map_err(|e| format!("ffprobe returned invalid JSON: {e}"))?;
    let duration_s = v["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);
    let mut width = None;
    let mut height = None;
    let mut has_audio = false;
    let mut rotation: i64 = 0;
    if let Some(streams) = v["streams"].as_array() {
        for st in streams {
            match st["codec_type"].as_str() {
                Some("video") if width.is_none() => {
                    width = st["width"].as_i64();
                    height = st["height"].as_i64();
                    // Display-matrix side data (modern) or legacy tag.
                    // ffprobe reports side-data rotation counter-clockwise
                    // (e.g. -90 for a clip that must rotate 90 CW to view).
                    if let Some(list) = st["side_data_list"].as_array() {
                        for sd in list {
                            if let Some(r) = sd["rotation"].as_i64() {
                                rotation = -r;
                            }
                        }
                    }
                    if rotation == 0 {
                        if let Some(r) = st["tags"]["rotate"].as_str().and_then(|t| t.parse::<i64>().ok()) {
                            rotation = r;
                        }
                    }
                }
                Some("audio") => has_audio = true,
                _ => {}
            }
        }
    }
    rotation = ((rotation % 360) + 360) % 360;
    Ok(Probe { duration_s, width, height, has_audio, rotation })
}

fn preview_url_for(path: &str) -> String {
    format!(
        "http://127.0.0.1:{}/file?path={}",
        crate::media_server::PORT,
        urlencoding::encode(path)
    )
}

/// Source file + probe info for the editor preview of one draft.
#[tauri::command]
pub async fn draft_media_info(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    draft_id: i64,
) -> Result<DraftMediaInfo, String> {
    let (source_path, edited_path, kind): (Option<String>, Option<String>, String) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT v.local_path, d.edited_path, v.kind FROM drafts d
             JOIN videos v ON v.id=d.video_id WHERE d.id=?1",
            [draft_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?
    };
    let mut duration_s = None;
    let mut width = None;
    let mut height = None;
    let mut has_audio = false;
    let mut rotation = 0;
    if let Some(p) = &source_path {
        if std::path::Path::new(p).exists() {
            let pr = probe(&app, p).await?;
            duration_s = if pr.duration_s > 0.0 { Some(pr.duration_s) } else { None };
            (width, height) = pr.display_dims();
            has_audio = pr.has_audio;
            rotation = pr.rotation;
        }
    }
    // Probe the file that will actually upload (edited wins).
    let upload_path = edited_path.clone().filter(|p| std::path::Path::new(p).exists())
        .or_else(|| source_path.clone());
    let (mut upload_width, mut upload_height, mut upload_duration_s) = (width, height, duration_s);
    if let Some(p) = &upload_path {
        if Some(p) != source_path.as_ref() && std::path::Path::new(p).exists() {
            if let Ok(pr) = probe(&app, p).await {
                (upload_width, upload_height) = pr.display_dims();
                upload_duration_s = if pr.duration_s > 0.0 { Some(pr.duration_s) } else { None };
            }
        }
    }
    let issue = shorts_issue(&kind, upload_width, upload_height, upload_duration_s.unwrap_or(0.0));
    Ok(DraftMediaInfo {
        preview_url: source_path.as_deref().map(preview_url_for),
        edited_preview_url: edited_path.as_deref().map(preview_url_for),
        source_path,
        edited_path,
        duration_s,
        width,
        height,
        has_audio,
        kind,
        rotation,
        upload_width,
        upload_height,
        upload_duration_s,
        shorts_issue: issue,
    })
}

/// Detect black pillarbox/letterbox bars via cropdetect over a few
/// frames. Returns the largest-area crop (bars are constant; dark
/// scenes only shrink the box), or None when no significant bars.
async fn detect_bars(app: &tauri::AppHandle, path: &str, duration_s: f64) -> Option<(i64, i64, i64, i64)> {
    let mid = (duration_s / 2.0).max(0.0);
    let mut cmd = tokio::process::Command::new(sidecar_path(app, "ffmpeg"));
    crate::sidecar::hide_window(&mut cmd);
    let out = cmd
        .args([
            "-ss", &format!("{mid:.2}"), "-i", path,
            "-vf", "cropdetect=limit=24:round=2:reset=0",
            "-frames:v", "30", "-f", "null", "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let mut best: Option<(i64, i64, i64, i64)> = None;
    for token in text.split_whitespace() {
        if let Some(crop) = token.strip_prefix("crop=") {
            let parts: Vec<i64> = crop.split(':').filter_map(|n| n.parse().ok()).collect();
            if parts.len() == 4 && parts[0] > 0 && parts[1] > 0 {
                let area = parts[0] * parts[1];
                if best.map(|b| area > b.0 * b.1).unwrap_or(true) {
                    best = Some((parts[0], parts[1], parts[2], parts[3]));
                }
            }
        }
    }
    best
}

/// Filtergraph that turns a landscape/too-long file into a Short:
/// crop detected black bars first; if still landscape, center-crop
/// to 9:16. Square/vertical results are left as-is. Pure + testable.
pub fn build_shorts_filter(
    display_w: i64,
    display_h: i64,
    bars: Option<(i64, i64, i64, i64)>,
) -> String {
    let mut vf: Vec<String> = Vec::new();
    let (mut w, mut h) = (display_w, display_h);
    if let Some((cw, ch, cx, cy)) = bars {
        // Only trust the detection when it removes real bars (>3% of
        // a dimension) and stays inside the frame.
        let removes = cw < display_w * 97 / 100 || ch < display_h * 97 / 100;
        if removes && cx >= 0 && cy >= 0 && cx + cw <= display_w + 2 && cy + ch <= display_h + 2 {
            vf.push(format!("crop={}:{}:{}:{}", cw / 2 * 2, ch / 2 * 2, cx / 2 * 2, cy / 2 * 2));
            w = cw;
            h = ch;
        }
    }
    if w > h {
        // Center-crop to 9:16 (full height).
        vf.push("crop='trunc(min(iw,ih*0.562500)/2)*2':'trunc(ih/2)*2'".into());
    }
    vf.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
    vf.join(",")
}

/// If this draft is a Short whose upload file is landscape or over
/// 3 minutes, render a normalized 9:16 (<=3:00) copy into edited/
/// and point the draft at it. Returns a human note when it acted.
/// Regular videos and already-valid Shorts are untouched. The
/// original download is never overwritten.
pub async fn ensure_shorts_format(
    app: &tauri::AppHandle,
    db: &Db,
    draft_id: i64,
) -> Result<Option<String>, String> {
    let (kind, edited_path, local_path): (String, Option<String>, Option<String>) = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT v.kind, d.edited_path, v.local_path FROM drafts d
             JOIN videos v ON v.id=d.video_id WHERE d.id=?1",
            [draft_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?
    };
    if kind != "short" {
        return Ok(None);
    }
    let source = edited_path
        .filter(|p| std::path::Path::new(p).exists())
        .or(local_path)
        .ok_or("download the video before posting it")?;
    let pr = probe(app, &source).await?;
    let (dw, dh) = pr.display_dims();
    let (Some(dw), Some(dh)) = (dw, dh) else {
        return Ok(None);
    };
    if shorts_issue(&kind, Some(dw), Some(dh), pr.duration_s).is_none() && pr.rotation == 0 {
        return Ok(None);
    }
    let bars = if dw > dh { detect_bars(app, &source, pr.duration_s).await } else { None };
    let vf = build_shorts_filter(dw, dh, bars);
    let too_long = pr.duration_s > 180.5;

    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("edited");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("draft-{draft_id}.shorts.mp4"));
    let out = dir.join(format!("draft-{draft_id}.mp4"));

    let mut args: Vec<String> = vec!["-y".into()];
    if too_long {
        args.extend(["-t".into(), "180".into()]);
    }
    // ffmpeg autorotates on decode, so rotation metadata is baked
    // into pixels and stripped from the output.
    args.extend(["-i".into(), source.clone(), "-map".into(), "0:v:0".into()]);
    if pr.has_audio {
        args.extend(["-map".into(), "0:a:0".into()]);
    }
    args.extend(["-vf".into(), vf]);
    args.extend([
        "-c:v".into(), "libx264".into(),
        "-crf".into(), "18".into(),
        "-preset".into(), "medium".into(),
        "-pix_fmt".into(), "yuv420p".into(),
    ]);
    if pr.has_audio {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
    } else {
        args.push("-an".into());
    }
    args.extend([
        "-movflags".into(), "+faststart".into(),
        "-progress".into(), "pipe:1".into(),
        "-nostats".into(),
        tmp.to_string_lossy().into_owned(),
    ]);

    emit(app, draft_id, 0.0, "rendering", None);
    let mut cmd = tokio::process::Command::new(sidecar_path(app, "ffmpeg"));
    crate::sidecar::hide_window(&mut cmd);
    let mut child = cmd
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start ffmpeg: {e}"))?;
    if let Some(stdout) = child.stdout.take() {
        let app2 = app.clone();
        let total = pr.duration_s.min(180.0);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(v) = line.strip_prefix("out_time_ms=") {
                    if let Ok(us) = v.trim().parse::<f64>() {
                        let pct = if total > 0.0 {
                            (us / 1_000_000.0 / total * 100.0).clamp(0.0, 99.0)
                        } else { 0.0 };
                        emit(&app2, draft_id, pct, "rendering", None);
                    }
                }
            }
        });
    }
    let stderr_task = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text).await;
            text
        })
    });
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_text = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    if !status.success() || !tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
        let detail = stderr_text.lines().rev().find(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg conversion failed").trim().to_string();
        emit(app, draft_id, 0.0, "failed", Some(detail.clone()));
        return Err(format!("could not convert to Shorts format: {detail}"));
    }
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.execute(
            "UPDATE drafts SET edited_path=?1, updated_at=datetime('now') WHERE id=?2",
            params![out.to_string_lossy(), draft_id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit(app, draft_id, 100.0, "done", None);
    let mut note = format!("Converted to Shorts format (was {dw}x{dh}");
    if too_long {
        note.push_str(&format!(", {:.0}s trimmed to 3:00", pr.duration_s));
    }
    note.push(')');
    Ok(Some(note))
}

/// One-click "Convert to 9:16" from the Editor.
#[tauri::command]
pub async fn convert_draft_to_shorts(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    draft_id: i64,
) -> Result<Draft, String> {
    ensure_shorts_format(&app, &db, draft_id).await?;
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::commands::drafts::draft_row(&conn, draft_id)
}

fn emit(app: &tauri::AppHandle, draft_id: i64, percent: f64, status: &str, error: Option<String>) {
    let _ = app.emit(
        "video-edit-progress",
        VideoEditProgress {
            draft_id,
            percent,
            status: status.into(),
            error,
        },
    );
}

/// Render the edit with ffmpeg to app-data/edited/draft-<id>.mp4 and
/// point the draft at it. Original file is never touched.
#[tauri::command]
pub async fn apply_video_edit(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    draft_id: i64,
    settings: serde_json::Value,
) -> Result<Draft, String> {
    let settings: EditSettings = serde_json::from_value(settings.clone())
        .map_err(|e| format!("invalid edit settings: {e}"))?;

    let source: Option<String> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.query_row(
            "SELECT v.local_path FROM drafts d JOIN videos v ON v.id=d.video_id WHERE d.id=?1",
            [draft_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?
    };
    let source = source.ok_or("download the video before editing it")?;
    if !std::path::Path::new(&source).exists() {
        return Err("the downloaded source file is missing — download it again".into());
    }

    let pr = probe(&app, &source).await?;
    if pr.duration_s <= 0.0 {
        return Err("could not read the source video duration".into());
    }
    let start = clamp(settings.trim_start_s, 0.0, pr.duration_s);
    let end = settings
        .trim_end_s
        .map(|e| clamp(e, start + 0.1, pr.duration_s))
        .unwrap_or(pr.duration_s);
    if end - start < 0.1 {
        return Err("trim region is too short".into());
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("edited");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // Resolve text layers: font file from the OS, text into a temp
    // textfile (drawtext expansion=none — no escaping of user text).
    let (src_w, src_h) = pr.display_dims();
    let (_, out_h) = output_dims(&settings, src_w.unwrap_or(1080), src_h.unwrap_or(1080));
    let mut text_resolved: Vec<(TextLayer, String, String)> = Vec::new();
    let mut text_files: Vec<std::path::PathBuf> = Vec::new();
    for (i, layer) in settings.text_layers.iter().enumerate() {
        if layer.text.trim().is_empty() {
            continue;
        }
        let font = resolve_font(layer)?;
        let tf = dir.join(format!("draft-{draft_id}-text-{i}.txt"));
        std::fs::write(&tf, &layer.text).map_err(|e| e.to_string())?;
        text_files.push(tf.clone());
        text_resolved.push((
            layer.clone(),
            font.to_string_lossy().into_owned(),
            tf.to_string_lossy().into_owned(),
        ));
    }
    let (vf, af, out_s) = build_filters(&settings, pr.duration_s, pr.has_audio, &text_resolved, out_h);
    // Render to a temp name, then rename over the previous edit so a
    // failed render never destroys the last good one.
    let tmp = dir.join(format!("draft-{draft_id}.rendering.mp4"));
    let out = dir.join(format!("draft-{draft_id}.mp4"));

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-ss".into(), format!("{start:.3}"),
        // -t must be an INPUT option: as an output option it compares
        // against post-setpts timestamps and breaks speed changes.
        "-t".into(), format!("{:.3}", end - start),
        "-i".into(), source.clone(),
        "-map".into(), "0:v:0".into(),
    ];
    if pr.has_audio {
        args.push("-map".into());
        args.push("0:a:0".into());
    }
    args.push("-vf".into());
    args.push(vf);
    if let Some(af) = &af {
        args.push("-af".into());
        args.push(af.clone());
    }
    args.extend([
        "-c:v".into(), "libx264".into(),
        "-crf".into(), "18".into(),
        "-preset".into(), "medium".into(),
        "-pix_fmt".into(), "yuv420p".into(),
    ]);
    if pr.has_audio {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
    } else {
        args.push("-an".into());
    }
    args.extend([
        "-movflags".into(), "+faststart".into(),
        "-progress".into(), "pipe:1".into(),
        "-nostats".into(),
        tmp.to_string_lossy().into_owned(),
    ]);

    emit(&app, draft_id, 0.0, "rendering", None);
    let mut cmd = tokio::process::Command::new(sidecar_path(&app, "ffmpeg"));
    crate::sidecar::hide_window(&mut cmd);
    let mut child = cmd
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start ffmpeg: {e} (did you run npm run fetch-sidecars?)"))?;

    if let Some(stdout) = child.stdout.take() {
        let app2 = app.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // -progress emits key=value lines; out_time_ms is µs.
                if let Some(v) = line.strip_prefix("out_time_ms=") {
                    if let Ok(us) = v.trim().parse::<f64>() {
                        let pct = if out_s > 0.0 {
                            (us / 1_000_000.0 / out_s * 100.0).clamp(0.0, 99.0)
                        } else {
                            0.0
                        };
                        emit(&app2, draft_id, pct, "rendering", None);
                    }
                }
            }
        });
    }
    let stderr_task = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text).await;
            text
        })
    });
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_text = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    for tf in &text_files {
        let _ = std::fs::remove_file(tf);
    }
    if !status.success() || !tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
        let detail = stderr_text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg render failed")
            .trim()
            .to_string();
        emit(&app, draft_id, 0.0, "failed", Some(detail.clone()));
        return Err(format!("video edit failed: {detail}"));
    }
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;

    let draft = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        conn.execute(
            "UPDATE drafts SET edited_path=?1, edit_json=?2,
                    trim_start_s=?3, trim_end_s=?4, updated_at=datetime('now')
             WHERE id=?5",
            params![
                out.to_string_lossy(),
                settings_json(&settings),
                start,
                end,
                draft_id
            ],
        )
        .map_err(|e| e.to_string())?;
        crate::commands::drafts::draft_row(&conn, draft_id)?
    };
    emit(&app, draft_id, 100.0, "done", None);
    Ok(draft)
}

fn settings_json(s: &EditSettings) -> String {
    serde_json::json!({
        "trimStartS": s.trim_start_s,
        "trimEndS": s.trim_end_s,
        "cropPreset": s.crop_preset,
        "cropLeftPct": s.crop_left_pct,
        "cropRightPct": s.crop_right_pct,
        "cropTopPct": s.crop_top_pct,
        "cropBottomPct": s.crop_bottom_pct,
        "rotateDeg": s.rotate_deg,
        "flipHorizontal": s.flip_horizontal,
        "speed": s.speed,
        "volume": s.volume,
        "muted": s.muted,
        "brightness": s.brightness,
        "contrast": s.contrast,
        "saturation": s.saturation,
        "fadeIn": s.fade_in,
        "fadeOut": s.fade_out,
        "textLayers": serde_json::to_value(&s.text_layers).unwrap_or_else(|_| serde_json::json!([])),
    })
    .to_string()
}

/// Drop the edited render; uploads use the original again.
#[tauri::command]
pub fn reset_video_edit(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    draft_id: i64,
) -> Result<Draft, String> {
    let edited: Option<String> = {
        let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
        let edited: Option<String> = conn
            .query_row("SELECT edited_path FROM drafts WHERE id=?1", [draft_id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE drafts SET edited_path=NULL, edit_json=NULL,
                    trim_start_s=NULL, trim_end_s=NULL, updated_at=datetime('now')
             WHERE id=?1",
            [draft_id],
        )
        .map_err(|e| e.to_string())?;
        edited
    };
    // Only delete inside our own edited/ dir.
    if let (Some(path), Ok(data_dir)) = (edited, app.path().app_data_dir()) {
        if std::path::Path::new(&path).starts_with(data_dir.join("edited")) {
            let _ = std::fs::remove_file(&path);
        }
    }
    let conn = db.0.lock().map_err(|_| "db lock poisoned")?;
    crate::commands::drafts::draft_row(&conn, draft_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_passthrough_with_even_scale() {
        let (vf, af, out) = build_filters(&EditSettings::default(), 60.0, true, &[], 1080);
        assert_eq!(vf, "scale=trunc(iw/2)*2:trunc(ih/2)*2");
        assert_eq!(af.as_deref(), Some("anull"));
        assert_eq!(out, 60.0);
    }

    #[test]
    fn full_edit_graph() {
        let s = EditSettings {
            trim_start_s: 5.0,
            trim_end_s: Some(25.0),
            crop_preset: "9:16".into(),
            rotate_deg: 90,
            flip_horizontal: true,
            speed: 2.0,
            volume: 0.5,
            brightness: 0.1,
            contrast: 1.2,
            saturation: 0.8,
            fade_in: true,
            fade_out: true,
            ..Default::default()
        };
        let (vf, af, out) = build_filters(&s, 60.0, true, &[], 1080);
        assert_eq!(out, 10.0);
        assert!(vf.contains("crop='trunc(min(iw,ih*0.562500)/2)*2'"));
        assert!(vf.contains("transpose=1,hflip"));
        assert!(vf.contains("eq=brightness=0.100:contrast=1.200:saturation=0.800"));
        assert!(vf.contains("setpts=PTS/2.0000"));
        assert!(vf.contains("fade=t=in:st=0:d=0.5"));
        assert!(vf.contains("fade=t=out:st=9.500:d=0.5"));
        let af = af.unwrap();
        assert!(af.contains("atempo=2.0000"));
        assert!(af.contains("volume=0.500"));
        assert!(af.contains("afade=t=out:st=9.500:d=0.5"));
    }

    #[test]
    fn shorts_format_checks() {
        assert!(shorts_issue("short", Some(1080), Some(1920), 59.0).is_none());
        assert!(shorts_issue("short", Some(1080), Some(1080), 59.0).is_none()); // square ok
        assert!(shorts_issue("short", Some(1920), Some(1080), 59.0).is_some()); // landscape
        assert!(shorts_issue("short", Some(1080), Some(1920), 240.0).is_some()); // too long
        assert!(shorts_issue("video", Some(1920), Some(1080), 600.0).is_none()); // regular untouched
        assert_eq!(display_dims(Some(1920), Some(1080), 90), (Some(1080), Some(1920)));
        assert_eq!(display_dims(Some(1920), Some(1080), 180), (Some(1920), Some(1080)));
        assert_eq!(display_dims(Some(1920), Some(1080), 270), (Some(1080), Some(1920)));
    }

    #[test]
    fn shorts_filter_pillarbox_and_center_crop() {
        // Pillarboxed vertical content: bars cropped, no 9:16 crop after.
        let vf = build_shorts_filter(1920, 1080, Some((606, 1080, 656, 0)));
        assert_eq!(vf, "crop=606:1080:656:0,scale=trunc(iw/2)*2:trunc(ih/2)*2");
        // Full-frame landscape: center-crop to 9:16.
        let vf = build_shorts_filter(1920, 1080, None);
        assert!(vf.starts_with("crop='trunc(min(iw,ih*0.562500)/2)*2'"));
        // Bogus tiny detection ignored.
        let vf = build_shorts_filter(1920, 1080, Some((1918, 1078, 0, 0)));
        assert!(vf.starts_with("crop='trunc"));
        // Vertical (rotation bake only): just even scale.
        assert_eq!(build_shorts_filter(1080, 1920, None), "scale=trunc(iw/2)*2:trunc(ih/2)*2");
    }

    #[test]
    fn no_audio_and_slow_speed() {
        let s = EditSettings { speed: 0.5, muted: true, ..Default::default() };
        let (_, af, out) = build_filters(&s, 30.0, false, &[], 1080);
        assert!(af.is_none());
        assert_eq!(out, 60.0);
        let s = EditSettings { speed: 0.25, ..Default::default() };
        let (_, af, _) = build_filters(&s, 30.0, true, &[], 1080);
        assert_eq!(af.as_deref(), Some("atempo=0.5,atempo=0.5000"));
    }

    #[test]
    fn drawtext_layer_graph() {
        let layer = TextLayer {
            text: "Link in comments!".into(),
            size_pct: 6.0,
            color: "#a3e635".into(),
            outline_width: 3.0,
            bg_enabled: true,
            bg_opacity: 0.45,
            x_pct: 50.0,
            y_pct: 82.0,
            start_s: 1.0,
            end_s: Some(5.0),
            fade: true,
            ..Default::default()
        };
        let f = build_drawtext(&layer, "C:\\Windows\\Fonts\\arialbd.ttf", "C:\\data\\t.txt", 1920, 10.0);
        assert!(f.contains("fontfile='C\\:/Windows/Fonts/arialbd.ttf'"), "{f}");
        assert!(f.contains("textfile='C\\:/data/t.txt'"), "{f}");
        assert!(f.contains("expansion=none"));
        assert!(f.contains("fontsize=115"), "{f}"); // 6% of 1920
        assert!(f.contains("fontcolor=0xA3E635"));
        assert!(f.contains("borderw=5"), "{f}"); // 3px @1080 -> 5 @1920
        assert!(f.contains("box=1:boxcolor=0x000000@0.45"));
        assert!(f.contains("x='w*0.5000-text_w/2'"));
        assert!(f.contains("y='h*0.8200-text_h/2'"));
        assert!(f.contains("enable='between(t,1.000,5.000)'"));
        assert!(f.contains("alpha='if(lt(t,1.500)"), "{f}");
    }

    #[test]
    fn text_layers_in_filtergraph_and_old_json() {
        // Settings JSON saved before text layers existed still parses.
        let old: EditSettings = serde_json::from_str("{\"trimStartS\":2}").unwrap();
        assert!(old.text_layers.is_empty());
        assert_eq!(old.trim_start_s, 2.0);
        let layer = TextLayer { text: "Hi".into(), ..Default::default() };
        let s = EditSettings { text_layers: vec![layer.clone()], ..Default::default() };
        let resolved = vec![(layer, "/fonts/arial.ttf".into(), "/tmp/t.txt".into())];
        let (vf, _, _) = build_filters(&s, 30.0, true, &resolved, 1080);
        assert!(vf.contains("drawtext="), "{vf}");
        // Empty layers are skipped.
        let empty = TextLayer { text: "  ".into(), ..Default::default() };
        let resolved = vec![(empty, "/f.ttf".into(), "/tmp/t.txt".into())];
        let (vf, _, _) = build_filters(&s, 30.0, true, &resolved, 1080);
        assert!(!vf.contains("drawtext="), "{vf}");
    }

    #[test]
    fn output_dims_crop_and_rotate() {
        let s = EditSettings { crop_preset: "9:16".into(), ..Default::default() };
        assert_eq!(output_dims(&s, 1920, 1080), (606, 1080));
        let s = EditSettings { rotate_deg: 90, ..Default::default() };
        assert_eq!(output_dims(&s, 1920, 1080), (1080, 1920));
        assert_eq!(escape_filter_path("C:\\a b\\f.ttf"), "C\\:/a b/f.ttf");
    }
}
