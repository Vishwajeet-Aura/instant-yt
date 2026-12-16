/**
 * Single source of truth helpers for the app version. The version lives
 * in three files that must always agree:
 *   package.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml
 * (Cargo.lock, when present, is kept in sync too.)
 * Used by doctor (consistency check) and scripts/release.mjs (bump).
 */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { root } from "./sidecars.mjs";

export const VERSION_FILES = [
  "package.json",
  "src-tauri/tauri.conf.json",
  "src-tauri/Cargo.toml",
];

const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

export function isSemver(v) {
  return SEMVER_RE.test(v);
}

/** Read the version from each of the three files: { file: version|null }. */
export function readVersions() {
  const out = {};
  for (const rel of VERSION_FILES) {
    const file = path.join(root, rel);
    try {
      const text = readFileSync(file, "utf8");
      if (rel.endsWith(".json")) {
        out[rel] = JSON.parse(text).version ?? null;
      } else {
        // First `version = "x"` in Cargo.toml is [package].version.
        out[rel] = text.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? null;
      }
    } catch {
      out[rel] = null;
    }
  }
  return out;
}

/** The agreed version, or null when the files disagree / are unreadable. */
export function currentVersion() {
  const versions = Object.values(readVersions());
  return versions.every((v) => v && v === versions[0]) ? versions[0] : null;
}

/** Write `version` into all three files (+ Cargo.lock entry if present). */
export function writeVersion(version) {
  if (!isSemver(version)) throw new Error(`not a semver version: ${version}`);
  for (const rel of VERSION_FILES) {
    const file = path.join(root, rel);
    const text = readFileSync(file, "utf8");
    let next;
    if (rel.endsWith(".json")) {
      const json = JSON.parse(text);
      json.version = version;
      next = JSON.stringify(json, null, 2) + "\n";
    } else {
      next = text.replace(/^version\s*=\s*"[^"]+"/m, `version = "${version}"`);
    }
    if (next === text && !text.includes(version)) {
      throw new Error(`could not update version in ${rel}`);
    }
    writeFileSync(file, next);
  }
  const lock = path.join(root, "src-tauri", "Cargo.lock");
  if (existsSync(lock)) {
    const text = readFileSync(lock, "utf8");
    const next = text.replace(
      /(name = "instant-yt"\nversion = )"[^"]+"/,
      `$1"${version}"`,
    );
    if (next !== text) writeFileSync(lock, next);
  }
}

/** Bump helper: bumpVersion("0.2.0", "minor") -> "0.3.0". */
export function bumpVersion(version, kind) {
  const [core] = version.split("-");
  const [major, minor, patch] = core.split(".").map(Number);
  if (kind === "major") return `${major + 1}.0.0`;
  if (kind === "minor") return `${major}.${minor + 1}.0`;
  if (kind === "patch") return `${major}.${minor}.${patch + 1}`;
  throw new Error(`unknown bump kind: ${kind} (use major|minor|patch or x.y.z)`);
}
