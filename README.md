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
- [Rust](https://rustup.rs) stable (MSVC toolchain on Windows)
- Windows: WebView2 runtime (preinstalled on Windows 11; the installer
  bootstraps it otherwise) + Visual Studio C++ Build Tools
- macOS: Xcode Command Line Tools; Linux: webkit2gtk dev packages
  (see the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/))

```bash
npm install
npm run fetch-sidecars   # downloads yt-dlp, ffmpeg, ffprobe, deno
npm run tauri dev
```

Sidecar binaries land in `src-tauri/binaries/` and are never committed.
App icons: drop a 1024×1024 `app-icon.png` in the repo root and run
`npm run tauri icon app-icon.png` before the first release build.

Frontend-only check (no Rust needed): `npm run build`.

## Google OAuth client setup

Uploads need a Google Cloud project with the YouTube Data API v3
enabled and an OAuth client of type **Desktop app**:

1. [Google Cloud Console](https://console.cloud.google.com) → create a
   project → APIs & Services → enable **YouTube Data API v3**.
2. OAuth consent screen: External, add scopes `youtube.upload` and
   `youtube.readonly`, then **publish** it (testing mode caps at 100
   test users and refresh tokens expire in 7 days).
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
