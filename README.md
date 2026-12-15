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

Built with Tauri 2 + React/TypeScript + Rust + SQLite, using yt-dlp and
ffmpeg as bundled sidecars. Performance first: full ffmpeg build,
parallel fragment downloads, local range-server preview.

> Use instant-yt only for content you own or have the rights to
> re-upload. Re-uploading other people's content can violate YouTube's
> policies and reused-content monetization rules.

## Features (MVP)

- Add channels by link or @handle; per-channel tabs; Videos/Shorts filter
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
- Code-signed installers, auto-updater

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
npm install
npm run fetch-sidecars   # downloads yt-dlp, ffmpeg, ffprobe, deno
npm run ensure-icons     # regenerates the icon set if it is missing
npm run tauri dev
```

Order matters: `fetch-sidecars` must run **before** the first
`tauri dev`/`tauri build` — Tauri fails the build if a declared sidecar
binary is missing. Sidecars land in `src-tauri/binaries/` (with the
target-triple suffix Tauri expects, e.g.
`yt-dlp-x86_64-pc-windows-msvc.exe`) and are never committed. The
ffmpeg archive is ~100 MB, so the first fetch takes a while; re-running
skips binaries already present (delete one to force a re-download).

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

Release installer: `npm run tauri build` (NSIS + MSI on Windows).
Note the in-app "Update yt-dlp" button runs `yt-dlp -U`, which needs
write access to the sidecar — fine in dev, may fail from an installed
copy under Program Files; re-running `fetch-sidecars` after deleting
the old binary is the fallback.

Frontend-only check (no Rust needed): `npm run build`.

## Google OAuth client setup

Uploads need a Google Cloud project with the YouTube Data API v3
enabled and an OAuth client of type **Desktop app**:

1. [Google Cloud Console](https://console.cloud.google.com) → create a
   project → APIs & Services → enable **YouTube Data API v3**.
2. OAuth consent screen: External, add scopes `youtube.upload` and
   `youtube.readonly`, and add your own Google account as a **test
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
is MIT.
