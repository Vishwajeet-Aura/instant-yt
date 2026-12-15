#!/usr/bin/env node
/**
 * Downloads pinned sidecar binaries into src-tauri/binaries/ with the
 * target-triple suffix Tauri expects. Binaries are never committed.
 *
 * Performance-first: full ffmpeg build (all codecs, GPU encoders),
 * standalone yt-dlp, deno JS runtime (yt-dlp needs one for YouTube).
 *
 * Usage: node scripts/fetch-sidecars.mjs [--target x86_64-pc-windows-msvc]
 *
 * Extraction uses tar everywhere: tar.exe (bsdtar) ships with Windows
 * 10 1803+ and reads zip; GNU/BSD tar read tar.xz on Linux/macOS.
 * PowerShell Expand-Archive is deliberately NOT used — it is slow and
 * unreliable on the ~200 MB ffmpeg zip (first Windows CI run died in
 * this step). Only the needed entries are extracted, not whole archives.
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
import { execFileSync, execSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.join(root, "src-tauri", "binaries");
mkdirSync(outDir, { recursive: true });

const targetArg = process.argv.indexOf("--target");
let target = targetArg > -1 ? process.argv[targetArg + 1] : null;
if (!target) {
  try {
    target = execSync("rustc -vV").toString().match(/host: (\S+)/)[1];
  } catch {
    console.error(
      "rustc not found on PATH. Install Rust (https://rustup.rs), open a new terminal,\n" +
        "or pass the target explicitly: node scripts/fetch-sidecars.mjs --target x86_64-pc-windows-msvc",
    );
    process.exit(1);
  }
}
const isWindows = target.includes("windows");
const exe = isWindows ? ".exe" : "";

const FFMPEG_WIN =
  "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
const FFMPEG_LINUX =
  "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";

const DOWNLOADS = {
  "x86_64-pc-windows-msvc": [
    { name: "yt-dlp", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" },
    { name: "deno", zip: "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip", inner: "deno.exe" },
    // Full GPL ffmpeg build (performance over size). Ship license texts with releases.
    // ffmpeg + ffprobe share one archive download (grouped by URL below).
    { name: "ffmpeg", zip: FFMPEG_WIN, inner: "ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe" },
    { name: "ffprobe", zip: FFMPEG_WIN, inner: "ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe" },
  ],
  "x86_64-unknown-linux-gnu": [
    { name: "yt-dlp", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux" },
    { name: "deno", zip: "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip", inner: "deno" },
    { name: "ffmpeg", zip: FFMPEG_LINUX, inner: "ffmpeg-master-latest-linux64-gpl/bin/ffmpeg" },
    { name: "ffprobe", zip: FFMPEG_LINUX, inner: "ffmpeg-master-latest-linux64-gpl/bin/ffprobe" },
  ],
  "aarch64-apple-darwin": [
    { name: "yt-dlp", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos" },
    { name: "deno", zip: "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip", inner: "deno" },
  ],
};

const items = DOWNLOADS[target];
if (!items) {
  console.error(`No sidecar manifest for target ${target}. Add one in scripts/fetch-sidecars.mjs.`);
  process.exit(1);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function download(label, url, dest) {
  if (existsSync(dest) && statSync(dest).size > 0) return;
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
function extract(label, archive, extractDir, inners) {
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

const tempPaths = [];
const finalPathOf = (item) => path.join(outDir, `${item.name}-${target}${exe}`);

try {
  // Direct downloads.
  for (const item of items.filter((i) => i.url)) {
    const finalPath = finalPathOf(item);
    if (existsSync(finalPath)) {
      console.log(`✓ ${item.name} already present`);
      continue;
    }
    await download(item.name, item.url, finalPath);
    if (!isWindows) chmodSync(finalPath, 0o755);
    console.log(`✓ ${item.name} → ${path.relative(root, finalPath)}`);
  }

  // Archive downloads, grouped by URL so ffmpeg+ffprobe share one
  // download and one extraction pass.
  const byArchive = new Map();
  for (const item of items.filter((i) => i.zip)) {
    if (!byArchive.has(item.zip)) byArchive.set(item.zip, []);
    byArchive.get(item.zip).push(item);
  }
  for (const [url, group] of byArchive) {
    const needed = group.filter((item) => !existsSync(finalPathOf(item)));
    for (const item of group)
      if (!needed.includes(item)) console.log(`✓ ${item.name} already present`);
    if (!needed.length) continue;

    const label = needed.map((i) => i.name).join("+");
    const archive = path.join(outDir, path.basename(new URL(url).pathname));
    const extractDir = path.join(outDir, `${needed[0].name}-extract`);
    tempPaths.push(archive, extractDir);

    await download(label, url, archive);
    extract(label, archive, extractDir, needed.map((i) => i.inner));

    for (const item of needed) {
      const extracted = path.join(extractDir, item.inner);
      if (!existsSync(extracted) || statSync(extracted).size === 0)
        throw new Error(
          `[${item.name}] expected '${item.inner}' inside ${path.basename(archive)} but it was not extracted — upstream archive layout may have changed.`,
        );
      renameSync(extracted, finalPathOf(item));
      if (!isWindows) chmodSync(finalPathOf(item), 0o755);
      console.log(`✓ ${item.name} → ${path.relative(root, finalPathOf(item))}`);
    }
  }
} catch (err) {
  console.error(`\nSidecar fetch FAILED: ${err.message}`);
  process.exitCode = 1; // not process.exit(): finally cleanup must run
} finally {
  for (const p of tempPaths) rmSync(p, { recursive: true, force: true });
}
console.log("Sidecars ready. Note: macOS ffmpeg/ffprobe — install via `brew install ffmpeg` for dev, bundle before release.");
