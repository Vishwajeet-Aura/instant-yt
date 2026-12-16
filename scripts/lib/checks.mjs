/**
 * Environment checks shared by doctor (read-only report) and setup
 * (incremental repair). Each check returns
 * { id, label, ok, detail, fix? } — `fix` is the exact command or
 * instruction that resolves it.
 */
import { existsSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { checkSidecar, resolveTarget, root, sidecarItems } from "./sidecars.mjs";
import { readVersions } from "./version.mjs";

export const ICON_FILES = ["32x32.png", "128x128.png", "128x128@2x.png", "icon.icns", "icon.ico"];
export const STAMP_PATH = path.join(root, "node_modules", ".instant-yt-setup.json");

function runVersion(cmd, args = ["--version"]) {
  const res = spawnSync(cmd, args, {
    encoding: "utf8",
    timeout: 15000,
    windowsHide: true,
    shell: process.platform === "win32",
  });
  if (res.error || res.status !== 0) return null;
  return (res.stdout || res.stderr || "").split("\n")[0].trim();
}

export function checkNode() {
  const major = Number(process.versions.node.split(".")[0]);
  return {
    id: "node",
    label: "Node.js",
    ok: major >= 20,
    detail: `v${process.versions.node}${major >= 20 ? "" : " (need 20+)"}`,
    fix: "Install Node.js 20+ from https://nodejs.org, open a new terminal, re-run.",
  };
}

export function checkRust() {
  const rustc = runVersion("rustc");
  const cargo = runVersion("cargo");
  if (rustc && cargo)
    return { id: "rust", label: "Rust + cargo", ok: true, detail: `${rustc}; ${cargo}` };
  return {
    id: "rust",
    label: "Rust + cargo",
    ok: false,
    detail: rustc ? "rustc found, cargo missing" : "not found on PATH",
    fix:
      "Install Rust from https://rustup.rs (default options; on Windows also install " +
      "Visual Studio C++ Build Tools with the \"Desktop development with C++\" workload), " +
      "open a NEW terminal, then re-run. Setup never installs Rust for you.",
  };
}

export function checkSidecars(target = resolveTarget()) {
  return sidecarItems(target).map((item) => {
    const check = checkSidecar(item);
    return {
      id: `sidecar:${item.name}`,
      label: `sidecar ${item.name}`,
      ok: check.state === "ok",
      detail:
        check.state === "ok"
          ? check.version
          : check.state + (check.detail ? ` (${check.detail})` : ""),
      fix: "Run `npm run setup` (or `npm run fetch-sidecars`) — only this binary is re-downloaded.",
    };
  });
}

export function checkIcons() {
  const dir = path.join(root, "src-tauri", "icons");
  const missing = ICON_FILES.filter((name) => !existsSync(path.join(dir, name)));
  return {
    id: "icons",
    label: "App icons",
    ok: missing.length === 0,
    detail: missing.length ? `missing: ${missing.join(", ")}` : "full set present",
    fix: "Run `npm run ensure-icons` (or `npm run setup`).",
  };
}

/** Hash of the dependency manifests — the "did deps change?" signal. */
export function depsHash() {
  const hash = createHash("sha256");
  for (const name of ["package.json", "package-lock.json"]) {
    const file = path.join(root, name);
    hash.update(name);
    if (!existsSync(file)) { hash.update("<missing>"); continue; }
    if (name === "package.json") {
      // Version bumps must not force an npm install: hash deps-relevant
      // fields only.
      try {
        const pkg = JSON.parse(readFileSync(file, "utf8"));
        hash.update(JSON.stringify({
          dependencies: pkg.dependencies ?? {},
          devDependencies: pkg.devDependencies ?? {},
        }));
        continue;
      } catch { /* fall through to raw hash */ }
    }
    hash.update(readFileSync(file));
  }
  return hash.digest("hex");
}

export function readStamp() {
  try {
    return JSON.parse(readFileSync(STAMP_PATH, "utf8"));
  } catch {
    return null;
  }
}

export function checkDeps() {
  const modules = path.join(root, "node_modules");
  if (!existsSync(modules))
    return {
      id: "deps",
      label: "Frontend dependencies",
      ok: false,
      detail: "node_modules missing",
      fix: "Run `npm run setup` (or `npm install`).",
    };
  const stamp = readStamp();
  if (!stamp)
    return {
      id: "deps",
      label: "Frontend dependencies",
      ok: false,
      detail: "installed, but no setup stamp — cannot confirm sync with package-lock",
      fix: "Run `npm run setup` once; it verifies and stamps the install.",
    };
  if (stamp.depsHash !== depsHash())
    return {
      id: "deps",
      label: "Frontend dependencies",
      ok: false,
      detail: "package.json/package-lock changed since last setup",
      fix: "Run `npm run setup` — npm install runs only because the lockfile changed.",
    };
  return {
    id: "deps",
    label: "Frontend dependencies",
    ok: true,
    detail: "in sync with package-lock",
  };
}

export function checkCargoLock() {
  const present = existsSync(path.join(root, "src-tauri", "Cargo.lock"));
  return {
    id: "cargo-lock",
    label: "src-tauri/Cargo.lock",
    ok: present,
    detail: present ? "present (dependency versions pinned)" : "missing",
    fix:
      "Generated by the first `npm run tauri dev` / `cargo check`. After the first " +
      "successful build, commit it so versions stay pinned for everyone.",
  };
}

/** package.json, tauri.conf.json and Cargo.toml must agree on version. */
export function checkVersions() {
  const versions = readVersions();
  const values = Object.values(versions);
  const agree = values.every((v) => v && v === values[0]);
  return {
    id: "versions",
    label: "App version consistency",
    ok: agree,
    detail: agree
      ? `v${values[0]} in package.json, tauri.conf.json, Cargo.toml`
      : Object.entries(versions).map(([f, v]) => `${f}=${v ?? "?"}`).join(", "),
    fix: "Run `node scripts/release.mjs <x.y.z>` to set one version everywhere.",
  };
}

export function runAllChecks() {
  return [
    checkNode(),
    checkVersions(),
    checkRust(),
    ...checkSidecars(),
    checkIcons(),
    checkDeps(),
    checkCargoLock(),
  ];
}
