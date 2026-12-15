import { useSyncExternalStore } from "react";

/**
 * Tiny global job store: bulk work started in one view (Library download /
 * send-to-editor) publishes progress here so every view can show it —
 * the app-shell floating indicator and the Editor banner both subscribe.
 * Module-level state survives view unmount/remount (tab switches).
 */

export type JobKind = "download" | "draft" | "queue";
export type JobStatus = "running" | "done" | "error";

export interface JobState {
  kind: JobKind;
  status: JobStatus;
  /** Items fully finished. */
  done: number;
  total: number;
  /** Title of the item currently being worked on ("" when idle/done). */
  currentTitle: string;
  /** Human label, e.g. "Preparing drafts" / "Downloading". */
  label: string;
  error: string | null;
  /** Bumped on every publish so subscribers can react to completion. */
  seq: number;
}

let state: JobState | null = null;
const listeners = new Set<() => void>();
let clearTimer: ReturnType<typeof setTimeout> | null = null;

function emit() {
  for (const fn of listeners) fn();
}

function publish(next: Omit<JobState, "seq">) {
  if (clearTimer) { clearTimeout(clearTimer); clearTimer = null; }
  state = { ...next, seq: (state?.seq ?? 0) + 1 };
  emit();
}

export function jobStart(kind: JobKind, label: string, total: number) {
  publish({ kind, status: "running", done: 0, total, currentTitle: "", label, error: null });
}

export function jobProgress(done: number, currentTitle: string) {
  if (!state || state.status !== "running") return;
  publish({ ...state, done, currentTitle });
}

export function jobDone(label: string) {
  if (!state) return;
  publish({ ...state, status: "done", done: state.total, currentTitle: "", label, error: null });
  // Brief done state, then clear.
  clearTimer = setTimeout(() => { state = null; emit(); }, 3500);
}

export function jobError(message: string) {
  if (!state) return;
  publish({ ...state, status: "error", currentTitle: "", error: message });
  clearTimer = setTimeout(() => { state = null; emit(); }, 8000);
}

export function jobClear() {
  if (clearTimer) { clearTimeout(clearTimer); clearTimer = null; }
  state = null;
  emit();
}

export function getJob(): JobState | null {
  return state;
}

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => { listeners.delete(fn); };
}

/** React hook: current global job (null when idle). */
export function useJob(): JobState | null {
  return useSyncExternalStore(subscribe, getJob, getJob);
}
