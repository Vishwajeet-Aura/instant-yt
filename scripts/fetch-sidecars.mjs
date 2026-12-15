#!/usr/bin/env node
/**
 * Downloads sidecar binaries into src-tauri/binaries/ — incremental:
 * binaries that already exist and run are skipped, missing or broken
 * ones are (re)downloaded. Logic lives in scripts/lib/sidecars.mjs.
 *
 * Usage: node scripts/fetch-sidecars.mjs [--target x86_64-pc-windows-msvc]
 */
import { ensureSidecars, resolveTarget } from "./lib/sidecars.mjs";

const targetArg = process.argv.indexOf("--target");
const target = resolveTarget(targetArg > -1 ? process.argv[targetArg + 1] : null);

try {
  await ensureSidecars(target);
  console.log("Sidecars ready. Note: macOS ffmpeg/ffprobe — install via `brew install ffmpeg` for dev, bundle before release.");
} catch (err) {
  console.error(`\nSidecar fetch FAILED: ${err.message}`);
  process.exitCode = 1;
}
