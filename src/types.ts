export type VideoKind = "video" | "short";
export type Platform = "youtube" | "instagram" | "local";
export type VideoState =
  | "listed" | "selected" | "downloading" | "downloaded"
  | "drafted" | "queued" | "uploaded" | "failed";

export interface Channel {
  id: number;
  ytChannelId: string;
  handle: string | null;
  title: string;
  avatarUrl: string | null;
  videoCount: number;
  shortCount: number;
  addedAt: string;
  platform: Platform;
}

export interface Video {
  id: number;
  channelId: number;
  ytVideoId: string;
  kind: VideoKind;
  title: string;
  durationS: number | null;
  viewCount: number | null;
  publishedAt: string | null;
  thumbUrl: string | null;
  description: string | null;
  tags: string[];
  state: VideoState;
  localPath: string | null;
  sourceUrl: string;
  /** Display dims of downloaded file (rotation applied); null until probed. */
  width: number | null;
  height: number | null;
  platform: Platform;
}

export interface Draft {
  id: number;
  videoId: number;
  title: string;
  description: string;
  tags: string[];
  links: string[];
  thumbPath: string | null;
  trimStartS: number | null;
  trimEndS: number | null;
  privacy: "public" | "unlisted" | "private";
  categoryId: string;
  madeForKids: boolean;
  updatedAt: string;
  /** JSON of last applied video-edit settings; null = unedited. */
  editJson: string | null;
  /** Rendered edited file; uploads use it instead of the original. */
  editedPath: string | null;
  /** Per-draft auto-comment override; null/empty = Settings template. */
  commentText: string | null;
  /** Destination channel ids this draft posts to (multi-select). */
  destinationIds: number[];
}

export interface TextLayer {
  id: string;
  text: string;
  /** Font family id resolved from OS fonts at render (arial, impact, …). */
  fontFamily: string;
  /** Font size as % of output height. */
  sizePct: number;
  color: string;
  bold: boolean;
  italic: boolean;
  outlineColor: string;
  /** Outline width px at 1080p reference (0 = none). */
  outlineWidth: number;
  bgEnabled: boolean;
  bgColor: string;
  bgOpacity: number;
  /** Center of the text block, % of output frame. */
  xPct: number;
  yPct: number;
  align: "left" | "center" | "right";
  /** Output-timeline seconds (0 = start of trimmed clip). */
  startS: number;
  endS: number | null;
  fade: boolean;
}

export interface VideoEditSettings {
  trimStartS: number;
  trimEndS: number | null;
  cropPreset: "original" | "9:16" | "1:1" | "4:5" | "16:9" | "free";
  cropLeftPct: number;
  cropRightPct: number;
  cropTopPct: number;
  cropBottomPct: number;
  rotateDeg: 0 | 90 | 180 | 270;
  flipHorizontal: boolean;
  speed: number;
  volume: number;
  muted: boolean;
  brightness: number;
  contrast: number;
  saturation: number;
  fadeIn: boolean;
  fadeOut: boolean;
  textLayers: TextLayer[];
}

export interface DraftMediaInfo {
  sourcePath: string | null;
  previewUrl: string | null;
  editedPath: string | null;
  editedPreviewUrl: string | null;
  durationS: number | null;
  /** Display dims (rotation metadata applied). */
  width: number | null;
  height: number | null;
  hasAudio: boolean;
  kind: VideoKind;
  rotation: number;
  uploadWidth: number | null;
  uploadHeight: number | null;
  uploadDurationS: number | null;
  /** Why this would not land as a Short; null when fine/not a Short. */
  shortsIssue: string | null;
}

export interface VideoEditProgress {
  draftId: number;
  percent: number;
  status: "rendering" | "done" | "failed";
  error?: string;
}

export interface QueueItem {
  id: number;
  draftId: number;
  videoTitle: string;
  scheduledAt: string | null;
  status: "queued" | "uploading" | "done" | "failed";
  attempts: number;
  ytVideoId: string | null;
  error: string | null;
  createdAt: string;
  note: string | null;
  destinationId: number | null;
  destinationTitle: string | null;
  destinationAvatarUrl: string | null;
  commentId: string | null;
  /** null = not attempted/skipped; pinning is manual (not in the API). */
  commentStatus: "posted" | "failed" | null;
  commentError: string | null;
}

export interface BulkEnqueueItem {
  draftId: number;
  scheduledAt: string | null;
  /** Empty = draft's own selection, then the default destination. */
  destinationIds: number[];
}

export interface BulkSkip {
  draftId: number;
  title: string;
  reason: string;
}

export interface BulkEnqueueResult {
  queued: QueueItem[];
  skipped: BulkSkip[];
}

export interface QueueStats {
  uploadsPerDay: number;
  doneToday: number;
  dueQueued: number;
  scheduledQueued: number;
  scheduledOnYoutube: number;
}

export interface Destination {
  id: number;
  ytChannelId: string;
  handle: string | null;
  title: string;
  avatarUrl: string | null;
  isDefault: boolean;
  /** This channel's token can post auto-comments (force-ssl). */
  commentScopeGranted: boolean;
}

export interface Settings {
  uploadsPerDay: number;
  downloadQuality: "h264" | "best";
  autoCommentEnabled: boolean;
  autoCommentTemplate: string;
  /** Default destination's token has youtube.force-ssl (can post comments). */
  commentScopeGranted: boolean;
  /** Browser yt-dlp pulls YouTube cookies from: stops most 403 throttling. */
  cookiesBrowser: "none" | "chrome" | "edge" | "firefox";
  /** Pause between bulk downloads, seconds (jittered ±25% in the UI). */
  bulkDelaySecs: number;
  /** Check GitHub Releases for a newer version on startup. */
  autoUpdateCheck: boolean;
  /** Version skipped via the update dialog ("" = none). */
  skippedUpdateVersion: string;
  oauthClientId: string;
  oauthClientSecret: string;
}

export interface UploadProgress {
  queueId: number;
  draftId: number;
  title: string;
  sentBytes: number;
  totalBytes: number;
  percent: number;
  speedBps: number;
  etaSeconds: number | null;
  status: "uploading" | "done" | "failed";
  /** True when uploaded private with a future publishAt (scheduled). */
  scheduled: boolean;
  destinationId: number | null;
  destinationTitle: string | null;
  error?: string | null;
}

export interface IgIngestProgress {
  channelId: number;
  fetched: number;
  status: "running" | "done" | "cancelled" | "failed";
  error: string | null;
}

export interface DownloadProgress {
  videoId: number;
  percent: number;
  speed: string | null;
  eta: string | null;
  status: "downloading" | "remuxing" | "done" | "failed";
  error?: string;
}

export interface UpdateCheck {
  currentVersion: string;
  status: "update" | "current" | "no-release" | "no-installer";
  latestVersion: string | null;
  releaseName: string | null;
  notes: string | null;
  releaseUrl: string | null;
  publishedAt: string | null;
  assetName: string | null;
  assetUrl: string | null;
  assetSize: number | null;
  assetDigest: string | null;
  message: string;
}

export interface UpdateProgress {
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  status: "downloading" | "verifying" | "installing";
}

export interface ImportFailure {
  path: string;
  error: string;
}

export interface ImportResult {
  drafts: Draft[];
  failures: ImportFailure[];
  copiedBytes: number;
}
