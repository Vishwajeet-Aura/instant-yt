export type VideoKind = "video" | "short";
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
}

export interface BulkEnqueueItem {
  draftId: number;
  scheduledAt: string | null;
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
  ytChannelId: string;
  title: string;
  avatarUrl: string | null;
}

export interface Settings {
  uploadsPerDay: number;
  downloadQuality: "h264" | "best";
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
  error?: string | null;
}

export interface DownloadProgress {
  videoId: number;
  percent: number;
  speed: string | null;
  eta: string | null;
  status: "downloading" | "remuxing" | "done" | "failed";
  error?: string;
}
