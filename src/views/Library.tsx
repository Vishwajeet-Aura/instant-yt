import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { Destination, DownloadProgress, IgIngestProgress, Platform, Video } from "../types";
import { jobDone, jobError, jobProgress, jobStart, useJob } from "../state/job";
import {
  IconAlert, IconCheck, IconChevron, IconClock, IconDownload, IconExternal, IconFilm, IconPlay,
  IconPlus, IconRefresh, IconSend, IconUpload, IconX, IconZap,
} from "../icons";
import { bulkPostCapWarning, bulkResultSummary } from "../state/bulkQueue";
import BulkScheduleDialog from "../components/BulkScheduleDialog";
import DestinationPicker from "../components/DestinationPicker";
import { loadBulkDestinationIds, saveBulkDestinationIds } from "../state/destinations";
import { pickAndImportLocalFiles } from "../state/importLocal";

type Filter = "all" | "video" | "short";
type Sort = "newest" | "oldest" | "views-desc" | "views-asc" | "duration-desc" | "duration-asc" | "title-asc" | "title-desc";
type StatusFilter = "all" | "listed" | "downloaded" | "drafted" | "uploaded";

const SORTS: [Sort, string][] = [
  ["newest", "Newest first"],
  ["oldest", "Oldest first"],
  ["views-desc", "Most watched"],
  ["views-asc", "Least watched"],
  ["duration-desc", "Longest first"],
  ["duration-asc", "Shortest first"],
  ["title-asc", "Title A–Z"],
  ["title-desc", "Title Z–A"],
];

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

interface BulkFailure {
  video: Video;
  error: string;
  /** For queue retries: the slot this item was meant to get. */
  scheduledAt: string | null;
}
interface BulkFailures {
  kind: "download" | "draft" | "queue";
  items: BulkFailure[];
  doneCount: number;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export default function Library({
  channelId,
  channelTitle,
  channelPlatform,
  onOpenEditor,
}: {
  channelId: number | null;
  channelTitle: string | null;
  channelPlatform: Platform | null;
  onOpenEditor: () => void;
}) {
  const isIg = channelPlatform === "instagram";
  const shortLabel = isIg ? "Reels" : "Shorts";
  const shortSingular = isIg ? "Reel" : "Short";
  const [filter, setFilter] = useState<Filter>("all");
  const [sort, setSort] = useState<Sort>(() => (localStorage.getItem("instant-yt-sort") as Sort) || "newest");
  const [status, setStatus] = useState<StatusFilter>("all");
  const [query, setQuery] = useState("");
  const [videos, setVideos] = useState<Video[]>([]);
  const [loading, setLoading] = useState(false);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [preview, setPreview] = useState<Video | null>(null);
  const [progress, setProgress] = useState<Record<number, DownloadProgress>>({});
  const [error, setError] = useState<string | null>(null);
  const [selOpen, setSelOpen] = useState(false);
  const [bulkScheduleOpen, setBulkScheduleOpen] = useState(false);
  const [bulkFailures, setBulkFailures] = useState<BulkFailures | null>(null);
  const [igIngest, setIgIngest] = useState<IgIngestProgress | null>(null);
  const [bulkDelaySecs, setBulkDelaySecs] = useState(3);
  const [destinations, setDestinations] = useState<Destination[]>([]);
  const [bulkDestIds, setBulkDestIds] = useState<number[]>([]);
  useEffect(() => {
    void api.getSettings().then((st) => setBulkDelaySecs(st.bulkDelaySecs)).catch(() => undefined);
    void api.listDestinations().then((list) => {
      setDestinations(list);
      setBulkDestIds(loadBulkDestinationIds(list));
    }).catch(() => undefined);
  }, []);
  function changeBulkDestIds(ids: number[]) {
    setBulkDestIds(ids);
    saveBulkDestinationIds(ids);
  }
  const selRef = useRef<HTMLDivElement>(null);
  const job = useJob();
  const busy = job?.status === "running";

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

  // Instagram fetch streams in the background: rows land as they
  // arrive; reload the grid on each progress tick for this channel.
  useEffect(() => {
    const un = listen<IgIngestProgress>("ig-ingest-progress", (ev) => {
      if (ev.payload.channelId !== channelId) return;
      if (ev.payload.status === "running") {
        setIgIngest(ev.payload);
        void reload();
      } else {
        setIgIngest(null);
        if (ev.payload.status === "failed" && ev.payload.error) setError(ev.payload.error);
        void reload();
      }
    });
    return () => { void un.then((f) => f()); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channelId, filter]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") { setPreview(null); setSelOpen(false); }
    };
    const onDown = (e: MouseEvent) => {
      if (selRef.current && !selRef.current.contains(e.target as Node)) setSelOpen(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onDown);
    };
  }, []);

