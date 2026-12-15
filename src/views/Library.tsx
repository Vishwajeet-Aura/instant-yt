import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { DownloadProgress, Video } from "../types";
import {
  IconAlert, IconCheck, IconDownload, IconFilm, IconPlay,
  IconRefresh, IconSend, IconX, IconZap,
} from "../icons";

type Filter = "all" | "video" | "short";

function fmtDuration(s: number | null) {
  if (s === null) return "";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = Math.floor(s % 60);
  return h > 0
    ? `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`
    : `${m}:${String(sec).padStart(2, "0")}`;
}
function fmtViews(v: number | null) {
  if (v === null) return null;
  if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M views`;
  if (v >= 1_000) return `${(v / 1_000).toFixed(1)}K views`;
  return `${v.toLocaleString()} views`;
}
function fmtDate(iso: string | null) {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime())
    ? null
    : d.toLocaleDateString(undefined, d.getFullYear() === new Date().getFullYear()
      ? { month: "short", day: "numeric" }
      : { year: "numeric", month: "short", day: "numeric" });
}

export default function Library({
  channelId,
  channelTitle,
  onOpenEditor,
}: {
  channelId: number | null;
  channelTitle: string | null;
  onOpenEditor: () => void;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const [videos, setVideos] = useState<Video[]>([]);
  const [loading, setLoading] = useState(false);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [preview, setPreview] = useState<Video | null>(null);
  const [progress, setProgress] = useState<Record<number, DownloadProgress>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function reload() {
    if (channelId === null) { setVideos([]); return; }
    setLoading(true);
    try {
      setVideos(await api.listVideos(channelId, filter));
      setError(null);
    } catch (e) { setError(String(e)); }
    finally { setLoading(false); }
  }
  useEffect(() => { void reload(); }, [channelId, filter]);

  useEffect(() => {
    const un = listen<DownloadProgress>("download-progress", (ev) => {
      setProgress((p) => ({ ...p, [ev.payload.videoId]: ev.payload }));
      if (ev.payload.status === "done") void reload();
    });
    return () => { void un.then((f) => f()); };
  }, [channelId, filter]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") setPreview(null); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const counts = useMemo(() => ({
    all: videos.length,
    video: videos.filter((v) => v.kind === "video").length,
    short: videos.filter((v) => v.kind === "short").length,
  }), [videos]);

  function toggle(id: number) {
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  }

  async function downloadSelected() {
    setBusy("Downloading selected…");
    try {
      for (const id of selected) await api.downloadVideo(id);
      await reload();
    } catch (e) { setError(String(e)); }
    finally { setBusy(null); }
  }

  async function draftSelected() {
    setBusy("Creating drafts…");
    try {
      for (const id of selected) {
        const v = videos.find((x) => x.id === id);
        if (v && !v.localPath) await api.downloadVideo(id);
        await api.fetchVideoMeta(id).catch(() => undefined);
        await api.createDraft(id);
      }
      setSelected(new Set());
      onOpenEditor();
    } catch (e) { setError(String(e)); }
    finally { setBusy(null); }
  }

  if (channelId === null) {
    return (
      <div className="empty">
        <span className="empty-icon"><IconFilm size={30} /></span>
        <h3>No channel selected</h3>
        <p>Add a source channel from the sidebar and its videos and Shorts will land here, ready to pick from.</p>
      </div>
    );
  }

  return (
    <section>
      <header className="toolbar">
        <div>
          <h2>{channelTitle ?? "Library"}</h2>
          <div className="sub">
            {loading ? "Loading…" : `${videos.length.toLocaleString()} ${filter === "all" ? "items" : filter === "video" ? "videos" : "Shorts"}`}
          </div>
        </div>
        <span className="spacer" />
        <div className="segmented" role="tablist" aria-label="Filter by type">
          {([["all", "All"], ["video", "Videos"], ["short", "Shorts"]] as [Filter, string][]).map(([f, label]) => (
            <button key={f} role="tab" aria-selected={filter === f}
              className={filter === f ? "active" : ""} onClick={() => setFilter(f)}>
              {label}
              {filter === "all" && <span className="seg-count">{counts[f].toLocaleString()}</span>}
            </button>
          ))}
        </div>
        <button onClick={() => void api.refreshChannel(channelId).then(reload)}>
          <IconRefresh size={15} /> Refresh
        </button>
      </header>

      {selected.size > 0 && (
        <div className="selection-bar">
          <span className="sel-count"><span>{selected.size}</span> selected</span>
          <button className="ghost" onClick={() => setSelected(new Set())}>
            <IconX size={14} /> Clear
          </button>
          <span className="spacer" />
          {busy && <span className="muted" style={{ display: "inline-flex", gap: 8, alignItems: "center" }}>
            <span className="spinner" />{busy}
          </span>}
          <button disabled={!!busy} onClick={() => void downloadSelected()}>
            <IconDownload size={15} /> Download
          </button>
          <button className="primary" disabled={!!busy} onClick={() => void draftSelected()}>
            <IconSend size={15} /> Send to editor
          </button>
        </div>
      )}
      {error && (
        <div className="banner error" role="alert"><IconAlert size={16} /><span>{error}</span></div>
      )}

      {loading && videos.length === 0 ? (
        <div className="grid" aria-busy="true">
          {Array.from({ length: 8 }).map((_, i) => (
            <div key={i}>
              <div className="skeleton" style={{ aspectRatio: "16/9" }} />
              <div className="skeleton" style={{ height: 15, marginTop: 14, width: "88%" }} />
              <div className="skeleton" style={{ height: 13, marginTop: 8, width: "52%" }} />
            </div>
          ))}
        </div>
      ) : videos.length === 0 ? (
        <div className="empty">
          <span className="empty-icon"><IconFilm size={30} /></span>
          <h3>Nothing here yet</h3>
          <p>
            {filter === "all"
              ? "This channel has no videos listed. Try Refresh to re-fetch from YouTube."
              : `No ${filter === "video" ? "videos" : "Shorts"} on this channel.`}
          </p>
        </div>
      ) : (
        <div className="grid">
          {videos.map((v, i) => {
            const p = progress[v.id];
            const isSel = selected.has(v.id);
            const views = fmtViews(v.viewCount);
            const date = fmtDate(v.publishedAt);
            return (
              <article key={v.id} className={isSel ? "card selected" : "card"}
                style={{ animationDelay: `${Math.min(i, 14) * 28}ms` }}>
                <button className="thumb" onClick={() => setPreview(v)} aria-label={`Preview ${v.title}`}>
                  {v.thumbUrl
                    ? <img src={v.thumbUrl} alt="" loading="lazy" decoding="async" />
                    : <span className="thumb-fallback"><IconFilm size={34} /></span>}
                  <span className="play-veil"><span className="play-disc"><IconPlay size={20} /></span></span>
                  {v.kind === "short"
                    ? <span className="badge short"><IconZap size={11} /> Short</span>
                    : fmtDuration(v.durationS) && <span className="badge">{fmtDuration(v.durationS)}</span>}
                </button>
                <span className="card-check">
                  <input type="checkbox" className="checkbox" checked={isSel}
                    onChange={() => toggle(v.id)} aria-label={`Select ${v.title}`} />
                </span>
                <div className="card-body" onClick={() => toggle(v.id)}>
                  <span className="card-title">{v.title}</span>
                  <div className="card-meta">
                    <span>{[views, date].filter(Boolean).join(" · ") || "—"}</span>
                    <span className={`state-pill ${v.state}`}>{v.state}</span>
                  </div>
                  {p && (p.status === "downloading" || p.status === "remuxing") && (
                    <>
                      <span className="progress"><span style={{ width: `${p.percent}%` }} /></span>
                      <span className="progress-label">
                        <span>{p.status === "remuxing" ? "Remuxing…" : `Downloading ${Math.round(p.percent)}%`}</span>
                        <span>{[p.speed, p.eta ? `ETA ${p.eta}` : null].filter(Boolean).join(" · ")}</span>
                      </span>
                    </>
                  )}
                  {p?.status === "failed" && (
                    <div className="progress-label" style={{ color: "var(--danger)" }}>
                      <span>Download failed{p.error ? `: ${p.error}` : ""}</span>
                    </div>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}

      {preview && (
        <div className="modal" onClick={() => setPreview(null)} role="dialog" aria-modal="true">
          <div className="modal-box" onClick={(e) => e.stopPropagation()}>
            <div className="modal-head">
              <h3>{preview.title}</h3>
              <button className="ghost" onClick={() => setPreview(null)} aria-label="Close preview">
                <IconX size={18} />
              </button>
            </div>
            {preview.localPath ? (
              <LocalPlayer videoId={preview.id} short={preview.kind === "short"} />
            ) : (
              <iframe
                className={preview.kind === "short" ? "short" : undefined}
                title={preview.title}
                src={`https://www.youtube-nocookie.com/embed/${preview.ytVideoId}`}
                allow="accelerometer; autoplay; encrypted-media; picture-in-picture"
                allowFullScreen
              />
            )}
            <div className="modal-foot">
              <span className="muted">
                {[fmtViews(preview.viewCount), fmtDate(preview.publishedAt),
                  preview.kind === "short" ? "Short" : fmtDuration(preview.durationS)]
                  .filter(Boolean).join(" · ")}
              </span>
              <span className="spacer" />
              <button onClick={() => { toggle(preview.id); }}>
                <IconCheck size={15} />
                {selected.has(preview.id) ? "Selected" : "Select video"}
              </button>
              <button className="primary" onClick={() => setPreview(null)}>Done</button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}

function LocalPlayer({ videoId, short }: { videoId: number; short: boolean }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => { void api.previewUrl(videoId).then(setSrc).catch(() => setSrc(null)); }, [videoId]);
  if (!src) return <div className="skeleton" style={{ aspectRatio: short ? "9/16" : "16/9", maxWidth: short ? 360 : undefined, margin: "0 auto" }} />;
  return <video className={short ? "short" : undefined} src={src} controls autoPlay />;
}
