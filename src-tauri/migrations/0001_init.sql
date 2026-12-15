CREATE TABLE IF NOT EXISTS channels (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  yt_channel_id TEXT NOT NULL UNIQUE,
  handle TEXT,
  title TEXT NOT NULL,
  avatar_url TEXT,
  added_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS videos (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
  yt_video_id TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL CHECK (kind IN ('video','short')),
  title TEXT NOT NULL,
  duration_s REAL,
  view_count INTEGER,
  published_at TEXT,
  thumb_url TEXT,
  description TEXT,
  tags_json TEXT NOT NULL DEFAULT '[]',
  state TEXT NOT NULL DEFAULT 'listed',
  local_path TEXT,
  source_url TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_videos_channel_kind ON videos(channel_id, kind);
CREATE TABLE IF NOT EXISTS drafts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  video_id INTEGER NOT NULL UNIQUE REFERENCES videos(id) ON DELETE CASCADE,
  title TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  tags_json TEXT NOT NULL DEFAULT '[]',
  links_json TEXT NOT NULL DEFAULT '[]',
  thumb_path TEXT,
  trim_start_s REAL,
  trim_end_s REAL,
  privacy TEXT NOT NULL DEFAULT 'public',
  category_id TEXT NOT NULL DEFAULT '22',
  made_for_kids INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS destination (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  yt_channel_id TEXT NOT NULL,
  title TEXT NOT NULL,
  avatar_url TEXT,
  token_ref TEXT NOT NULL DEFAULT 'instant-yt-oauth'
);
CREATE TABLE IF NOT EXISTS upload_queue (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  draft_id INTEGER NOT NULL REFERENCES drafts(id) ON DELETE CASCADE,
  scheduled_at TEXT,
  status TEXT NOT NULL DEFAULT 'queued',
  attempts INTEGER NOT NULL DEFAULT 0,
  resumable_session_url TEXT,
  yt_video_id TEXT,
  error TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
