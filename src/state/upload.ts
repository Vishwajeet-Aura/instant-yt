import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { UploadProgress } from "../types";

/**
 * Global upload-progress store: the Rust worker emits "upload-progress"
 * per chunk; one listener (started in App) feeds this store so the
 * floating indicator, Destination queue row, and Editor publish panel
 * all read the same live state. The worker uploads one item at a time,
 * so a single `current` is enough.
 */

export interface UploadFlash {
  kind: "done" | "failed";
  queueId: number;
  draftId: number;
  title: string;
  scheduled: boolean;
  destinationTitle: string | null;
  error: string | null;
}

export interface UploadState {
  /** In-flight upload, null when idle. */
  current: UploadProgress | null;
  /** Queued items still waiting behind the current one. */
  queuedCount: number;
  /** Brief done/failed notice after an upload finishes. */
  flash: UploadFlash | null;
  /** Bumped on every publish so views can react to start/finish. */
  seq: number;
}

let state: UploadState = { current: null, queuedCount: 0, flash: null, seq: 0 };
const listeners = new Set<() => void>();
let flashTimer: ReturnType<typeof setTimeout> | null = null;
let listening = false;

// Chunk events can arrive many times a second on a fast connection;
// coalesce store updates to ~10/s with a trailing flush.
let lastPublish = 0;
let pending: UploadProgress | null = null;
let pendingTimer: ReturnType<typeof setTimeout> | null = null;

function emit() {
  for (const fn of listeners) fn();
}

function publish(next: Partial<UploadState>) {
  state = { ...state, ...next, seq: state.seq + 1 };
  emit();
}

function refreshQueuedCount() {
  api.listQueue()
    .then((q) => publish({ queuedCount: q.filter((i) => i.status === "queued").length }))
    .catch(() => {});
}

function applyProgress(p: UploadProgress) {
  lastPublish = Date.now();
  if (p.status === "uploading") {
    const isNew = state.current?.queueId !== p.queueId;
    publish({ current: p, flash: isNew ? null : state.flash });
    if (isNew) refreshQueuedCount();
    return;
  }
  // done / failed: keep last-known byte counts when the event carries
  // zeros (failure path doesn't know them), flash a notice, then clear.
  const prev = state.current?.queueId === p.queueId ? state.current : null;
  const merged = p.totalBytes > 0 || !prev ? p : { ...prev, status: p.status, error: p.error };
  publish({
    current: null,
    flash: {
      kind: p.status,
      queueId: merged.queueId,
      draftId: merged.draftId,
      title: merged.title,
      scheduled: merged.scheduled,
      destinationTitle: merged.destinationTitle ?? null,
      error: merged.error ?? null,
    },
  });
  refreshQueuedCount();
  if (flashTimer) clearTimeout(flashTimer);
  flashTimer = setTimeout(() => publish({ flash: null }), p.status === "done" ? 4000 : 8000);
}

function onProgress(p: UploadProgress) {
  if (p.status !== "uploading") {
    if (pendingTimer) { clearTimeout(pendingTimer); pendingTimer = null; }
    pending = null;
    applyProgress(p);
    return;
  }
  const wait = 100 - (Date.now() - lastPublish);
  if (wait <= 0) {
    applyProgress(p);
  } else {
    pending = p;
    if (!pendingTimer) {
      pendingTimer = setTimeout(() => {
        pendingTimer = null;
        if (pending) { const next = pending; pending = null; applyProgress(next); }
      }, wait);
    }
  }
}

/** Start the single global listener. Idempotent; call once from App. */
export function initUploadListener() {
  if (listening) return;
  listening = true;
  void listen<UploadProgress>("upload-progress", (ev) => onProgress(ev.payload))
    .catch(() => { listening = false; });
}

export function uploadFlashClear() {
  if (flashTimer) { clearTimeout(flashTimer); flashTimer = null; }
  publish({ flash: null });
}

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => { listeners.delete(fn); };
}

function getState(): UploadState {
  return state;
}

/** React hook: live upload state (current upload, queue depth, flash). */
export function useUpload(): UploadState {
  return useSyncExternalStore(subscribe, getState, getState);
}

/* ---------- formatting ---------- */

export function fmtBytes(n: number): string {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(2)} GB`;
  if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  if (n >= 1024) return `${Math.round(n / 1024)} KB`;
  return `${n} B`;
}

export function fmtSpeed(bps: number): string | null {
  if (!Number.isFinite(bps) || bps <= 0) return null;
  return `${fmtBytes(bps)}/s`;
}

export function fmtEta(seconds: number | null): string | null {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) return null;
  if (seconds < 60) return `~${Math.max(1, Math.round(seconds))}s left`;
  const m = Math.floor(seconds / 60);
  const s = Math.round(seconds % 60);
  return s > 0 ? `~${m}m ${s}s left` : `~${m}m left`;
}

/** "42% · 18.2/43.0 MB · 3.1 MB/s · ~8s left" (parts drop out when unknown). */
export function uploadProgressLabel(p: UploadProgress): string {
  const parts = [
    `${Math.floor(p.percent)}%`,
    p.totalBytes > 0 ? `${fmtBytes(p.sentBytes)}/${fmtBytes(p.totalBytes)}` : null,
    fmtSpeed(p.speedBps),
    fmtEta(p.etaSeconds),
  ].filter(Boolean);
  return parts.join(" · ");
}
