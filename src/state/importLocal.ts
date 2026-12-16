import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { jobDone, jobError, jobStart } from "./job";
import { fmtBytes } from "./upload";

export const VIDEO_EXTS = [
  "mp4", "mov", "mkv", "webm", "avi", "wmv", "flv", "m4v", "mpg", "mpeg",
];

export function isVideoPath(path: string): boolean {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return VIDEO_EXTS.includes(ext);
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/**
 * Import local files as drafts (copied into the app). Progress and
 * the outcome ride the global job store so every view sees it;
 * per-file failures are named, the rest still import.
 * Returns how many drafts were created.
 */
export async function importLocalPaths(paths: string[]): Promise<number> {
  const videos = paths.filter(isVideoPath);
  const skipped = paths.length - videos.length;
  if (videos.length === 0) {
    if (paths.length > 0) {
      jobStart("draft", "Importing local files", 1);
      jobError(`No video files in that selection — use ${VIDEO_EXTS.join(", ")}`);
    }
    return 0;
  }
  jobStart("draft", "Importing local files", videos.length);
  try {
    const result = await api.importLocalFiles(videos);
    const n = result.drafts.length;
    if (result.failures.length === 0 && skipped === 0) {
      jobDone(
        `Imported ${n} draft${n === 1 ? "" : "s"} (${fmtBytes(result.copiedBytes)} copied) — ready in the editor`,
      );
    } else {
      const parts: string[] = [];
      if (n > 0) parts.push(`${n} imported`);
      for (const f of result.failures) parts.push(`${fileName(f.path)}: ${f.error}`);
      if (skipped > 0) parts.push(`${skipped} non-video file${skipped === 1 ? "" : "s"} skipped`);
      if (n > 0) jobDone(parts.join(" · "));
      else jobError(parts.join(" · ") || "Nothing imported");
    }
    return n;
  } catch (e) {
    jobError(String(e));
    return 0;
  }
}

/** Native multi-file picker, then import. Returns drafts created. */
export async function pickAndImportLocalFiles(): Promise<number> {
  const picked = await open({
    multiple: true,
    filters: [{ name: "Videos", extensions: VIDEO_EXTS }],
  });
  if (!picked) return 0;
  return importLocalPaths(Array.isArray(picked) ? picked : [picked]);
}
