import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { DownloadProgress, Video } from "../types";

type Filter = "all" | "video" | "short";

function fmtDuration(s: number | null) {
  if (s === null) return "";
  const m = Math.floor(s / 60);
  const sec = Math.floor(s % 60);
  return `${m}:${String(sec).padStart(2, "0")}`;
}
function fmtViews(v: number | null) {
  if (v === null) return "";
  if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M views`;
  if (v >= 1_000) return `${(v / 1_000).toFixed(1)}K views`;
  return `${v} views`;
}

export default function Library({
  channelId,
  onOpenEditor,
}: {
  channelId: number | null;
  onOpenEditor: () => void;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const [videos, setVideos] = useState<Video[]>([]);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [preview, setPreview] = useState<Video | null>(null);
  const [progress, setProgress] = useState<Record<number, DownloadProgress>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function reload() {
    if (channelId === null) { setVideos([]); return; }
    try {
      setVideos(await api.listVideos(channelId, filter));
      setError(null);
    } catch (e) { setError(String(e)); }
  }
  useEffect(() => { void reload(); }, [channelId, filter]);

  useEffect(() => {
    const un = listen<DownloadProgress>("download-progress", (ev) => {
      setProgress((p) => ({ ...p, [ev.payload.videoId]: ev.payload }));
      if (ev.payload.status === "done") void reload();
    });
    return () => { void un.then((f) => f()); };
  }, [channelId, filter]);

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

  if (channelId === null) return <p className="muted pad">Add a channel to see its videos and Shorts.</p>;

  return (
    <section>
      <header className="toolbar">
        <div className="segmented">
          {(["all", "video", "short"] as Filter[]).map((f) => (
            <button key={f} className={filter === f ? "active" : ""} onClick={() => setFilter(f)}>
              {f === "all" ? "All" : f === "video" ? "Videos" : "Shorts"}
            </button>
          ))}
        </div>
        <span className="muted">{videos.length} items · {selected.size} selected</span>
        <span className="spacer" />
        <button onClick={() => void api.refreshChannel(channelId).then(reload)}>Refresh</button>
        <button disabled={selected.size === 0 || !!busy} onClick={() => void downloadSelected()}>
          Download selected
        </button>
        <button className="primary" disabled={selected.size === 0 || !!busy} onClick={() => void draftSelected()}>
          Send to editor
        </button>
      </header>
      {busy && <div className="banner">{busy}</div>}
      {error && <div className="banner error">{error}</div>}
      <div className="grid">
        {videos.map((v) => {
          const p = progress[v.id];
          return (
            <article key={v.id} className={selected.has(v.id) ? "card selected" : "card"}>
              <button className="thumb" onClick={() => setPreview(v)}>
                {v.thumbUrl && <img src={v.thumbUrl} alt="" loading="lazy" />}
                <span className="badge">{v.kind === "short" ? "Short" : fmtDuration(v.durationS)}</span>
                {v.localPath && <span className="badge ok">Downloaded</span>}
              </button>
              <label className="card-body">
                <input type="checkbox" checked={selected.has(v.id)} onChange={() => toggle(v.id)} />
                <span>
                  <span className="card-title">{v.title}</span>
                  <span className="muted">{fmtViews(v.viewCount)} · {v.state}</span>
                  {p && p.status === "downloading" && (
                    <span className="progress"><span style={{ width: `${p.percent}%` }} /></span>
                  )}
                </span>
              </label>
            </article>
          );
        })}
      </div>
      {preview && (
        <div className="modal" onClick={() => setPreview(null)}>
          <div className="modal-box" onClick={(e) => e.stopPropagation()}>
            <h3>{preview.title}</h3>
            {preview.localPath ? (
              <LocalPlayer videoId={preview.id} />
            ) : (
              <iframe
                title={preview.title}
                src={`https://www.youtube-nocookie.com/embed/${preview.ytVideoId}`}
                allow="accelerometer; autoplay; encrypted-media; picture-in-picture"
                allowFullScreen
              />
            )}
            <button onClick={() => setPreview(null)}>Close</button>
          </div>
        </div>
      )}
    </section>
  );
}

function LocalPlayer({ videoId }: { videoId: number }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => { void api.previewUrl(videoId).then(setSrc).catch(() => setSrc(null)); }, [videoId]);
  if (!src) return <p className="muted">Loading preview…</p>;
  return <video src={src} controls autoPlay />;
}
