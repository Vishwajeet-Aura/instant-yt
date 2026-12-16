import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { UpdateCheck, UpdateProgress } from "../types";

/**
 * Global update store. Startup check is quiet (offline / no release /
 * rate-limited never interrupts); manual checks always report back.
 * The modal lives in App so it can appear over any tab.
 */

export interface UpdateState {
  version: string | null;
  checking: boolean;
  check: UpdateCheck | null;
  /** Result of a manual check that found nothing to install. */
  manualMessage: string | null;
  /** Manual-check failure (startup failures stay silent). */
  error: string | null;
  modalOpen: boolean;
  downloading: boolean;
  progress: UpdateProgress | null;
  installError: string | null;
}

let state: UpdateState = {
  version: null,
  checking: false,
  check: null,
  manualMessage: null,
  error: null,
  modalOpen: false,
  downloading: false,
  progress: null,
  installError: null,
};
const listeners = new Set<() => void>();
let listening = false;

function publish(patch: Partial<UpdateState>) {
  state = { ...state, ...patch };
  for (const fn of listeners) fn();
}

export function initUpdateListener() {
  if (listening) return;
  listening = true;
  void listen<UpdateProgress>("update-progress", (e) => {
    publish({ progress: e.payload });
  }).catch(() => { /* plain-browser dev: no backend events */ });
}

export async function loadVersion() {
  try {
    publish({ version: await api.appVersion() });
  } catch { /* backend unavailable in browser dev */ }
}

export function updateAvailable(): boolean {
  return state.check?.status === "update";
}

/**
 * Check GitHub Releases. Manual checks surface every outcome; startup
 * checks only open the modal when a non-skipped update exists.
 */
export async function checkUpdate(manual: boolean) {
  if (state.checking || state.downloading) return;
  publish({ checking: true, error: null, manualMessage: null });
  try {
    const check = await api.checkForUpdate();
    publish({ checking: false, check, version: check.currentVersion });
    if (check.status === "update") {
      let skipped = "";
      try { skipped = (await api.getSettings()).skippedUpdateVersion; } catch { /* show it */ }
      if (manual || check.latestVersion !== skipped) {
        publish({ modalOpen: true, installError: null, progress: null });
      }
    } else if (manual) {
      publish({ manualMessage: check.message });
    }
  } catch (e) {
    publish({ checking: false, error: manual ? String(e) : null });
  }
}

/** Startup entry point: respects the Settings toggle, always quiet. */
export async function startupUpdateCheck() {
  try {
    const settings = await api.getSettings();
    if (settings.autoUpdateCheck) await checkUpdate(false);
  } catch { /* offline / browser dev: stay quiet */ }
}

export function openUpdateModal() {
  if (updateAvailable()) publish({ modalOpen: true, installError: null });
}

export function dismissUpdateModal() {
  if (!state.downloading) publish({ modalOpen: false });
}

export async function skipThisVersion() {
  const latest = state.check?.latestVersion;
  publish({ modalOpen: false });
  if (!latest) return;
  try {
    const settings = await api.getSettings();
    await api.saveSettings({ ...settings, skippedUpdateVersion: latest });
  } catch { /* skipping is best-effort */ }
}

/**
 * Download + verify + launch installer. On success the app exits and
 * the installer relaunches it, so this only resolves on failure.
 */
export async function installUpdate() {
  const check = state.check;
  if (!check || check.status !== "update" || state.downloading) return;
  publish({ downloading: true, installError: null, progress: null });
  try {
    await api.downloadAndInstallUpdate(check);
    // Reached only if the backend returned without exiting (shouldn't
    // happen on Windows); leave a clear state instead of spinning.
    publish({
      downloading: false,
      installError: "Installer launched — if the app doesn't restart, run it from your temp folder or the release page.",
    });
  } catch (e) {
    publish({ downloading: false, progress: null, installError: String(e) });
  }
}

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => { listeners.delete(fn); };
}

export function useUpdate(): UpdateState {
  return useSyncExternalStore(subscribe, () => state, () => state);
}
