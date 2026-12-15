# instant-yt — Stack Decision Doc

Date: 2026-12-15. Status: research only, no repo/code yet.
Product: local-only tool (Windows first) to merge selected videos/Shorts from
multiple YouTube channels into one destination channel. Public GitHub repo,
will be given to others, so install friction matters. Flow: paste channel
links → browse per-channel tabs (Videos/Shorts filter, in-app preview) →
select → download via yt-dlp → edit draft (title, description, tags, links,
thumbnail upload/replace/pick-frame; trim later) → multi-draft saving →
upload to destination channel via Google OAuth + YouTube Data API, immediate
or scheduled queue (paced N/day).

## Verified external facts (Dec 2026)

1. **Upload quota: 100 uploads/day is real.** Since 2026-06-01,
   `videos.insert` has its own quota bucket: 100 calls/day per Google Cloud
   project, 1 unit each, independent of the shared 10,000-unit pool
   (thumbnails.set / videos.update cost 50 from that pool). Resets midnight
   Pacific. The old "~6 uploads/day" (1,600 units each) died Dec 2025.
   Quota is per project, not per channel — if other users share one shipped
   OAuth client, they share the 100/day. Sources:
   https://social-sdk.dev/guides/youtube-upload-api ,
   https://renderly.video/blog/youtube-api-upload-limit-videos-per-day ,
   https://praeko.app/blog/en/youtube-api-quota-in-practice
2. **Unverified-app private lock: reportedly lifted 2026-11-02** — public/
   unlisted uploads within default quota no longer need an audit, per
   https://apiwings.com/blog/youtube-api-upload-video . Older research still
   claims uploads are forced private until audit. Treat as "verify with a
   real test upload early"; design queue to allow privacy=private fallback.
3. **OAuth desktop flow is standard:** "Desktop app" client type, system
   browser + loopback redirect (127.0.0.1, random port) + PKCE. Desktop
   client secret is not confidential by design; shipping it is the intended
   model. Scopes: `youtube.upload` (+ `youtube.readonly` to show destination
   channel). Source:
   https://developers.google.com/youtube/data/guides/auth/installed-apps
4. **yt-dlp channel listing:** `--flat-playlist -J` on
   `youtube.com/@handle/videos` and `/shorts` lists each tab without opening
   every video (id, title, thumbnails, rounded view count; no upload date in
   flat mode). The Data API cannot mark Shorts at all; yt-dlp tab split is
   the reliable Videos-vs-Shorts separator. Source:
   https://pipefetch.com/guides/youtube-shorts-list-python
5. **yt-dlp now needs a JS runtime** (deno by default; node/quickjs/bun via
   `--js-runtimes`) for YouTube extraction. Standalone yt-dlp.exe bundles
   helpers but still expects a runtime on PATH in many setups. This is a
   third sidecar to plan for (deno single binary is the easy bundle).
   Source: https://mcpfield.com/en/skills/yt-dlp-terminalskills
6. **yt-dlp integration:** from non-Python, subprocess + `-J` /
   `--progress-template` JSON is the supported path; never parse human
   stdout. Subprocess also isolates hangs/crashes and lets yt-dlp update
   independently (`yt-dlp -U` on the standalone binary). Sources:
   https://ytdlp.org/guides/yt-dlp-python ,
   https://www.charj.it/blog/yt-dlp-python-embedding
7. **Tauri 2 is mature and is the proven shape for exactly this app class:**
   multiple shipping tools bundle yt-dlp + ffmpeg as Tauri sidecars with
   SQLite (e.g. Firelink: Tauri 2.13 + React 19 + SQLite + bundled yt-dlp
   2026.12.06 + FFmpeg 9.1, Windows/macOS/Linux; Hyper: Tauri 2 + yt-dlp +
   ffmpeg). Sources: https://github.com/nimbold/Firelink ,
   https://github.com/DaBearLive/Hyper
