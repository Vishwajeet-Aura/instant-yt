#!/usr/bin/env node
/**
 * Downloads pinned sidecar binaries into src-tauri/binaries/ with the
 * target-triple suffix Tauri expects. Binaries are never committed.
 *
 * Performance-first: full ffmpeg build (all codecs, GPU encoders),
 * standalone yt-dlp, deno JS runtime (yt-dlp needs one for YouTube).
 *
 * Usage: node scripts/fetch-sidecars.mjs [--target x86_64-pc-windows-msvc]
 */
import { createWriteStream, mkdirSync, existsSync, renameSync, chmodSync } from "node:fs";
import { pipeline } from "node:stream/promises";
import { execSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.join(root, "src-tauri", "binaries");
mkdirSync(outDir, { recursive: true });

const targetArg = process.argv.indexOf("--target");
const target =
  targetArg > -1
    ? process.argv[targetArg + 1]
    : execSync("rustc -vV").toString().match(/host: (\S+)/)[1];
const isWindows = target.includes("windows");
const exe = isWindows ? ".exe" : "";

const DOWNLOADS = {
  "x86_64-pc-windows-msvc": [
    { name: "yt-dlp", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" },
    { name: "deno", zip: "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip", inner: "deno.exe" },
    // Full GPL ffmpeg build (performance over size). Ship license texts with releases.
    { name: "ffmpeg", zip: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip", inner: "ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe" },
    { name: "ffprobe", zip: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip", inner: "ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe" },
  ],
  "x86_64-unknown-linux-gnu": [
    { name: "yt-dlp", url: "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux" },
    { name: "deno", zip: "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip", inner: "deno" },
    { name: "ffmpeg", zip: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz", inner: "ffmpeg-master-latest-linux64-gpl/bin/ffmpeg", tar: true },
    { name: "ffprobe", zip: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz", inner: "ffmpeg-master-latest-linux64-gpl/bin/ffprobe", tar: true },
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

async function download(url, dest) {
  console.log(`↓ ${url}`);
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) throw new Error(`${res.status} downloading ${url}`);
  await pipeline(res.body, createWriteStream(dest));
}

for (const item of items) {
  const finalPath = path.join(outDir, `${item.name}-${target}${exe}`);
  if (existsSync(finalPath)) {
    console.log(`✓ ${item.name} already present`);
    continue;
  }
  if (item.url) {
    await download(item.url, finalPath);
  } else {
    const archive = path.join(outDir, `${item.name}-archive${item.tar ? ".tar.xz" : ".zip"}`);
    await download(item.zip, archive);
    const extractDir = path.join(outDir, `${item.name}-extract`);
    mkdirSync(extractDir, { recursive: true });
    if (item.tar) execSync(`tar -xf "${archive}" -C "${extractDir}"`);
    else if (isWindows) execSync(`powershell -Command "Expand-Archive -Force '${archive}' '${extractDir}'"`);
    else execSync(`unzip -o "${archive}" -d "${extractDir}"`);
    renameSync(path.join(extractDir, item.inner), finalPath);
  }
  if (!isWindows) chmodSync(finalPath, 0o755);
  console.log(`✓ ${item.name} → ${path.relative(root, finalPath)}`);
}
console.log("Sidecars ready. Note: macOS ffmpeg/ffprobe — install via `brew install ffmpeg` for dev, bundle before release.");
