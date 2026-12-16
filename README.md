# instant-yt

A local desktop tool to merge selected videos and Shorts from multiple
YouTube channels into one destination channel — with review and editing
before anything is uploaded.

Paste channel links one by one; each channel becomes a tab with its
Videos and Shorts separated. Preview in-app, select what you want, and
the tool downloads those videos, opens them as editable drafts (title,
description, tags, affiliate links, thumbnail upload or frame pick),
then uploads to your destination channel immediately or on a paced
schedule.

Built with Tauri 2 + React/TypeScript + Rust + SQLite, using yt-dlp,
ffmpeg and gallery-dl as bundled sidecars. Performance first: full ffmpeg build,
parallel fragment downloads, local range-server preview.

> Use instant-yt only for content you own or have the rights to
> re-upload. Re-uploading other people's content can violate YouTube's
> policies and reused-content monetization rules.

## Features

- **Multiple destination channels** — connect every channel you post to
  (pick each in Google's channel picker), choose destinations per draft
  or per bulk batch, and fan one video out to several channels; each
  uploads independently. The 100 uploads/day quota is per Google Cloud
  project and shared across channels using the same OAuth client.
- **Post from local files** — drag video files (mp4/mov/mkv/webm/…)
  onto the window or use Import local; they're copied into the app and
  become drafts with the full editor. (MVP)

- Add channels by link or @handle; per-channel tabs; Videos/Shorts filter
- **Instagram sources (fetch)** — paste an instagram.com profile link
  (or `ig:@handle`); Reels/feed videos list in the same Library via
  gallery-dl, latest 200 per tab + Fetch more, paced at gallery-dl's
  defaults. Needs the Settings browser signed in to Instagram
  (secondary account recommended — automated fetching is against
  Instagram's terms and enforcement lands on the cookie account).
  Download/edit/post flow is identical to YouTube sources.
- In-app preview (YouTube embed before download, local player after)
- Multi-select download with progress (yt-dlp, 8 concurrent fragments)
- Multi-draft editor: title/description/tags/links with YouTube limit
  counters, privacy, made-for-kids, thumbnail upload/replace or
  pick-from-frames (normalised to 1280×720)
- Destination channel via Google OAuth (desktop loopback + PKCE);
  refresh token stored in the OS credential store, never plaintext
- Resumable uploads (16 MiB chunks, session persisted across restarts)
  with thumbnail set after upload
- Immediate post + scheduled queue with a per-day pacing cap
  (YouTube Data API allows 100 uploads/day per Google Cloud project)
- Bring-your-own OAuth client in Settings for your own quota bucket
- One-click yt-dlp self-update (YouTube extraction breaks often)

## Roadmap

- Advanced thumbnail editor (text, crop, templates)
- Trim editor (stream-copy first, frame-accurate re-encode with GPU)
- Tray mode + autostart so the queue runs while the window is closed
- Bulk draft editing, description templates, publishAt scheduling
- Code-signed installers

## Development setup

Prerequisites:

- [Node.js](https://nodejs.org) 20+
- [Rust](https://rustup.rs) stable (MSVC toolchain on Windows — the
  rustup default there)
- Windows: WebView2 runtime (preinstalled on Windows 11) + Visual Studio
  C++ Build Tools with the **"Desktop development with C++"** workload
  (provides the MSVC linker Rust needs)
- macOS: Xcode Command Line Tools; Linux: webkit2gtk dev packages
  (see the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/))

```bash
npm run setup            # incremental: deps, sidecars, icons — only what's missing/broken
npm run tauri dev
```

`npm run setup` is the one command for first install, updates, and
repair. It pulls from git (clean tree only, never forced), runs
`npm install` only when `package.json`/`package-lock.json` changed
since the last setup, downloads only sidecars that are missing or
fail their `--version` smoke test (a broken/interrupted install is
reinstalled individually — working binaries are never re-downloaded),
and regenerates icons only if missing. Rust is checked but never
auto-installed; setup prints the exact instruction instead.
`npm run doctor` is the read-only version: a ✓/✗ report of Node,
Rust, every sidecar, icons, dependency sync, and `Cargo.lock`, with
the fix for each problem. The individual steps (`npm install`,
`npm run fetch-sidecars`, `npm run ensure-icons`) still work on
their own.

Order matters: sidecars must exist **before** the first
`tauri dev`/`tauri build` — Tauri fails the build if a declared sidecar
binary is missing (`npm run setup` handles this). Sidecars land in
`src-tauri/binaries/` (with the target-triple suffix Tauri expects,
e.g. `yt-dlp-x86_64-pc-windows-msvc.exe`) and are never committed. The
ffmpeg archive is ~200 MB, so the first fetch takes a while; after
that, updates never re-download a binary that still runs.

## Updating

```bash
npm run setup   # git pull + only-what-changed deps/sidecars/icons
```

That is the whole update path for a local checkout: pull the new
code, install only what the update actually changed, repair anything
broken, leave everything working untouched. Something looks off?
`npm run doctor` first — it names the broken piece and its fix
without changing anything. Installed copies update themselves (below);
the setup script covers source checkouts.

### Auto-updates (installed copies)

On startup the app asks GitHub for the latest release of
`Vishwajeet-Aura/instant-yt` (toggle: Settings → Updates; manual
"Check for updates" there too). When a newer release has a
`*setup*.exe` asset, it shows the release notes and offers
**Download & install**: the installer downloads with progress, is
verified against the asset size and GitHub's SHA-256 digest when one
is provided, then runs silently (`/S /UPDATE /R`) while the app
closes and reopens on the new version. Data in app-data is untouched.
Startup checks are quiet when offline, rate-limited, or no release
exists yet; "Skip this version" silences one release.

Why not `tauri-plugin-updater`? It requires minisign signing keys
kept forever plus a signed `latest.json` on every release. The
GitHub-release route needs no key custody and reuses the same NSIS
installer users can download by hand. Tradeoff: integrity rests on
HTTPS + GitHub's asset digest rather than a detached signature, and
the installer is unsigned, so SmartScreen may still warn on a manual
first install. If signing keys ever become worth it, the plugin can
replace this flow without changing the release process below.

App icons live under `src-tauri/icons/`. If a clone is missing them,
`npm run ensure-icons` regenerates the full set from the source icon
kept as base64 text in `assets/icon.png.b64`. To replace the icon,
drop a 1024×1024 PNG somewhere and run
`npm run tauri icon <that.png>` (then refresh `assets/icon.png.b64`
from the new source so fresh clones match).

Every push to `main` also runs the **Windows check** GitHub Actions
workflow: sidecars + icons + frontend build + `cargo check` on a
Windows runner, so Rust compile errors surface in CI first. The
resolved `Cargo.lock` is uploaded as a workflow artifact.

First Rust build compiles the whole dependency tree and takes several
minutes; later builds are incremental. After the first successful
build, commit the generated `src-tauri/Cargo.lock` so dependency
versions are pinned for everyone.

Release installer: `npm run build:installer` (NSIS, per-user — no
admin prompt, installs under `%LOCALAPPDATA%`). The per-user install
also keeps the in-app "Update yt-dlp" button (`yt-dlp -U`) working,
since the install folder stays writable.

Frontend-only check (no Rust needed): `npm run build`.

## Google OAuth client setup

Uploads need a Google Cloud project with the YouTube Data API v3
enabled and an OAuth client of type **Desktop app**:

1. [Google Cloud Console](https://console.cloud.google.com) → create a
   project → APIs & Services → enable **YouTube Data API v3**.
2. OAuth consent screen: External, add scopes `youtube.upload`,
   `youtube.readonly` and `youtube.force-ssl` (the last one powers
   auto-comments with product links), and add your own Google account as a **test
   user**. For personal use that is enough to start, with two caveats:
   in Testing mode refresh tokens expire after 7 days (reconnect the
   destination channel weekly), and publishing the app to lift that
   puts it in front of Google's verification for these sensitive
   scopes (until verified, users see an "unverified app" warning and
   are capped at 100).
3. Credentials → Create OAuth client ID → **Desktop app**.
4. Paste the client ID/secret into instant-yt Settings, then connect
   your destination channel.

Quota note: `videos.insert` has its own bucket of 100 uploads/day per
project. A shared built-in client means shared quota — bring your own
client for your own 100/day.

First-upload check: historically, unverified API projects had uploads
forced private until audit; this was reportedly lifted in Nov 2026.
Verify with one test upload and keep privacy=private as a fallback if
your project is still restricted.

## How it works

- **Fetch:** yt-dlp `--flat-playlist -J` on each channel's `/videos`
  and `/shorts` tabs (the Data API cannot identify Shorts; the tab
  split can). Full metadata (description/tags/date) is fetched lazily
  when a video is selected.
- **Download:** yt-dlp, H.264 MP4 by default for smooth preview and
  fast upload; "best quality" toggle keeps VP9/AV1 and remuxes.
- **Preview:** tiny 127.0.0.1 range server (the asset protocol seeks
  unreliably on large files).
- **Upload:** OAuth loopback + PKCE, resumable upload protocol with
  persisted session URL, then `thumbnails.set`.

## License

MIT. Bundled ffmpeg builds are GPL — release installers must include
the ffmpeg license texts. yt-dlp is public domain (Unlicense); deno
is MIT; gallery-dl is GPLv2.

## Build a Windows installer (.exe)

```powershell
npm run build:installer
```

Produces `src-tauri/target/release/bundle/nsis/instant-yt_<version>_x64-setup.exe`
— double-click to install like any app (Start menu + desktop shortcut,
sidecars bundled). Your data lives in Windows app-data, so installing,
updating, or uninstalling never deletes channels, drafts, downloads, or
your connected destination.

`npm run build:portable` builds just `src-tauri/target/release/instant-yt.exe`
(no installer; sidecars must sit beside it).

## Releasing a new version

Releases are built and published by GitHub Actions
(`.github/workflows/release.yml`): a Windows runner checks the tag
against the version files, extracts that version's `CHANGELOG.md`
entry as the release notes, runs `npm ci`, `npm run setup -- --no-pull`
(sidecars + icons) and `npm run build:installer`, then creates the
GitHub release with `instant-yt_<version>_x64-setup.exe` attached —
the asset the in-app updater downloads. No local build, no manual
upload.

### One-time setup (workflow file)

The workflow file has to be added to GitHub by hand once (the
automation that pushes code here cannot push `.github/workflows/*`):

1. Open https://github.com/Vishwajeet-Aura/instant-yt → **Add file →
   Create new file**.
2. Name it `.github/workflows/release.yml` and paste the contents of
   that file from a local checkout.
3. **Commit changes** to `main`, then `git pull` locally.

### Per release

```bash
node scripts/release.mjs patch --notes "what changed; more changes"
git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml CHANGELOG.md
git commit -m "Release vX.Y.Z"
git push origin main
git tag vX.Y.Z
git push origin vX.Y.Z        # ← this publishes the release
```

`scripts/release.mjs` bumps the version in `package.json`,
`src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` together and
seeds the `CHANGELOG.md` entry (edit it before tagging if it still
has the TODO — the workflow refuses to release with one). Pushing
the tag starts the Release workflow; watch it under the repo's
**Actions** tab. Alternatively skip the local tag: **Actions →
Release → Run workflow** and enter the tag — the workflow builds
`main` and creates the tag itself. Either way the tag must match
the version files, or the workflow fails before building.
`npm run doctor` fails if the three version files ever disagree.

Installed copies on older versions offer the new release on next
startup (Settings → Updates to check immediately).