8. **Tauri vs Electron sizes:** real video-editing app measured 57 MB
   (Tauri, incl. FFmpeg) vs 323 MB (Electron) on macOS; empty-app
   installers ~3–10 MB vs 80–200 MB. On Windows both run Chromium
   (WebView2 vs bundled), so memory/startup gap mostly disappears there;
   Tauri's Windows win is installer size + no Chromium update treadmill.
   Electron's win: one identical engine everywhere, most mature APIs.
   Sources:
   https://betterstack.com/community/guides/scaling-nodejs/tauri-vs-electron-vs-deno-vs-electrobun/ ,
   https://newstack.dev/compare/tauri-vs-electron/
9. **Video preview in Tauri/WebView2:** H.264/VP9/AV1 MP4/WebM play
   natively. Tauri asset protocol streams local files with Range support,
   but at least one shipping player found asset:// unreliable for seeking
   large files and uses a tiny 127.0.0.1 range server instead — copy that
   pattern. yt-dlp best formats may be AV1/VP9+Opus in WebM/MKV; remux to
   MP4 (stream copy) after download for preview + upload consistency.
   Sources: https://github.com/Adham-ELtawil/glint ,
   https://skillmd.com/skills/stuffbucket/tauri-security-asset-protocol
10. **ffmpeg bundling cost/license:** full static builds are ~80–100 MB
    *each* for ffmpeg and ffprobe on Windows; yt-dlp's own ffmpeg build is
    GPL v3 (~197 MB installed with DLLs). A minimal LGPL build (no x264;
    use h264_mf/nvenc on Windows) can be ~25 MB. For a public repo:
    bundle pinned builds with checksums + license texts, or download on
    first run. Trim with stream-copy needs no re-encode, so LGPL/minimal
    is enough for MVP. Sources:
    https://www.udemie.study/blog/smaller-ffmpeg-windows ,
    https://dev.to/wgeorgeassistantia/packaging-ffmpeg-in-a-standalone-app-what-it-costs-on-windows-linux-and-android-56fi
11. **Python packaging pitfalls:** PyInstaller bootloader triggers AV false
    positives (worst with --onefile: 5–15 s cold start, temp extraction);
    cannot cross-compile; unsigned installers hit SmartScreen. Workable
    (--onedir + Inno Setup) but the roughest distribution story.
    Sources: https://codegym.cc/groups/posts/python-script-to-exe ,
    https://github.com/ayy-em/scriptorium/issues/14

## Comparison