  // Popover closes itself when the selection empties.
  useEffect(() => { if (selected.size === 0) setSelOpen(false); }, [selected]);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = videos.filter((v) =>
      (status === "all" || v.state === status) &&
      (!q || v.title.toLowerCase().includes(q)));
    // Undated items sink to the end in both directions; id breaks ties
    // (ingest order is newest-first, so lower id = newer).
    const dateKey = (v: Video) => {
      const t = v.publishedAt ? Date.parse(v.publishedAt) : NaN;
      return Number.isNaN(t) ? null : t;
    };
    const byDate = (dir: 1 | -1) => (a: Video, b: Video) => {
      const da = dateKey(a); const db = dateKey(b);
      if (da === null && db === null) return dir * (a.id - b.id);
      if (da === null) return 1;
      if (db === null) return -1;
      return dir * (db - da) || a.id - b.id;
    };
    const sorted = [...list];
    switch (sort) {
      case "newest": sorted.sort(byDate(1)); break;
      case "oldest": sorted.sort(byDate(-1)); break;
      case "views-desc": sorted.sort((a, b) => (b.viewCount ?? -1) - (a.viewCount ?? -1)); break;
      case "views-asc": sorted.sort((a, b) => (a.viewCount ?? Infinity) - (b.viewCount ?? Infinity)); break;
      case "duration-desc": sorted.sort((a, b) => (b.durationS ?? -1) - (a.durationS ?? -1)); break;
      case "duration-asc": sorted.sort((a, b) => (a.durationS ?? Infinity) - (b.durationS ?? Infinity)); break;
      case "title-asc": sorted.sort((a, b) => a.title.localeCompare(b.title)); break;
      case "title-desc": sorted.sort((a, b) => b.title.localeCompare(a.title)); break;
    }
    return sorted;
  }, [videos, sort, status, query]);

  const counts = useMemo(() => ({
    all: videos.length,
    video: videos.filter((v) => v.kind === "video").length,
    short: videos.filter((v) => v.kind === "short").length,
  }), [videos]);

  const selectedVideos = useMemo(
    () => [...selected].map((id) => videos.find((v) => v.id === id)).filter((v): v is Video => !!v),
    [selected, videos],
  );

  function toggle(id: number) {
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  }

  /** Jittered pause between bulk downloads so a batch doesn't trip
   *  YouTube's 403 throttling (Settings: bulkDelaySecs, default 3s). */
  async function pace() {
    if (bulkDelaySecs > 0) await sleep(bulkDelaySecs * 1000 * (0.75 + Math.random() * 0.5));
  }

  function reportBulk(kind: BulkFailures["kind"], doneCount: number, failures: BulkFailure[], okLabel: string) {
    if (failures.length === 0) {
      setBulkFailures(null);
      jobDone(okLabel);
    } else {
      setBulkFailures({ kind, items: failures, doneCount });
      jobError(`${doneCount} done, ${failures.length} failed — see details below`);
      // Keep failures selected so they're visible in the grid.
      setSelected(new Set(failures.map((f) => f.video.id)));
    }
  }

  async function downloadSelected(items: Video[] = selectedVideos) {
    if (items.length === 0 || busy) return;
    setBulkFailures(null);
    jobStart("download", "Downloading", items.length);
    const failures: BulkFailure[] = [];
    let done = 0;
    let downloadedAny = false;
    for (let i = 0; i < items.length; i++) {
      const v = items[i];
      jobProgress(i, v.title);
      if (v.localPath) { done++; continue; } // already on disk
      if (downloadedAny) await pace();
      downloadedAny = true;
      try {
        await api.downloadVideo(v.id);
        done++;
      } catch (e) {
        // Continue past failures: one throttled video must not abort
        // the rest of the batch.
        failures.push({ video: v, error: String(e), scheduledAt: null });
      }
    }
    await reload();
    reportBulk("download", done, failures,
      `Downloaded ${done} video${done === 1 ? "" : "s"}`);
    if (failures.length === 0) setSelected(new Set());
  }

  async function draftSelected(items: Video[] = selectedVideos) {
    if (items.length === 0 || busy) return;
    setBulkFailures(null);
    jobStart("draft", "Preparing drafts", items.length);
    const failures: BulkFailure[] = [];
    let done = 0;
    let downloadedAny = false;
    for (let i = 0; i < items.length; i++) {
      const v = items[i];
      jobProgress(i, v.title);
      try {
        if (!v.localPath) {
          if (downloadedAny) await pace();
          downloadedAny = true;
          await api.downloadVideo(v.id);
        }
        await api.fetchVideoMeta(v.id).catch(() => undefined);
        await api.createDraft(v.id);
        done++;
      } catch (e) {
        failures.push({ video: v, error: String(e), scheduledAt: null });
      }
    }
    await reload();
    reportBulk("draft", done, failures,
      `${done} draft${done === 1 ? "" : "s"} ready in the editor`);
    if (failures.length === 0) {
      setSelected(new Set());
      onOpenEditor();
    }
  }

  /**
   * One-flow bulk post/schedule from the Library: download + draft each
   * selected video (in selection order), then bulk-enqueue the drafts.
   * `times` null = post all now. Individual failures are collected and
   * reported; the rest still queue.
   */
  async function draftAndQueue(times: Date[] | null, items: Video[] = selectedVideos) {
    if (items.length === 0 || busy) return;
    if (destinations.length > 0 && bulkDestIds.length === 0) {
      setError("Pick at least one destination channel for the bulk post.");
      return;
    }
    if (times === null) {
      const warning = await bulkPostCapWarning(items.length * Math.max(1, bulkDestIds.length));
      if (warning && !window.confirm(warning)) return;
    }
    setBulkFailures(null);
    jobStart("queue", times ? "Scheduling posts" : "Queueing posts", items.length);
    const failures: BulkFailure[] = [];
    const ready: { draftId: number; scheduledAt: string | null; destinationIds: number[] }[] = [];
    let downloadedAny = false;
    for (let i = 0; i < items.length; i++) {
      const v = items[i];
      const scheduledAt = times ? times[i].toISOString() : null;
      jobProgress(i, v.title);
      try {
        if (!v.localPath) {
          if (downloadedAny) await pace();
          downloadedAny = true;
          await api.downloadVideo(v.id);
        }
        await api.fetchVideoMeta(v.id).catch(() => undefined);
        ready.push({ draftId: (await api.createDraft(v.id)).id, scheduledAt, destinationIds: bulkDestIds });
      } catch (e) {
        failures.push({ video: v, error: String(e), scheduledAt });
      }
    }
    let summary = "";
    if (ready.length > 0) {
      try {
        const result = await api.bulkEnqueueDrafts(ready);
        summary = bulkResultSummary(result, times ? "Scheduled" : "Queued");
      } catch (e) {
        setError(String(e));
        summary = `Queueing failed: ${String(e)}`;
      }
    }
    setBulkScheduleOpen(false);
    await reload();
    reportBulk("queue", ready.length, failures, summary || "Nothing queued");
    if (failures.length === 0) setSelected(new Set());
  }

  function retryBulkFailures() {
    if (!bulkFailures || busy) return;
    const { kind, items } = bulkFailures;
    const videos = items.map((f) => f.video);
    if (kind === "download") void downloadSelected(videos);
    else if (kind === "draft") void draftSelected(videos);
    else {
      const times = items.some((f) => f.scheduledAt)
        ? items.map((f) => (f.scheduledAt ? new Date(f.scheduledAt) : new Date()))
        : null;
      void draftAndQueue(times, videos);
    }
  }

  if (channelId === null) {
    return (
      <div className="empty">
        <span className="empty-icon"><IconFilm size={30} /></span>
        <h3>No channel selected</h3>
        <p>Add a source channel from the sidebar and its videos and Shorts will land here, ready to pick from. Or import video files straight from this PC — you can also drag them onto the window.</p>
        <button className="primary" onClick={() => void pickAndImportLocalFiles().then((n) => { if (n > 0) onOpenEditor(); })}>
          <IconPlus size={15} /> Import local videos…
        </button>
      </div>
    );
  }

  return (
    <section>
      <header className="toolbar">
        <div>
          <h2>{channelTitle ?? "Library"}</h2>
          <div className="sub">
            {loading ? "Loading…" : `${visible.length.toLocaleString()} of ${videos.length.toLocaleString()} ${filter === "all" ? "items" : filter === "video" ? "videos" : shortLabel}`}
          </div>
        </div>
        <span className="spacer" />
        <div className="segmented" role="tablist" aria-label="Filter by type">
          {([["all", "All"], ["video", "Videos"], ["short", shortLabel]] as [Filter, string][]).map(([f, label]) => (
            <button key={f} role="tab" aria-selected={filter === f}
              className={filter === f ? "active" : ""} onClick={() => setFilter(f)}>
              {label}
              {filter === "all" && <span className="seg-count">{counts[f].toLocaleString()}</span>}
            </button>
          ))}
        </div>
        <input
          className="lib-search"
          type="search"
          placeholder="Search titles…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Search titles"
        />
        <select
          className="lib-select"
          value={status}
          onChange={(e) => setStatus(e.target.value as StatusFilter)}
          aria-label="Filter by status"
        >
          <option value="all">All statuses</option>
          <option value="listed">Not downloaded</option>
          <option value="downloaded">Downloaded</option>
          <option value="drafted">In editor</option>
          <option value="uploaded">Uploaded</option>
        </select>
        <select
          className="lib-select"
          value={sort}
          onChange={(e) => { const v = e.target.value as Sort; setSort(v); localStorage.setItem("instant-yt-sort", v); }}
          aria-label="Sort videos"
        >
          {SORTS.map(([v, label]) => <option key={v} value={v}>{label}</option>)}
        </select>
        <button onClick={() => void pickAndImportLocalFiles().then((n) => { if (n > 0) onOpenEditor(); })}
          title="Import video files from this PC as drafts (or drag them onto the window)">
          <IconPlus size={15} /> Import local
        </button>
        {isIg && (
          <button
            onClick={() => void api.fetchMoreChannel(channelId).catch((e) => setError(String(e)))}
            disabled={igIngest !== null}
            title="Fetch the next 200 older posts from Instagram (paced, takes a few minutes)"
          >
            <IconPlus size={15} /> Fetch more
          </button>
        )}
        <button
          onClick={() => void api.refreshChannel(channelId).then(reload).catch((e) => setError(String(e)))}
          disabled={igIngest !== null}
        >
          <IconRefresh size={15} /> Refresh
        </button>
      </header>

      {igIngest && (
        <div className="banner" role="status" aria-live="polite">
          <span className="spinner" />
          <span>
            Fetching from Instagram… {igIngest.fetched.toLocaleString()} videos so far.
            Requests are paced to avoid rate limits, so this takes a few minutes —
            you can keep working meanwhile.
          </span>
          <span className="spacer" />
          <button className="ghost" onClick={() => void api.cancelIgIngest(channelId)}>
            Cancel fetch
          </button>
        </div>
      )}

      {selected.size > 0 && (
        <div className="selection-dock" ref={selRef}>
          {selOpen && (
            <div className="sel-panel" role="dialog" aria-label="Selected videos">
              <div className="sel-panel-head">
                <span><span className="num accent-num">{selected.size}</span> selected</span>
                <button className="ghost" onClick={() => setSelected(new Set())}>
                  Clear all
                </button>
              </div>
              <div className="sel-list">
                {selectedVideos.map((v) => (
                  <div key={v.id} className="sel-item">
                    {v.thumbUrl
                      ? <img className="sel-thumb" src={v.thumbUrl} alt="" loading="lazy" decoding="async" />
                      : <span className="sel-thumb sel-thumb-fallback"><IconFilm size={16} /></span>}
                    <span className="sel-title">{v.title}</span>
                    <span className={v.kind === "short" ? "sel-kind short" : "sel-kind"}>
                      {v.kind === "short" ? shortSingular : "Video"}
                    </span>
                    <button className="ghost sel-remove" onClick={() => toggle(v.id)}
                      aria-label={`Remove ${v.title} from selection`} title="Remove from selection">
                      <IconX size={14} />
                    </button>
                  </div>
                ))}
              </div>
            </div>
          )}
          {destinations.length > 0 && (
            <div className="selection-dest-row">
              <span className="selection-dest-label">Post to</span>
              <DestinationPicker
                compact
                showHint={false}
                destinations={destinations}
                selectedIds={bulkDestIds}
                onChange={changeBulkDestIds}
              />
            </div>
          )}
          <div className="selection-bar">
            <button className="ghost sel-count" onClick={() => setSelOpen((o) => !o)}
              aria-expanded={selOpen} title="Show selected videos">
              <span>{selected.size}</span> selected
              <IconChevron size={13} className={selOpen ? "chev up" : "chev"} />
            </button>
            <button className="ghost" onClick={() => setSelected(new Set())}>
              <IconX size={14} /> Clear
            </button>
            {busy && job && (
              <span className="muted sel-busy">
                <span className="spinner" />
                {job.label} {Math.min(job.done + 1, job.total)} of {job.total}…
              </span>
            )}
            <button disabled={busy} onClick={() => void downloadSelected()}>
              <IconDownload size={15} /> Download
            </button>
            <button disabled={busy} onClick={() => void draftSelected()}>
              <IconSend size={15} /> Send to editor
            </button>
            <button disabled={busy} onClick={() => setBulkScheduleOpen(true)}
              title="Download, draft and schedule all selected in one flow">
              <IconClock size={15} /> Schedule selected…
            </button>
            <button className="primary" disabled={busy} onClick={() => void draftAndQueue(null)}
              title="Download, draft and queue all selected to post now">
              <IconUpload size={15} /> Post selected
            </button>
          </div>
        </div>
      )}
      {bulkScheduleOpen && (
        <BulkScheduleDialog
          items={selectedVideos.map((v) => ({ id: v.id, title: v.title }))}
          busy={busy}
          destinations={destinations}
          destinationIds={bulkDestIds}
          onDestinationIdsChange={changeBulkDestIds}
          onCancel={() => setBulkScheduleOpen(false)}
          onConfirm={(times) => void draftAndQueue(times)}
        />
      )}
      {error && (
        <div className="banner error" role="alert"><IconAlert size={16} /><span>{error}</span></div>
      )}
      {bulkFailures && (
        <div className="banner error" role="alert">
          <IconAlert size={16} />
          <span style={{ flex: 1, minWidth: 0 }}>
            <strong>
              {bulkFailures.doneCount} done, {bulkFailures.items.length} failed.
            </strong>{" "}
            The rest of the batch still went through.
            <span style={{ display: "block", marginTop: 6 }}>
              {bulkFailures.items.map((f) => (
                <span key={f.video.id} style={{ display: "block", overflowWrap: "anywhere" }}>
                  • {f.video.title} — {f.error}
                </span>
              ))}
            </span>
            <span style={{ display: "block", marginTop: 6 }}>
              Full yt-dlp errors are in downloads.log in the app-data folder.
              If you see HTTP 403, enable browser cookies in Settings.
            </span>
          </span>
          <button disabled={busy} onClick={retryBulkFailures}>
            <IconRefresh size={14} /> Retry failed
          </button>
          <button className="ghost" onClick={() => setBulkFailures(null)} aria-label="Dismiss">
            <IconX size={15} />
          </button>
        </div>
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
              ? `This channel has no videos listed. Try Refresh to re-fetch from ${isIg ? "Instagram" : "YouTube"}.`
              : `No ${filter === "video" ? "videos" : shortLabel} on this channel.`}
          </p>
        </div>
      ) : (
        <div className="grid">
          {visible.map((v, i) => {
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
                    ? <span className="badge short"><IconZap size={11} /> {shortSingular}</span>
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
                      {p.error && (
                        <span className="progress-label" style={{ color: "var(--warn, #fbbf24)" }}>
                          <span style={{ overflowWrap: "anywhere" }}>{p.error}</span>
                        </span>
                      )}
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
            <div className="preview-layout">
              <div className="preview-player">
                {preview.localPath ? (
                  <LocalPlayer videoId={preview.id} short={preview.kind === "short"} />
                ) : preview.platform === "instagram" ? (
                  <div className="ig-preview">
                    {preview.thumbUrl && (
                      <img src={preview.thumbUrl} alt="" loading="lazy" decoding="async" />
                    )}
                    <button onClick={() => void api.openUrl(preview.sourceUrl)}>
                      <IconExternal size={15} /> Watch on Instagram
                    </button>
                    <span className="muted">Download it to preview and edit here.</span>
                  </div>
                ) : (
                  <iframe
                    className={preview.kind === "short" ? "short" : undefined}
                    title={preview.title}
                    src={`https://www.youtube-nocookie.com/embed/${preview.ytVideoId}`}
                    allow="accelerometer; autoplay; encrypted-media; picture-in-picture"
                    allowFullScreen
                  />
                )}
              </div>
              <PreviewDescription video={preview} />
            </div>
            <div className="modal-foot">
              <span className="muted">
                {[fmtViews(preview.viewCount), fmtDate(preview.publishedAt),
                  preview.kind === "short" ? shortSingular : fmtDuration(preview.durationS)]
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

function Linkified({ text }: { text: string }) {
  const parts = text.split(/(https?:\/\/[^\s<>"']+)/g);
  return (
    <>
      {parts.map((part, i) =>
        /^https?:\/\//.test(part) ? (
          <a key={i} href={part.replace(/[.,;:!?)]+$/, "")} onClick={(e) => { e.preventDefault(); void api.openUrl(part.replace(/[.,;:!?)]+$/, "")); }}>
            {part}
          </a>
        ) : (
          <span key={i}>{part}</span>
        ))}
    </>
  );
}

function PreviewDescription({ video }: { video: Video }) {
  const [meta, setMeta] = useState<Video | null>(video.description !== null ? video : null);
  const [loading, setLoading] = useState(video.description === null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (video.description !== null) { setMeta(video); setLoading(false); return; }
    let live = true;
    setLoading(true);
    api.fetchVideoMeta(video.id)
      .then((v) => { if (live) { setMeta(v); setLoading(false); } })
      .catch(() => { if (live) { setFailed(true); setLoading(false); } });
    return () => { live = false; };
  }, [video.id]);
  const description = meta?.description ?? video.description;
  const tags = meta?.tags ?? video.tags;
  return (
    <div className="preview-desc">
      <h4>Description</h4>
      {loading ? (
        <div aria-busy="true">
          <div className="skeleton" style={{ height: 13, width: "92%" }} />
          <div className="skeleton" style={{ height: 13, width: "78%", marginTop: 8 }} />
          <div className="skeleton" style={{ height: 13, width: "55%", marginTop: 8 }} />
        </div>
      ) : description ? (
        <div className="preview-desc-text"><Linkified text={description} /></div>
      ) : (
        <p className="muted">{failed ? "Couldn't fetch the description." : "No description on this video."}</p>
      )}
      {tags && tags.length > 0 && (
        <div className="preview-tags">
          {tags.map((t) => <span key={t} className="tag-chip">{t}</span>)}
        </div>
      )}
    </div>
  );
}

function LocalPlayer({ videoId, short }: { videoId: number; short: boolean }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => { void api.previewUrl(videoId).then(setSrc).catch(() => setSrc(null)); }, [videoId]);
  if (!src) return <div className="skeleton" style={{ aspectRatio: short ? "9/16" : "16/9", maxWidth: short ? 360 : undefined, margin: "0 auto" }} />;
  return <video className={short ? "short" : undefined} src={src} controls autoPlay />;
}
