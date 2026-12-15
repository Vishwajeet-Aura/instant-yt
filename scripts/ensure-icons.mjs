#!/usr/bin/env node
/**
 * Regenerates the Tauri icon set when it is missing (e.g. a fresh clone
 * where the binary icons did not come along). The 1024x1024 source icon
 * is kept as base64 text in assets/icon.png.b64 so it survives any
 * text-only transfer of the repo; this script decodes it and runs
 * `tauri icon` to produce every size/format tauri.conf.json references.
 *
 * Usage: node scripts/ensure-icons.mjs [--force]
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const iconsDir = path.join(root, "src-tauri", "icons");
const REQUIRED = ["32x32.png", "128x128.png", "128x128@2x.png", "icon.icns", "icon.ico"];
const force = process.argv.includes("--force");

// Regenerate when the source icon changed since last generation.
import { createHash } from "node:crypto";
const encodedNow = readFileSync(path.join(root, "assets", "icon.png.b64"), "utf8");
const sourceHash = createHash("sha256").update(encodedNow.replace(/\s+/g, "")).digest("hex");
const stampPath = path.join(iconsDir, ".icon-source-hash");
const stamp = existsSync(stampPath) ? readFileSync(stampPath, "utf8").trim() : "";

if (!force && stamp === sourceHash && REQUIRED.every((name) => existsSync(path.join(iconsDir, name)))) {
  console.log("✓ icons already present");
  process.exit(0);
}

mkdirSync(iconsDir, { recursive: true });
const sourcePng = path.join(iconsDir, "icon.png");
const encoded = encodedNow;
writeFileSync(sourcePng, Buffer.from(encoded.replace(/\s+/g, ""), "base64"));
console.log("✓ decoded assets/icon.png.b64 → src-tauri/icons/icon.png");

const result = spawnSync("npx", ["tauri", "icon", sourcePng], {
  cwd: root,
  stdio: "inherit",
  shell: process.platform === "win32",
});
if (result.status !== 0) {
  console.error("tauri icon failed — run `npm install` first, then retry.");
  process.exit(result.status ?? 1);
}

const missing = REQUIRED.filter((name) => !existsSync(path.join(iconsDir, name)));
if (missing.length > 0) {
  console.error(`Icon generation incomplete, still missing: ${missing.join(", ")}`);
  process.exit(1);
}
console.log("✓ icon set ready in src-tauri/icons/");

writeFileSync(stampPath, sourceHash + "\n");
console.log("✓ icon set regenerated from current source");
