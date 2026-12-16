/**
 * Shared sidecar logic for fetch-sidecars / doctor / setup.
 *
 * Sidecars (yt-dlp, ffmpeg, ffprobe, deno, gallery-dl) live in
 * src-tauri/binaries/
 * with the target-triple suffix Tauri expects and are never committed.
 * Performance-first: full ffmpeg build, standalone yt-dlp, deno JS
 * runtime (yt-dlp needs one for YouTube).
 *
 * Incremental contract: a sidecar that is present AND actually runs
 * (`--version` smoke test) is never re-downloaded. Missing, zero-byte,
 * or present-but-broken binaries are (re)downloaded — that is the
 * repair path for interrupted/corrupted installs.
 *
 * Extraction uses tar everywhere: tar.exe (bsdtar) ships with Windows
 * 10 1803+ and reads zip; GNU/BSD tar read tar.xz on Linux/macOS.
 * PowerShell Expand-Archive is deliberately NOT used — it is slow and
 * unreliable on the ~200 MB ffmpeg zip. Only needed entries extract.
 */
import {
  createWriteStream,
  mkdirSync,
  existsSync,
  renameSync,
  chmodSync,
  rmSync,
  statSync,
} from "node:fs";
import { pipeline } from "node:stream/promises";
import { execFileSync, execSync, spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
export const binariesDir = path.join(root, "src-tauri", "binaries");

const FFMPEG_WIN =
  "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
// gallery-dl (Instagram source fetch) moved GitHub -> Codeberg and
// Codeberg has no "latest" download redirect, so the version is
// pinned here; `gallery-dl -U` self-updates the installed copy.
const GALLERY_DL_VERSION = "v1.32.22";
const GALLERY_DL_WIN = `https://codeberg.org/mikf/gallery-dl/releases/download/${GALLERY_DL_VERSION}/gallery-dl.exe`;
const GALLERY_DL_LINUX = `https://codeberg.org/mikf/gallery-dl/releases/download/${GALLERY_DL_VERSION}/gallery-dl.bin`;
const FFMPEG_LINUX =
  "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";

// versionArg: ffmpeg/ffprobe use single-dash -version, the rest --version.
const DOWNLOADS = {
  "x86_64-pc-windows-msvc": [
    { name: "yt-dlp", versionArg: "--version", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" },
    { name: "deno", versionArg: "--version", zip: "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip", inner: "deno.exe" },
    // Full GPL ffmpeg build (performance over size). Ship license texts with releases.
    // ffmpeg + ffprobe share one archive download (grouped by URL below).
    { name: "ffmpeg", versionArg: "-version", zip: FFMPEG_WIN, inner: "ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe" },
    { name: "ffprobe", versionArg: "-version", zip: FFMPEG_WIN, inner: "ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe" },
    { name: "gallery-dl", versionArg: "--version", url: GALLERY_DL_WIN },
  ],
  "x86_64-unknown-linux-gnu": [
    { name: "yt-dlp", versionArg: "--version", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux" },
    { name: "deno", versionArg: "--version", zip: "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip", inner: "deno" },
    { name: "ffmpeg", versionArg: "-version", zip: FFMPEG_LINUX, inner: "ffmpeg-master-latest-linux64-gpl/bin/ffmpeg" },
    { name: "ffprobe", versionArg: "-version", zip: FFMPEG_LINUX, inner: "ffmpeg-master-latest-linux64-gpl/bin/ffprobe" },
    { name: "gallery-dl", versionArg: "--version", url: GALLERY_DL_LINUX },
  ],
  "aarch64-apple-darwin": [
    { name: "yt-dlp", versionArg: "--version", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos" },
    { name: "deno", versionArg: "--version", zip: "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip", inner: "deno" },
  ],
};

/**
 * Target triple: explicit arg > rustc host > platform default.
 * The platform fallback keeps doctor/setup useful before Rust exists.
 */
export function resolveTarget(explicit) {
  if (explicit) return explicit;
  try {
    return execSync("rustc -vV", { stdio: ["ignore", "pipe", "ignore"] })
      .toString()
      .match(/host: (\S+)/)[1];
  } catch {
    if (process.platform === "win32") return "x86_64-pc-windows-msvc";
    if (process.platform === "darwin") return "aarch64-apple-darwin";
    return "x86_64-unknown-linux-gnu";
  }
}

export function sidecarItems(target) {
  const items = DOWNLOADS[target];
  if (!items)
    throw new Error(`No sidecar manifest for target ${target}. Add one in scripts/lib/sidecars.mjs.`);
  const exe = target.includes("windows") ? ".exe" : "";
  return items.map((item) => ({
    ...item,
    path: path.join(binariesDir, `${item.name}-${target}${exe}`),
  }));
}

/**
 * State of one sidecar: "ok" (present and runs), "missing",
 * "empty" (zero bytes), or "broken" (present but --version fails).
 * Returns { state, version?, detail? }. Never modifies anything.
 */
export function checkSidecar(item) {
  if (!existsSync(item.path)) return { state: "missing" };
  if (statSync(item.path).size === 0) return { state: "empty" };
  const res = spawnSync(item.path, [item.versionArg], {
    encoding: "utf8",
    timeout: 15000,
    windowsHide: true,
  });
  if (res.error || res.status !== 0)
    return {
      state: "broken",
      detail: res.error ? res.error.message : `exit code ${res.status}`,
    };
  const firstLine = (res.stdout || res.stderr || "").split("\n")[0].trim();
  return { state: "ok", version: firstLine };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function download(label, url, dest) {
  let lastErr;
  for (let attempt = 1; attempt <= 3; attempt++) {
    try {
      console.log(`↓ [${label}] ${url}${attempt > 1 ? ` (attempt ${attempt})` : ""}`);
      const res = await fetch(url, { redirect: "follow" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const expected = Number(res.headers.get("content-length")) || 0;
      const part = `${dest}.part`;
      await pipeline(res.body, createWriteStream(part));
      const got = statSync(part).size;
      if (expected && got !== expected)
        throw new Error(`truncated download: got ${got} of ${expected} bytes`);
      renameSync(part, dest);
      return;
    } catch (err) {
      lastErr = err;
      console.error(`  [${label}] download failed: ${err.message}`);
      rmSync(`${dest}.part`, { force: true });
      if (attempt < 3) await sleep(2000 * attempt);
    }
  }
  throw new Error(`[${label}] could not download ${url}: ${lastErr.message}`);
}

/**
 * Extract only `inners` from archive into extractDir.
 * Windows/macOS: tar (bsdtar) reads zip. Linux: GNU tar reads tar.xz
 * but NOT zip, so zip archives go through unzip there.
 */
function extract(label, archive, extractDir, inners, isWindows) {
  mkdirSync(extractDir, { recursive: true });
  const isZip = archive.endsWith(".zip");
  const useUnzip = isZip && !isWindows && process.platform === "linux";
  const [cmd, args] = useUnzip
    ? ["unzip", ["-o", archive, ...inners, "-d", extractDir]]
    : [
        isWindows ? "tar.exe" : "tar",
        [
          "-xf",
          archive,
          "-C",
          extractDir,
          // GNU tar otherwise tries to restore archive uid/gid and
          // fails in containers/sandboxes without that privilege.
          ...(process.platform === "linux" ? ["--no-same-owner"] : []),
          ...inners,
        ],
      ];
  try {
    execFileSync(cmd, args, { stdio: ["ignore", "inherit", "inherit"] });
  } catch (err) {
    throw new Error(
      `[${label}] extraction failed (${cmd} on ${path.basename(archive)}): ${err.message}. ` +
        (isWindows
          ? "tar.exe ships with Windows 10 1803+; if missing, update Windows or install bsdtar."
          : `Is ${cmd} installed?`),
    );
  }
}

/**
 * Ensure every sidecar for `target` is present and runs.
 * Working binaries are skipped untouched; missing/empty/broken ones
 * are downloaded (broken ones deleted first). After download each
 * binary is smoke-tested again — a fresh download that still does
 * not run is a hard error naming the sidecar.
 *
 * Returns [{ name, action: "skipped"|"downloaded"|"repaired", version }].
 */
export async function ensureSidecars(target) {
  const isWindows = target.includes("windows");
  const items = sidecarItems(target);
  mkdirSync(binariesDir, { recursive: true });

  const report = [];
  const needed = [];
  for (const item of items) {
    const check = checkSidecar(item);
    if (check.state === "ok") {
      console.log(`✓ ${item.name} already present and working (${check.version})`);
      report.push({ name: item.name, action: "skipped", version: check.version });
    } else {
      if (check.state === "broken" || check.state === "empty") {
        console.log(
          `⚠ ${item.name} present but ${check.state}${check.detail ? ` (${check.detail})` : ""} — reinstalling`,
        );
        rmSync(item.path, { force: true });
        item.repair = true;
      }
      needed.push(item);
    }
  }
  if (!needed.length) return report;

  const tempPaths = [];
  try {
    for (const item of needed.filter((i) => i.url)) {
      await download(item.name, item.url, item.path);
      if (!isWindows) chmodSync(item.path, 0o755);
    }

    // Archive downloads, grouped by URL so ffmpeg+ffprobe share one
    // download and one extraction pass.
    const byArchive = new Map();
    for (const item of needed.filter((i) => i.zip)) {
      if (!byArchive.has(item.zip)) byArchive.set(item.zip, []);
      byArchive.get(item.zip).push(item);
    }
    for (const [url, group] of byArchive) {
      const label = group.map((i) => i.name).join("+");
      const archive = path.join(binariesDir, path.basename(new URL(url).pathname));
      const extractDir = path.join(binariesDir, `${group[0].name}-extract`);
      tempPaths.push(archive, extractDir);

      await download(label, url, archive);
      extract(label, archive, extractDir, group.map((i) => i.inner), isWindows);

      for (const item of group) {
        const extracted = path.join(extractDir, item.inner);
        if (!existsSync(extracted) || statSync(extracted).size === 0)
          throw new Error(
            `[${item.name}] expected '${item.inner}' inside ${path.basename(archive)} but it was not extracted — upstream archive layout may have changed.`,
          );
        renameSync(extracted, item.path);
        if (!isWindows) chmodSync(item.path, 0o755);
      }
    }
  } finally {
    for (const p of tempPaths) rmSync(p, { recursive: true, force: true });
  }

  for (const item of needed) {
    const check = checkSidecar(item);
    if (check.state !== "ok")
      throw new Error(
        `[${item.name}] downloaded but does not run (${check.state}${check.detail ? `: ${check.detail}` : ""}). ` +
          "Check antivirus interference and that the binary matches your platform.",
      );
    console.log(`✓ ${item.name} ${item.repair ? "repaired" : "downloaded"} (${check.version})`);
    report.push({
      name: item.name,
      action: item.repair ? "repaired" : "downloaded",
      version: check.version,
    });
  }
  return report;
}
