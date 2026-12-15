#!/usr/bin/env node
/**
 * One-command local setup / update / repair — incremental only.
 *
 * After pulling a new version from GitHub this brings the local
 * install up to date WITHOUT re-downloading what already works:
 *   1. git pull (only if clean tree + remote; never forced)
 *   2. npm install only if package.json/package-lock changed since
 *      the last setup (lockfile-hash stamp in node_modules)
 *   3. sidecars: present-and-running binaries are skipped; missing
 *      or broken ones are (re)downloaded individually
 *   4. icons regenerated only if missing
 * Rust is checked but never auto-installed — exact instructions are
 * printed instead. Diagnosis without changes: `npm run doctor`.
 *
 * Usage: npm run setup [--no-pull]
 */
import { existsSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { ensureSidecars, resolveTarget, root } from "./lib/sidecars.mjs";
import {
  STAMP_PATH,
  checkDeps,
  checkIcons,
  checkNode,
  checkRust,
  depsHash,
} from "./lib/checks.mjs";

const summary = { skipped: [], done: [], manual: [] };
const isWindows = process.platform === "win32";

function run(cmd, args, opts = {}) {
  return spawnSync(cmd, args, {
    cwd: root,
    encoding: "utf8",
    windowsHide: true,
    shell: isWindows,
    ...opts,
  });
}

// 1. git pull — clean tree + remote only, never force anything.
function gitPull() {
  if (process.argv.includes("--no-pull")) {
    summary.skipped.push("git pull (--no-pull)");
    return;
  }
  if (!existsSync(path.join(root, ".git"))) {
    summary.skipped.push("git pull (not a git checkout)");
    return;
  }
  const remote = run("git", ["remote"]);
  if (remote.status !== 0 || !remote.stdout.trim()) {
    summary.skipped.push("git pull (no remote configured)");
    return;
  }
  const status = run("git", ["status", "--porcelain"]);
  if (status.stdout.trim()) {
    summary.manual.push(
      "git pull skipped: working tree has local changes. Commit or stash them, then re-run `npm run setup`.",
    );
    return;
  }
  console.log("↓ git pull");
  const pull = run("git", ["pull", "--ff-only"], { stdio: "inherit", encoding: undefined });
  if (pull.status === 0) summary.done.push("git pull (up to date with remote)");
  else
    summary.manual.push(
      "git pull failed (see output above) — resolve manually, then re-run `npm run setup`.",
    );
}

// 2. npm install only when the dependency manifests changed.
function ensureDeps() {
  const check = checkDeps();
  if (check.ok) {
    console.log("✓ frontend dependencies already in sync — skipping npm install");
    summary.skipped.push("npm install (lockfile unchanged)");
    return;
  }
  console.log(`↓ npm install (${check.detail})`);
  const install = run("npm", ["install"], { stdio: "inherit", encoding: undefined });
  if (install.status !== 0) {
    summary.manual.push("npm install failed (see output above) — fix and re-run `npm run setup`.");
    return;
  }
  writeFileSync(
    STAMP_PATH,
    JSON.stringify({ depsHash: depsHash(), setupAt: new Date().toISOString() }, null, 2),
  );
  summary.done.push("npm install (dependencies updated + stamped)");
}

// 4. Icons only if missing (ensure-icons itself skips when present).
function ensureIcons() {
  if (checkIcons().ok) {
    console.log("✓ icons already present");
    summary.skipped.push("icons (already present)");
    return;
  }
  const res = run("node", ["scripts/ensure-icons.mjs"], {
    stdio: "inherit",
    encoding: undefined,
  });
  if (res.status === 0) summary.done.push("icons regenerated");
  else summary.manual.push("icon generation failed — run `npm run ensure-icons` to see why.");
}

console.log("instant-yt setup (incremental — working parts are left alone)\n");

const node = checkNode();
if (!node.ok) {
  console.error(`✗ ${node.label} — ${node.detail}\n  fix: ${node.fix}`);
  process.exit(1);
}

gitPull();
ensureDeps();

try {
  const report = await ensureSidecars(resolveTarget());
  for (const entry of report)
    (entry.action === "skipped" ? summary.skipped : summary.done).push(
      `sidecar ${entry.name} (${entry.action})`,
    );
} catch (err) {
  summary.manual.push(`sidecars: ${err.message}`);
}

ensureIcons();

const rust = checkRust();
if (!rust.ok) summary.manual.push(`Rust: ${rust.detail}. ${rust.fix}`);

console.log("\n— Summary —");
if (summary.skipped.length) console.log(`Skipped (already OK): ${summary.skipped.join("; ")}`);
if (summary.done.length) console.log(`Done: ${summary.done.join("; ")}`);
if (summary.manual.length) {
  console.log("Needs manual action:");
  for (const item of summary.manual) console.log(`  • ${item}`);
  process.exitCode = 1;
} else {
  console.log("Everything ready. Run `npm run tauri dev`.");
}
