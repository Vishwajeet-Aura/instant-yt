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

export interface DownloadProgress {
  videoId: number;
  percent: number;
  speed: string | null;
  eta: string | null;
  status: "downloading" | "remuxing" | "done" | "failed";
  error?: string;
}
