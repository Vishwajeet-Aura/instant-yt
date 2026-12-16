#!/usr/bin/env node
/**
 * Release helper: bump the version everywhere, seed the CHANGELOG entry,
 * optionally build the installer, and print the exact publish steps.
 *
 * Usage:
 *   node scripts/release.mjs patch|minor|major|x.y.z [--build]
 *                            [--notes "line one; line two"] [--dry-run]
 *
 * It never commits, tags, pushes, or publishes by itself — those steps
 * are printed for a human to run (pushes need the owner's go-ahead).
 * The in-app updater looks for a *setup*.exe asset on the latest
 * GitHub release, which is exactly what `npm run build:installer`
 * produces (instant-yt_<version>_x64-setup.exe).
 */
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { root } from "./lib/sidecars.mjs";
import { bumpVersion, currentVersion, isSemver, writeVersion } from "./lib/version.mjs";

const REPO = "Vishwajeet-Aura/instant-yt";
const args = process.argv.slice(2);
const flags = new Set(args.filter((a) => a.startsWith("--")));
const notesIdx = args.indexOf("--notes");
const notes = notesIdx >= 0 ? args[notesIdx + 1] ?? "" : "";
const bump = args.find((a) => !a.startsWith("--") && a !== notes);

if (!bump || flags.has("--help")) {
  console.log(
    "Usage: node scripts/release.mjs patch|minor|major|x.y.z [--build] [--notes \"a; b\"] [--dry-run]",
  );
  process.exit(flags.has("--help") ? 0 : 1);
}

const current = currentVersion();
if (!current) {
  console.error(
    "✗ Versions disagree across package.json / tauri.conf.json / Cargo.toml.\n" +
      "  Run `npm run doctor` to see them, then re-run with an explicit x.y.z.",
  );
  if (!isSemver(bump)) process.exit(1);
}
const next = isSemver(bump) ? bump : bumpVersion(current, bump);
if (next === current) {
  console.error(`✗ Already at v${current}; pick a different version.`);
  process.exit(1);
}

const dirty = spawnSync("git", ["status", "--porcelain"], {
  cwd: root, encoding: "utf8", shell: process.platform === "win32",
});
if (dirty.stdout?.trim()) {
  console.log("⚠ Working tree is dirty — the version bump will join those changes.");
}

console.log(`instant-yt release: v${current ?? "?"} → v${next}${flags.has("--dry-run") ? " (dry run)" : ""}`);

if (!flags.has("--dry-run")) {
  writeVersion(next);
  console.log("✓ version written to package.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml");

  const changelogPath = path.join(root, "CHANGELOG.md");
  const today = new Date().toISOString().slice(0, 10);
  const bullets = notes
    ? notes.split(";").map((n) => `- ${n.trim()}`).join("\n")
    : "- TODO: describe what changed in this release.";
  const entry = `## v${next} — ${today}\n\n${bullets}\n\n`;
  const existing = existsSync(changelogPath) ? readFileSync(changelogPath, "utf8") : "# Changelog\n\n";
  const headerEnd = existing.indexOf("\n\n");
  const updated = headerEnd >= 0
    ? existing.slice(0, headerEnd + 2) + entry + existing.slice(headerEnd + 2)
    : existing + "\n" + entry;
  writeFileSync(changelogPath, updated);
  console.log(`✓ CHANGELOG.md entry added${notes ? "" : " (edit the TODO before publishing)"}`);
}

let installer = `src-tauri/target/release/bundle/nsis/instant-yt_${next}_x64-setup.exe`;
if (flags.has("--build") && !flags.has("--dry-run")) {
  console.log("\nBuilding installer (npm run build:installer)…");
  const build = spawnSync("npm", ["run", "build:installer"], {
    cwd: root, stdio: "inherit", shell: process.platform === "win32",
  });
  if (build.status !== 0) {
    console.error("✗ Installer build failed — fix that before releasing.");
    process.exit(build.status ?? 1);
  }
  const nsisDir = path.join(root, "src-tauri/target/release/bundle/nsis");
  const setups = existsSync(nsisDir)
    ? readdirSync(nsisDir).filter((f) => f.toLowerCase().includes("setup") && f.endsWith(".exe"))
    : [];
  if (setups.length) {
    setups.sort((a, b) => statSync(path.join(nsisDir, b)).mtimeMs - statSync(path.join(nsisDir, a)).mtimeMs);
    installer = `src-tauri/target/release/bundle/nsis/${setups[0]}`;
    const size = (statSync(path.join(nsisDir, setups[0])).size / 1024 / 1024).toFixed(1);
    console.log(`✓ installer: ${installer} (${size} MB)`);
  } else {
    console.log("⚠ Build finished but no *setup*.exe found under bundle/nsis — check the build output.");
  }
}

console.log(`
Publish steps (run by hand, in order):
  1. Edit CHANGELOG.md's v${next} entry if it still has the TODO
     (the Release workflow uses it as the release notes and refuses
     to publish while a TODO remains).
  2. git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml CHANGELOG.md
     git commit -m "Release v${next}"
  3. Push (owner's go-ahead first):  git push origin main
  4. Publish — pushing the tag makes GitHub Actions build the
     installer and create the release with the setup.exe attached
     (.github/workflows/release.yml):
       git tag v${next}
       git push origin v${next}
     Or skip the local tag: GitHub → Actions → Release →
     Run workflow, enter v${next}.
     Watch progress: https://github.com/${REPO}/actions
  5. Installed copies on older versions will offer v${next} on next
     startup (Settings → Updates to check immediately).`);
