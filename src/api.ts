import { invoke } from "@tauri-apps/api/core";
import type {
  BulkEnqueueItem, BulkEnqueueResult, Channel, Destination, Draft, DraftMediaInfo, ImportResult, QueueItem, QueueStats, Settings, UpdateCheck, Video, VideoEditSettings,
} from "./types";

/**
 * Thin wrappers over Tauri commands. When running in a plain browser
 * (`npm run dev` without Tauri) calls reject with a clear message so the
 * UI can show its "open the desktop app" state instead of crashing.
 */
const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) throw new Error("instant-yt backend unavailable — run the desktop app (npm run tauri dev).");
  return invoke<T>(cmd, args);
}

export const api = {
  openUrl: (url: string) => call<void>("open_url", { url }),
  // Channels / library
  listChannels: () => call<Channel[]>("list_channels"),
  addChannel: (url: string) => call<Channel>("add_channel", { url }),
  refreshChannel: (channelId: number) => call<Channel>("refresh_channel", { channelId }),
  removeChannel: (channelId: number) => call<void>("remove_channel", { channelId }),
  reorderChannels: (ids: number[]) => call<void>("reorder_channels", { ids }),
  listVideos: (channelId: number, kind: "all" | "video" | "short") =>
    call<Video[]>("list_videos", { channelId, kind }),
  fetchVideoMeta: (videoId: number) => call<Video>("fetch_video_meta", { videoId }),
  fetchMoreChannel: (channelId: number) => call<void>("fetch_more_channel", { channelId }),
  cancelIgIngest: (channelId: number) => call<void>("cancel_ig_ingest", { channelId }),

  // Download / media
  downloadVideo: (videoId: number) => call<Video>("download_video", { videoId }),
  importLocalFiles: (paths: string[]) => call<ImportResult>("import_local_files", { paths }),
  extractFrames: (videoId: number, count: number) =>
    call<string[]>("extract_frames", { videoId, count }),
  previewUrl: (videoId: number) => call<string>("preview_url", { videoId }),

  // Drafts
  listDrafts: () => call<Draft[]>("list_drafts"),
  createDraft: (videoId: number) => call<Draft>("create_draft", { videoId }),
  saveDraft: (draft: Draft) => call<Draft>("save_draft", { draft }),
  deleteDraft: (draftId: number) => call<void>("delete_draft", { draftId }),
  deleteDrafts: (draftIds: number[]) => call<number>("delete_drafts", { draftIds }),
  reorderDrafts: (ids: number[]) => call<void>("reorder_drafts", { ids }),
  setDraftThumbnail: (draftId: number, sourcePath: string) =>
    call<Draft>("set_draft_thumbnail", { draftId, sourcePath }),

  // Video editing
  draftMediaInfo: (draftId: number) => call<DraftMediaInfo>("draft_media_info", { draftId }),
  applyVideoEdit: (draftId: number, settings: VideoEditSettings) =>
    call<Draft>("apply_video_edit", { draftId, settings }),
  resetVideoEdit: (draftId: number) => call<Draft>("reset_video_edit", { draftId }),
  convertDraftToShorts: (draftId: number) => call<Draft>("convert_draft_to_shorts", { draftId }),

  // Destinations / auth / queue
  listDestinations: () => call<Destination[]>("list_destinations"),
  refreshDestination: (destinationId: number) =>
    call<Destination | null>("refresh_destination", { destinationId }),
  connectDestination: () => call<Destination>("connect_destination"),
  disconnectDestination: (destinationId: number) =>
    call<void>("disconnect_destination", { destinationId }),
  setDefaultDestination: (destinationId: number) =>
    call<void>("set_default_destination", { destinationId }),
  reorderDestinations: (ids: number[]) => call<void>("reorder_destinations", { ids }),
  listQueue: () => call<QueueItem[]>("list_queue"),
  enqueueDraft: (draftId: number, scheduledAt: string | null, destinationIds: number[]) =>
    call<QueueItem[]>("enqueue_draft", { draftId, scheduledAt, destinationIds }),
  postNow: (draftId: number, destinationIds: number[]) =>
    call<QueueItem[]>("post_now", { draftId, destinationIds }),
  removeQueueItem: (queueId: number) => call<void>("remove_queue_item", { queueId }),
  retryQueueItem: (queueId: number) => call<QueueItem>("retry_queue_item", { queueId }),
  retryQueueComment: (queueId: number) => call<QueueItem>("retry_queue_comment", { queueId }),
  reorderQueue: (ids: number[]) => call<void>("reorder_queue", { ids }),
  bulkEnqueueDrafts: (items: BulkEnqueueItem[]) =>
    call<BulkEnqueueResult>("bulk_enqueue_drafts", { items }),
  queueStats: () => call<QueueStats>("queue_stats"),
  clearQueued: () => call<number>("clear_queued"),

  // Settings / maintenance
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  updateYtDlp: () => call<string>("update_yt_dlp"),
  updateGalleryDl: () => call<string>("update_gallery_dl"),
  appVersion: () => call<string>("app_version"),
  checkForUpdate: () => call<UpdateCheck>("check_for_update"),
  downloadAndInstallUpdate: (check: UpdateCheck) =>
    call<void>("download_and_install_update", {
      assetUrl: check.assetUrl,
      assetName: check.assetName,
      assetSize: check.assetSize,
      assetDigest: check.assetDigest,
    }),
};
