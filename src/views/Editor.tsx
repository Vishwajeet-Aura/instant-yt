import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { Draft } from "../types";
import {
  IconAlert, IconCheck, IconChevron, IconClock, IconEditor, IconFilm, IconImage,
  IconSave, IconTrash, IconUpload,
} from "../icons";
import { useJob } from "../state/job";

/* ---------- persisted layout helpers ---------- */

function loadNum(key: string, fallback: number): number {
  const v = Number(localStorage.getItem(key));
  return Number.isFinite(v) && v > 0 ? v : fallback;
}

/** Pointer-drag helper: calls onMove with total dx from drag start. */
function startDrag(e: ReactPointerEvent, onMove: (dx: number) => void, onEnd: () => void) {
  e.preventDefault();
  const startX = e.clientX;
  const move = (ev: PointerEvent) => onMove(ev.clientX - startX);
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    document.body.classList.remove("dragging-x");
    onEnd();
  };
  document.body.classList.add("dragging-x");
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}

/** Collapsible editor panel; collapse state persists per panel id. */
function Panel({ id, title, icon, className, children }: {
  id: string; title: string; icon: ReactNode; className?: string; children: ReactNode;
}) {
  const [collapsed, setCollapsed] = useState<boolean>(() => {
    try { return !!JSON.parse(localStorage.getItem("instant-yt-editor-collapsed") || "{}")[id]; }
    catch { return false; }
  });
  function toggle() {
    setCollapsed((c) => {
      try {
        const map = JSON.parse(localStorage.getItem("instant-yt-editor-collapsed") || "{}");
        map[id] = !c;
        localStorage.setItem("instant-yt-editor-collapsed", JSON.stringify(map));
      } catch { /* storage unavailable */ }
      return !c;
    });
  }
  return (
    <div className={`panel${className ? ` ${className}` : ""}${collapsed ? " collapsed" : ""}`}>
      <button type="button" className="panel-head" onClick={toggle} aria-expanded={!collapsed}>
        {icon}
        <span className="panel-title">{title}</span>
        <IconChevron size={15} className="panel-chev" />
      </button>
      <div className="panel-body"><div className="panel-body-inner">{children}</div></div>
    </div>
  );
}

