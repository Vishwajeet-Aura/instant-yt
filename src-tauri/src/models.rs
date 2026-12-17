use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: i64,
    pub yt_channel_id: String,
    pub handle: Option<String>,
    pub title: String,
    pub avatar_url: Option<String>,
    pub video_count: i64,
    pub short_count: i64,
    pub added_at: String,
    /// 'youtube' | 'instagram' | 'local'
    pub platform: String,
}

/// Streamed to the UI while an Instagram source fetch runs.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IgIngestProgress {
    pub channel_id: i64,
    /// Videos now in the Library for this channel.
    pub fetched: i64,
    /// running | done | cancelled | failed
    pub status: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: i64,
    pub channel_id: i64,
    pub yt_video_id: String,
    pub kind: String,
    pub title: String,
    pub duration_s: Option<f64>,
    pub view_count: Option<i64>,
    pub published_at: Option<String>,
    pub thumb_url: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub state: String,
    pub local_path: Option<String>,
    pub source_url: String,
    /// Display dimensions of the downloaded file (rotation applied);
    /// null until downloaded/probed.
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// 'youtube' | 'instagram' | 'local'
    pub platform: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub id: i64,
    pub video_id: i64,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub thumb_path: Option<String>,
    pub trim_start_s: Option<f64>,
    pub trim_end_s: Option<f64>,
    pub privacy: String,
    pub category_id: String,
    pub made_for_kids: bool,
    pub updated_at: String,
    /// JSON of the last applied video-edit settings (null = unedited).
    pub edit_json: Option<String>,
    /// Rendered edited file; uploads use this instead of the original.
    pub edited_path: Option<String>,
    /// Per-draft auto-comment override; null/empty = Settings template.
    pub comment_text: Option<String>,
    /// Destination channel ids this draft posts to (multi-select).
    /// Empty = fall back to the default destination at queue time.
    #[serde(default)]
    pub destination_ids: Vec<i64>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: i64,
    pub draft_id: i64,
    pub video_title: String,
    pub scheduled_at: Option<String>,
    pub status: String,
    pub attempts: i64,
    pub yt_video_id: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub note: Option<String>,
    /// Auto-comment outcome: null (not attempted/skipped) |
    /// "posted" | "failed". Pinning is not in the YouTube API, so a
    /// posted comment still needs a manual pin in Studio.
    /// Destination this row uploads to (snapshot title/avatar so the
    /// row still reads correctly after the destination is removed).
    pub destination_id: Option<i64>,
    pub destination_title: Option<String>,
    pub destination_avatar_url: Option<String>,
    pub comment_id: Option<String>,
    pub comment_status: Option<String>,
    pub comment_error: Option<String>,
}

/// One entry of a bulk enqueue: a draft plus its (optional) schedule.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BulkEnqueueItem {
    pub draft_id: i64,
    pub scheduled_at: Option<String>,
    /// Destinations for this draft; empty = draft's own selection,
    /// then the default destination.
    #[serde(default)]
    pub destination_ids: Vec<i64>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BulkSkip {
    pub draft_id: i64,
    pub title: String,
    pub reason: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BulkEnqueueResult {
    pub queued: Vec<QueueItem>,
    pub skipped: Vec<BulkSkip>,
}

/// Daily-cap snapshot so the UI can warn before a bulk post.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QueueStats {
    pub uploads_per_day: i64,
    pub done_today: i64,
    /// Queued items waiting to upload (scheduled ones upload immediately
    /// too now — YouTube holds them private until publishAt).
    pub due_queued: i64,
    /// Queued items with a future publish time (not yet uploaded).
    pub scheduled_queued: i64,
    /// Uploaded items YouTube is holding private until their publish time.
    pub scheduled_on_youtube: i64,
}

/// A connected destination channel. Refresh tokens live in the OS
/// credential store keyed by yt_channel_id, never in the DB.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub id: i64,
    pub yt_channel_id: String,
    pub handle: Option<String>,
    pub title: String,
    pub avatar_url: Option<String>,
    pub is_default: bool,
    /// This channel's token was granted youtube.force-ssl, so
    /// auto-comments can post on it.
    pub comment_scope_granted: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub uploads_per_day: i64,
    pub download_quality: String,
    /// Post a product-links comment automatically after each upload.
    pub auto_comment_enabled: bool,
    /// Template with {links} (and {title}) placeholders.
    pub auto_comment_template: String,
    /// Whether the connected token was granted youtube.force-ssl
    /// (required to post comments). Read-only from the UI's side:
    /// set at connect time from Google's granted-scope response.
    pub comment_scope_granted: bool,
    /// Browser cookies: required for Instagram; YouTube uses them only
    /// as last-resort retry after cookieless 403s.
    /// "none" | "chrome" | "edge" | "firefox". Signed-in cookies stop
    /// most 403 throttling on bulk downloads.
    pub cookies_browser: String,
    /// Pause between videos in a bulk download (seconds, jittered in
    /// the UI) so a batch doesn't look like a bot to YouTube.
    pub bulk_delay_secs: i64,
    /// Check GitHub Releases for a newer version on startup.
    pub auto_update_check: bool,
    /// Version the user chose to skip ("" = none); manual checks ignore it.
    pub skipped_update_version: String,
    pub oauth_client_id: String,
    pub oauth_client_secret: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            uploads_per_day: 20,
            download_quality: "h264".into(),
            auto_comment_enabled: true,
            auto_comment_template: "\u{1F6D2} Product link:\n{links}".into(),
            comment_scope_granted: false,
            cookies_browser: "none".into(),
            bulk_delay_secs: 3,
            auto_update_check: true,
            skipped_update_version: String::new(),
            oauth_client_id: String::new(),
            oauth_client_secret: String::new(),
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub video_id: i64,
    pub percent: f64,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UploadProgress {
    pub queue_id: i64,
    pub draft_id: i64,
    pub title: String,
    pub sent_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bps: f64,
    pub eta_seconds: Option<f64>,
    /// "uploading" | "done" | "failed"
    pub status: String,
    /// True when this upload carries a future publishAt (scheduled),
    /// so the UI can flash "Scheduled on YouTube" instead of "Posted".
    pub scheduled: bool,
    pub destination_id: Option<i64>,
    pub destination_title: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VideoEditProgress {
    pub draft_id: i64,
    pub percent: f64,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DraftMediaInfo {
    pub source_path: Option<String>,
    pub preview_url: Option<String>,
    pub edited_path: Option<String>,
    pub edited_preview_url: Option<String>,
    pub duration_s: Option<f64>,
    /// Display dimensions (rotation metadata applied).
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub has_audio: bool,
    /// Source video kind: "video" | "short".
    pub kind: String,
    /// Rotation metadata on the source file, degrees clockwise.
    pub rotation: i64,
    /// Dimensions/duration of the file that will actually upload
    /// (edited render if present, else the download).
    pub upload_width: Option<i64>,
    pub upload_height: Option<i64>,
    pub upload_duration_s: Option<f64>,
    /// Why this draft would NOT land as a Short (landscape / >3 min),
    /// null when fine or not a Short.
    pub shorts_issue: Option<String>,
}

/// One failed file in a local import batch (the rest still import).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ImportFailure {
    pub path: String,
    pub error: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub drafts: Vec<Draft>,
    pub failures: Vec<ImportFailure>,
    /// Total bytes copied into the app media dir.
    pub copied_bytes: u64,
}
