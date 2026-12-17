# Changelog

## v0.2.2 — 2026-12-17

- Channel add fixed for Shorts-only and videos-only channels: a missing tab is treated as empty, not an error
- Fetch errors are now friendly plain-language messages (bot-check/cookies, private, wrong handle) instead of raw yt-dlp output
- If a handle has no YouTube videos or Shorts, the app suggests the Instagram form (instagram.com/<handle> or ig:@<handle>)

## v0.2.1 — 2026-12-16

- Multiple destination channels, local file import, Instagram fetch

## v0.2.0 — 2026-12-16

- Auto-updater: the app checks GitHub Releases on startup (toggle in
  Settings → Updates), shows release notes, then downloads, verifies
  (size + SHA-256 when GitHub provides a digest) and silently installs
  the new version, reopening when done. Manual check, "Later", and
  "Skip this version" included.
- Version shown in Settings and the sidebar footer; one version kept
  in sync across package.json, tauri.conf.json and Cargo.toml
  (`npm run doctor` verifies, `node scripts/release.mjs` bumps).
- Installer polish: NSIS-only per-user install with publisher,
  descriptions, license page, installer/uninstaller icons, Start menu
  folder, and downgrades blocked.

## v0.1.0 — 2026-12-15

- First release. Merge selected videos/Shorts from source channels
  into one destination channel: library with sort/search/status
  filters, bulk download (403-resilient), drafts, video editor (trim,
  crop, rotate, speed, colour, fades, text overlays), details editor
  with affiliate-link extraction, bulk post/schedule with
  YouTube-native publish times, live upload progress, Shorts-format
  guard, and auto-comment product links after upload.