export default function Editor() {
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const [loading, setLoading] = useState(true);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [frames, setFrames] = useState<string[]>([]);
  const [grabbing, setGrabbing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const job = useJob();
  const [railW, setRailW] = useState(() => loadNum("instant-yt-editor-rail-w", 272));
  const [rightW, setRightW] = useState(() => loadNum("instant-yt-editor-right-w", 340));
  const [descH, setDescH] = useState<number | null>(() => {
    const v = Number(localStorage.getItem("instant-yt-editor-desc-h"));
    return Number.isFinite(v) && v > 0 ? v : null;
  });
  const [wide, setWide] = useState(() => window.innerWidth > 1080);
  const railWRef = useRef(railW);
  const rightWRef = useRef(rightW);
  const activeIdRef = useRef<number | null>(null);
  activeIdRef.current = activeId;

  const active = drafts.find((d) => d.id === activeId) ?? null;

  async function reload() {
    try {
      const list = await api.listDrafts();
      // Keep unsaved local edits on the active draft when a background
      // job refresh streams new drafts in.
      setDrafts((prev) => list.map((d) => {
        const local = prev.find((x) => x.id === d.id);
        return local && d.id === activeIdRef.current ? local : d;
      }));
      if (activeId === null && list.length > 0) setActiveId(list[0].id);
    } catch (e) { setError(String(e)); }
    finally { setLoading(false); }
  }
  useEffect(() => { void reload(); }, []);

  useEffect(() => {
    const onResize = () => setWide(window.innerWidth > 1080);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // Drafts stream in while a send-to-editor job runs; refresh as each lands.
  const jobSeq = job?.seq;
  const jobKind = job?.kind;
  useEffect(() => {
    if (jobKind === "draft") void reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jobSeq, jobKind]);

  function patch(p: Partial<Draft>) {
    if (!active) return;
    setNotice(null);
    setDrafts((ds) => ds.map((d) => (d.id === active.id ? { ...d, ...p } : d)));
  }

  async function save() {
    if (!active) return;
    try {
      const saved = await api.saveDraft(active);
      setDrafts((ds) => ds.map((d) => (d.id === saved.id ? saved : d)));
      setNotice("Draft saved.");
    } catch (e) { setError(String(e)); }
  }

  async function uploadThumbnail() {
    if (!active) return;
    const picked = await open({ filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp"] }] });
    if (typeof picked !== "string") return;
    try {
      const saved = await api.setDraftThumbnail(active.id, picked);
      setDrafts((ds) => ds.map((d) => (d.id === saved.id ? saved : d)));
      setNotice("Thumbnail updated.");
    } catch (e) { setError(String(e)); }
  }

  async function grabFrames() {
    if (!active) return;
    setGrabbing(true);
    try { setFrames(await api.extractFrames(active.videoId, 8)); }
    catch (e) { setError(String(e)); }
    finally { setGrabbing(false); }
  }

  async function pickFrame(path: string) {
    if (!active) return;
    try {
      const saved = await api.setDraftThumbnail(active.id, path);
      setDrafts((ds) => ds.map((d) => (d.id === saved.id ? saved : d)));
      setNotice("Thumbnail set from frame.");
    } catch (e) { setError(String(e)); }
  }

  const [scheduleAt, setScheduleAt] = useState("");
  const [queueing, setQueueing] = useState(false);

  function presetTime(kind: string): string {
    const d = new Date();
    if (kind === "10m") d.setMinutes(d.getMinutes() + 10);
    else if (kind === "30m") d.setMinutes(d.getMinutes() + 30);
    else if (kind === "1h") d.setHours(d.getHours() + 1);
    else if (kind === "3h") d.setHours(d.getHours() + 3);
    else if (kind === "tomorrow-9") { d.setDate(d.getDate() + 1); d.setHours(9, 0, 0, 0); }
    else if (kind === "tomorrow-18") { d.setDate(d.getDate() + 1); d.setHours(18, 0, 0, 0); }
    else if (kind === "tomorrow-21") { d.setDate(d.getDate() + 1); d.setHours(21, 0, 0, 0); }
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  async function queue(scheduledAt: string | null) {
    if (!active || queueing) return;
    if (scheduledAt !== null && new Date(scheduledAt).getTime() <= Date.now()) {
      setError("Pick a time in the future — a past time would post immediately.");
      return;
    }
    setQueueing(true);
    try {
      await api.saveDraft(active);
      if (scheduledAt === null) await api.postNow(active.id);
      else await api.enqueueDraft(active.id, scheduledAt);
      setNotice(scheduledAt === null ? "Queued to post now." : "Added to scheduled queue.");
    } catch (e) { setError(String(e)); }
    finally { setQueueing(false); }
  }

  const jobBanner = job && (job.status === "running" || job.status === "error") ? (
    <div className={job.status === "error" ? "banner error inline job-banner" : "banner inline job-banner"} role="status">
      {job.status === "running" ? <span className="spinner" /> : <IconAlert size={16} />}
      <span className="job-banner-text">
        {job.status === "running"
          ? <>{job.label} {Math.min(job.done + 1, job.total)} of {job.total}
              {job.currentTitle && <> — <span className="job-banner-title">{job.currentTitle}</span></>}</>
          : <>Job failed{job.error ? `: ${job.error}` : ""}</>}
      </span>
      {job.status === "running" && (
        <span className="progress job-banner-progress">
          <span style={{ width: `${job.total > 0 ? Math.round((job.done / job.total) * 100) : 0}%` }} />
        </span>
      )}
    </div>
  ) : null;

  if (loading) {
    return (
      <div className="editor" aria-busy="true">
        <div className="draft-rail" style={{ width: railW }}>
        <div
          className="resize-handle rail-handle"
          role="separator" aria-orientation="vertical" aria-label="Resize drafts list"
          title="Drag to resize"
          onPointerDown={(e) => {
            const start = railWRef.current;
            startDrag(e,
              (dx) => { const w = Math.min(440, Math.max(200, start + dx)); railWRef.current = w; setRailW(w); },
              () => localStorage.setItem("instant-yt-editor-rail-w", String(railWRef.current)));
          }}
        />
          <div className="skeleton" style={{ height: 14, width: "45%", marginBottom: 14 }} />
          {Array.from({ length: 4 }).map((_, i) => (
            <div key={i} className="skeleton" style={{ height: 54, marginBottom: 8 }} />
          ))}
        </div>
        <div className="draft-main"><div className="draft-scroll">
          <div className="skeleton" style={{ height: 26, width: "40%", marginBottom: 24 }} />
          <div className="skeleton" style={{ height: 180, marginBottom: 18 }} />
          <div className="skeleton" style={{ height: 180 }} />
        </div></div>
      </div>
    );
  }

  if (drafts.length === 0) {
    return (
      <>
      {jobBanner && <div className="editor-job-wrap">{jobBanner}</div>}
      <div className="empty">
        <span className="empty-icon"><IconEditor size={30} /></span>
        <h3>No drafts yet</h3>
        <p>Select videos in the Library and send them here. Each one becomes a draft you can retitle, re-thumbnail, and queue for the destination channel.</p>
      </div>
      </>
    );
  }

  const tagsLen = active ? active.tags.join(",").length : 0;

  return (
    <section className="editor">
      <div className="draft-rail" style={{ width: railW }}>
        <div
          className="resize-handle rail-handle"
          role="separator" aria-orientation="vertical" aria-label="Resize drafts list"
          title="Drag to resize"
          onPointerDown={(e) => {
            const start = railWRef.current;
            startDrag(e,
              (dx) => { const w = Math.min(440, Math.max(200, start + dx)); railWRef.current = w; setRailW(w); },
              () => localStorage.setItem("instant-yt-editor-rail-w", String(railWRef.current)));
          }}
        />
        <div className="side-label">Drafts<span className="num">{drafts.length}</span></div>
        {drafts.map((d) => (
          <button key={d.id} className={d.id === activeId ? "draft active" : "draft"}
            onClick={() => { setActiveId(d.id); setFrames([]); setNotice(null); }}>
            <span className="draft-title">{d.title || "(untitled)"}</span>
            <span className="draft-sub">
              <span style={{ textTransform: "capitalize" }}>{d.privacy}</span>
              <span className="dot" />
              <span>{d.thumbPath ? "Thumbnail set" : "No thumbnail"}</span>
            </span>
          </button>
        ))}
      </div>

      {active && (
        <div className="draft-main">
          <div className="draft-scroll">
            {jobBanner}
            <div className="draft-head">
              <h2>Edit draft</h2>
              <button onClick={() => void save()}><IconSave size={15} /> Save draft</button>
              <button className="danger" onClick={() => void api.deleteDraft(active.id).then(reload)}>
                <IconTrash size={15} /> Delete
              </button>
            </div>

            {error && <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>}
            {notice && <div className="banner ok inline"><IconCheck size={16} /><span>{notice}</span></div>}

            <div className="draft-cols"
              style={wide ? { gridTemplateColumns: `minmax(0, 1fr) 12px ${rightW}px` } : undefined}>
              <div>
                <Panel id="details" title="Details" icon={<IconEditor size={16} />}>
                  <label className="field">
                    <span className="field-head">Title
                      <span className={active.title.length > 100 ? "count over" : "count"}>{active.title.length} / 100</span>
                    </span>
                    <input value={active.title} maxLength={100} placeholder="Video title on the new channel"
                      onChange={(e) => patch({ title: e.target.value })} />
                  </label>
                  <label className="field">
                    <span className="field-head">Description
                      <span className={active.description.length > 5000 ? "count over" : "count"}>{active.description.length.toLocaleString()} / 5,000</span>
                    </span>
                    <textarea rows={9} value={active.description} maxLength={5000}
                      className="desc-area"
                      style={descH ? { height: descH } : undefined}
                      placeholder="What viewers see under the video…"
                      onMouseUp={(e) => {
                        const h = e.currentTarget.offsetHeight;
                        setDescH(h);
                        localStorage.setItem("instant-yt-editor-desc-h", String(h));
                      }}
                      onChange={(e) => patch({ description: e.target.value })} />
                  </label>
                  <label className="field">
                    <span className="field-head">Affiliate / extra links</span>
                    <textarea rows={3} value={active.links.join("\n")}
                      placeholder={"https://…\nhttps://…"}
                      onChange={(e) => patch({ links: e.target.value.split("\n").filter(Boolean) })} />
                    <span className="field-hint">One per line. Appended to the description on upload.</span>
                  </label>
                  <label className="field" style={{ marginBottom: 0 }}>
                    <span className="field-head">Tags
                      <span className={tagsLen > 500 ? "count over" : "count"}>{tagsLen} / 500</span>
                    </span>
                    <input value={active.tags.join(", ")} placeholder="gaming, montage, highlights"
                      onChange={(e) => patch({ tags: e.target.value.split(",").map((t) => t.trim()).filter(Boolean) })} />
                    <span className="field-hint">Comma separated.</span>
                  </label>
                </Panel>

                <Panel id="visibility" title="Visibility" icon={<IconFilm size={16} />}>
                  <div className="privacy-row">
                    <label className="field">
                      <span className="field-head">Privacy</span>
                      <select value={active.privacy}
                        onChange={(e) => patch({ privacy: e.target.value as Draft["privacy"] })}>
                        <option value="public">Public</option>
                        <option value="unlisted">Unlisted</option>
                        <option value="private">Private</option>
                      </select>
                    </label>
                    <label className="check">
                      <input type="checkbox" className="checkbox" checked={active.madeForKids}
                        onChange={(e) => patch({ madeForKids: e.target.checked })} />
                      Made for kids
                    </label>
                  </div>
                </Panel>
              </div>

              {wide && (
                <div
                  className="resize-handle col-handle"
                  role="separator" aria-orientation="vertical" aria-label="Resize editor columns"
                  title="Drag to resize"
                  onPointerDown={(e) => {
                    const start = rightWRef.current;
                    startDrag(e,
                      (dx) => { const w = Math.min(560, Math.max(260, start - dx)); rightWRef.current = w; setRightW(w); },
                      () => localStorage.setItem("instant-yt-editor-right-w", String(rightWRef.current)));
                  }}
                />
              )}

              <div>
                <Panel id="thumbnail" title="Thumbnail" icon={<IconImage size={16} />}>
                  <div className="thumb-preview">
                    {active.thumbPath
                      ? <img src={`http://127.0.0.1:47331/file?path=${encodeURIComponent(active.thumbPath)}`} alt="Current thumbnail" />
                      : <span style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 8 }}>
                          <IconImage size={30} />
                          <span style={{ fontSize: 12.5 }}>No thumbnail yet</span>
                        </span>}
                  </div>
                  {active.thumbPath && <div className="thumb-path">{active.thumbPath}</div>}
                  <div className="row">
                    <button onClick={() => void uploadThumbnail()}><IconUpload size={15} /> Upload / replace</button>
                    <button onClick={() => void grabFrames()} disabled={grabbing}>
                      {grabbing ? <span className="spinner" /> : <IconFilm size={15} />}
                      {grabbing ? "Grabbing…" : "Pick from frames"}
                    </button>
                  </div>
                  {frames.length > 0 && (
                    <div className="frames">
                      {frames.map((f) => (
                        <button key={f} onClick={() => void pickFrame(f)} title="Use this frame">
                          <img src={`http://127.0.0.1:47331/file?path=${encodeURIComponent(f)}`} alt="" loading="lazy" decoding="async" />
                        </button>
                      ))}
                    </div>
                  )}
                </Panel>

                <Panel id="publish" title="Publish" icon={<IconUpload size={16} />} className="publish-panel">
                  <div className="row actions">
                    <button className="primary" disabled={queueing} onClick={() => void queue(null)}>
                      <IconUpload size={16} /> Post now
                    </button>
                  </div>
                  <div className="schedule-box">
                    <label className="schedule-label" htmlFor="schedule-at">
                      <IconClock size={14} /> Schedule for
                    </label>
                    <input
                      id="schedule-at"
                      type="datetime-local"
                      className="schedule-input"
                      value={scheduleAt}
                      min={presetTime("now").slice(0, 16)}
                      onChange={(e) => setScheduleAt(e.target.value)}
                    />
                    <div className="schedule-presets">
                      {([["10m", "In 10 min"], ["30m", "In 30 min"], ["1h", "In 1 hour"], ["3h", "In 3 hours"], ["tomorrow-9", "Tomorrow 9 AM"], ["tomorrow-18", "Tomorrow 6 PM"], ["tomorrow-21", "Tomorrow 9 PM"]] as [string, string][]).map(([kind, label]) => (
                        <button key={kind} type="button" className="preset-chip" onClick={() => setScheduleAt(presetTime(kind))}>
                          {label}
                        </button>
                      ))}
                    </div>
                    <button
                      disabled={!scheduleAt || queueing}
                      onClick={() => void queue(new Date(scheduleAt).toISOString())}
                    >
                      <IconClock size={15} /> Add to scheduled queue
                    </button>
                    <p className="field-hint">
                      Scheduled uploads run while the app is open. If it's closed at the scheduled time, they post on next launch.
                    </p>
                  </div>
                  <p className="field-hint" style={{ marginTop: 12 }}>
                    Posting saves the draft first, then queues the upload to your destination channel.
                  </p>
                </Panel>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