| Criterion | (a) Tauri 2 + React/TS + Rust | (b) Electron + React + Node | (c) Next.js local + Node | (d) Python FastAPI/PySide |
|---|---|---|---|---|
| Preview/edit smoothness | WebView2 = Chromium on Windows; native H.264/VP9; range-server pattern proven. Three webviews cross-platform is the tax | Best: pinned Chromium everywhere, identical codecs/CSS | Browser tab; same Chromium if user uses Chrome/Edge; file serving via API routes with Range | FastAPI+web UI same as (c); PySide QtMultimedia preview is clunky, custom timeline painful |
| ffmpeg | Sidecar binary, spawn from Rust, progress via stderr parse | extraResources binary, spawn from Node | Spawn from Node server; user must have/install it or postinstall download | subprocess; same bundling problem |
| yt-dlp | Sidecar yt-dlp.exe (+deno), `-J` JSON, `-U` self-update | Same, from Node | Same, from Node; PATH/install friction for others | Library import is nicest metadata access, but version-pinning conflicts; subprocess still recommended |
| OAuth + upload | Loopback listener in Rust; resumable upload via reqwest streaming from disk | Loopback in Node; googleapis SDK available | Easiest: it's already a local server; googleapis SDK | google-api-python-client mature; loopback easy |
| Packaging for others | Small NSIS/MSI installer, auto-updater built in; sidecars need per-target-triple naming; unsigned = SmartScreen warning | electron-builder NSIS, 150–350 MB with ffmpeg; auto-update mature | Worst: needs Node installed, `npm install && npm start`, port conflicts, no icon/tray | PyInstaller AV false positives, no cross-compile, biggest support burden |
| AI-assisted dev speed | UI fast (React/TS, known); Rust backend is the slow part — keep it thin | Fastest overall: one language, huge training corpus | Fastest MVP (existing Next.js skills), but wrong end-state | Fast backend, slow/ugly UI unless web frontend (then it's (c) with Python) |
| Cross-platform | Win/mac/Linux from one codebase; CI matrix builds | Same, most predictable rendering | Anywhere Node runs | Per-OS builds, Qt quirks |
| Maintainability | Rust commands + TS types; plugin ecosystem (sql, shell, dialog, updater) | Chromium major every ~8 weeks = standing update duty | Next.js upgrades; not a desktop framework | Dependency freeze rot in PyInstaller specs |
| Known pitfalls | Sidecar naming/signing, asset-protocol seeking (use range server), WebKitGTK codec gaps on Linux, Rust compile times | Size, memory, security-update treadmill | Browser file-access limits are *not* the issue (server has fs); issue is distribution + no native shell (tray, file dialogs, autostart for queue) | AV/SmartScreen, hidden imports, SSL certs, multiprocessing freeze |

## Recommendation

**(a) Tauri 2 + React + TypeScript + Vite (not Next.js) + thin Rust backend
+ SQLite + sidecars (yt-dlp, ffmpeg, ffprobe, deno).**

Reasoning:
- This exact app shape (yt-dlp + ffmpeg + SQLite + React UI) is already
  shipping in Tauri 2 tools; we copy proven patterns instead of inventing.
- Windows-first means WebView2/Chromium preview quality equals Electron,
  while the installer stays tens of MB instead of hundreds — decisive when
  giving it to others and when ffmpeg already adds weight.
- Queue/scheduling needs the app to be a real desktop citizen (tray,
  autostart optional, survive window close, resume uploads). Next.js local
  can't do that cleanly and has the worst install story; it would be a
  prototype we'd throw away. React components are shared either way, so
  starting in Tauri costs little extra.
- Keep Rust *thin*: process spawning, file/range server, SQLite, OAuth
  loopback, resumable upload streaming. All product logic (selection,
  drafts, queue rules) in TypeScript where iteration is fast. That caps
  the Rust tax, which is Tauri's only real cost here.
- Electron is the fallback if Rust friction proves real in week 1 — UI and
  sidecar strategy port over almost unchanged. Decide after the fetcher
  spike, not now.
- Python's one advantage (yt-dlp as library) is outweighed by packaging;
  subprocess yt-dlp is the recommended integration anyway.

Decisions baked in:
- **Download format:** prefer H.264 MP4 (`bv*[vcodec^=avc1]+ba[ext=m4a]`
  capped at source res, fallback best + remux). Slight quality ceiling
  above 1080p (YouTube serves >1080p as VP9/AV1) — offer "best quality"
  toggle that downloads VP9/AV1 and remuxes; preview may need transcode
  proxy for AV1 on weak GPUs. Default H.264 = smooth preview + fast upload.
- **Trim:** ffmpeg stream-copy trim (`-ss/-to -c copy`, keyframe-accurate
  caveat) in MVP; frame-accurate re-encode later with h264_mf.
- **Thumbnails:** original thumb download, upload/replace, or ffmpeg frame
  grab at timestamp; crop/resize to 1280×720 via ffmpeg/canvas.
- **Sidecar updates:** in-app "update yt-dlp" button (`yt-dlp -U` or
  re-download pinned latest with checksum). yt-dlp breaks when YouTube
  changes; this is a when, not if.
- **OAuth client:** ship one Desktop client for convenience, but allow
  user-supplied client ID/secret in settings (quota is per project; power
  users bring their own 100/day). Refresh token in OS credential store
  (Tauri stronghold/keyring), never plaintext SQLite.

## MVP architecture sketch

```
instant-yt/
  src/                  React+TS UI (Vite)
    views/  Channels | Library (per-channel tabs, Videos/Shorts filter)
            Editor (draft list + metadata/thumbnail/trim)
            Destination (channel, queue, schedule, history)
    state/  zustand stores; react-query over Tauri commands
  src-tauri/            Rust (thin)
    commands/ channels, library, download, media, auth, upload, queue
    sidecars/ yt-dlp, ffmpeg, ffprobe, deno (per-target-triple, pinned)
    media_server.rs     127.0.0.1 range server for preview/thumbs
  migrations/           SQLite schema
```

Modules:
1. **Fetcher** — add channel URL/handle → resolve channel id/name/avatar
   (yt-dlp `-J --flat-playlist` on `/videos` + `/shorts` tabs) → upsert
   library rows. Refresh = re-run, diff by video id. Lazy-load full
   metadata (description, tags, upload date) per video on select, since
   flat mode lacks it.
2. **Downloader** — job queue (concurrency 2–3), yt-dlp subprocess with
   `--progress-template` JSON events → UI progress; remux to MP4; ffprobe
   duration/resolution/codec; store under app data `media/<video_id>.mp4`.
3. **Library DB (SQLite)** sketch:
   - `channels(id, yt_channel_id, handle, title, avatar_url, added_at)`
   - `videos(id, channel_id, yt_video_id UNIQUE, kind[video|short], title,
     duration_s, view_count, published_at, thumb_url, description, tags_json,
     state[listed|selected|downloading|downloaded|drafted|queued|uploaded|failed],
     local_path, source_url)`
   - `drafts(id, video_id, title, description, tags_json, links_json,
     thumb_path, trim_start_s, trim_end_s, privacy, category_id,
     made_for_kids, updated_at)` — many drafts, autosave
   - `destination(id, yt_channel_id, title, avatar_url, token_ref)`
   - `upload_queue(id, draft_id, scheduled_at, status, attempts,
     resumable_session_url, yt_video_id, error, created_at)`
   - `settings(key, value)` — pacing (N/day, times), download quality,
     custom OAuth client
4. **Editor** — draft list (multi-select bulk edit of links/tags), metadata
   form with character counters (title 100, description 5000, tags 500),
   thumbnail panel (original / upload / frame-grab slider), trim bar over
   preview player, affiliate-links block appended to description template.
5. **Uploader/queue** — OAuth loopback+PKCE; resumable upload protocol
   (init session → chunked PUT 8–16 MB → resume on failure, persist session
   URL); then `thumbnails.set`; scheduler ticks while app runs (tray mode),
   respects pacing + 100/day bucket + midnight-Pacific reset; immediate
   "post now" jumps queue. Note: scheduled *publish* can also use
   YouTube's own `publishAt` with privacy=private — upload early, let
   YouTube release on time; offer both.

## Risks

- **yt-dlp breakage / bot checks:** YouTube changes extraction often;
  mitigations: sidecar self-update, optional cookies-from-browser flag,
  clear error surfacing. Residential IP (user's machine) is the good case.
- **ToS/policy:** downloading own/other channels and re-uploading is the
  user's responsibility; tool should state it's for content you own/have
  rights to. Reused-content monetization risk on destination channel is
  real if source isn't his — surface in README, don't moralize in UI.
- **Unverified OAuth app:** if the Nov 2026 private-lock lift doesn't hold
  for our client, uploads land private until audit; test on day 1 of
  uploader work. Consent screen in "testing" mode caps at 100 test users
  and refresh tokens expire in 7 days — must publish consent screen.
- **Quota sharing:** shipped OAuth client = shared 100/day across all
  users; custom-client setting is the escape hatch; document it.
- **SmartScreen/AV:** unsigned installer warns; code-signing cert is a
  later cost decision. Tauri binaries fare better than PyInstaller here.
- **ffmpeg license/size:** pin LGPL minimal build + license texts, or
  first-run download. Don't commit 100 MB binaries to git; fetch in CI
  with checksum manifest.
- **Rust learning curve:** thin-backend rule + Electron fallback decision
  point after fetcher spike.
- **Large libraries:** hundreds of thumbs → virtualized grid, thumb cache
  on disk, flat-playlist fetch is paginated by yt-dlp; test with a
  1,000-video channel early.
