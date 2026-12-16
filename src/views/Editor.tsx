import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { Destination, Draft } from "../types";
import {
  IconAlert, IconCheck, IconClock, IconEditor, IconFilm, IconGrip, IconImage,
  IconSave, IconSend, IconTrash, IconUpload, IconX,
IconPlus, } from "../icons";
import { jobDone, jobError, jobProgress, jobStart, useJob } from "../state/job";
import { uploadProgressLabel, useUpload } from "../state/upload";
import { bulkPostCapWarning, bulkResultSummary } from "../state/bulkQueue";
import BulkScheduleDialog from "../components/BulkScheduleDialog";
import DestinationPicker from "../components/DestinationPicker";
import {
  destinationSummary, loadBulkDestinationIds, saveBulkDestinationIds,
} from "../state/destinations";
import { pickAndImportLocalFiles } from "../state/importLocal";
import { useReorder } from "../state/useReorder";
import Panel from "../components/Panel";
import VideoEditPanel from "../components/VideoEditPanel";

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

export default function Editor() {
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const [loading, setLoading] = useState(true);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [frames, setFrames] = useState<string[]>([]);
  const [grabbing, setGrabbing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [checked, setChecked] = useState<Set<number>>(new Set());
  const [bulkScheduleOpen, setBulkScheduleOpen] = useState(false);
  const [bulkBusy, setBulkBusy] = useState(false);
  const [destinations, setDestinations] = useState<Destination[]>([]);
  const [bulkDestIds, setBulkDestIds] = useState<number[]>([]);
  useEffect(() => {
    void api.listDestinations().then((list) => {
      setDestinations(list);
      setBulkDestIds(loadBulkDestinationIds(list));
    }).catch(() => undefined);
  }, []);
  function changeBulkDestIds(ids: number[]) {
    setBulkDestIds(ids);
    saveBulkDestinationIds(ids);
  }
  const lastCheckedRef = useRef<number | null>(null);
  const job = useJob();
  const upload = useUpload();
  const [railW, setRailW] = useState(() => loadNum("instant-yt-editor-rail-w", 272));
  const [rightW, setRightW] = useState(() => loadNum("instant-yt-editor-right-w", 340));
  const [descH, setDescH] = useState<number | null>(() => {
    const v = Number(localStorage.getItem("instant-yt-editor-desc-h"));
    return Number.isFinite(v) && v > 0 ? v : null;
  });
  const [wide, setWide] = useState(() => window.innerWidth > 1080);
  const [tab, setTab] = useState<"video" | "details">(() =>
    localStorage.getItem("instant-yt-editor-tab") === "details" ? "details" : "video");
  function switchTab(t: "video" | "details") {
    setTab(t);
    localStorage.setItem("instant-yt-editor-tab", t);
  }
  const railWRef = useRef(railW);
  const rightWRef = useRef(rightW);
  const activeIdRef = useRef<number | null>(null);
  activeIdRef.current = activeId;

  const draftReorder = useReorder(drafts, (next) => {
    setDrafts(next);
    api.reorderDrafts(next.map((d) => d.id)).catch((e) => {
      setError(String(e));
      void reload();
    });
  });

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

  async function removeDraft(d: Draft) {
    if (!window.confirm(`Remove "${d.title || "(untitled)"}" from the editor? The downloaded file stays on disk; only this draft is deleted.`)) return;
    try {
      await api.deleteDraft(d.id);
      setDrafts((ds) => {
        const idx = ds.findIndex((x) => x.id === d.id);
        const next = ds.filter((x) => x.id !== d.id);
        if (activeIdRef.current === d.id) {
          const replacement = next[Math.min(idx, next.length - 1)] ?? null;
          setActiveId(replacement ? replacement.id : null);
          setFrames([]);
        }
        return next;
      });
      setChecked((c) => { const n = new Set(c); n.delete(d.id); return n; });
      setNotice("Draft removed.");
      setError(null);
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
  // Raw tags text so commas can be typed (parsed value would eat them).
  const [tagsText, setTagsText] = useState("");
  const tagsDraftRef = useRef<number | null>(null);
  // Same for links: the parsed join would eat the Enter key, so a second
  // link could never be typed on its own line.
  const [linksText, setLinksText] = useState("");
  const linksDraftRef = useRef<number | null>(null);
  const linksFocusedRef = useRef(false);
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
    if (scheduledAt !== null && new Date(scheduledAt).getTime() <= Date.now() + 5 * 60_000) {
      setError("Pick a time at least 5 minutes ahead — the upload needs to finish before YouTube can schedule the publish.");
      return;
    }
    if (destinations.length > 0 && active.destinationIds.length === 0) {
      setError("Pick at least one destination channel in the Publish panel.");
      return;
    }
    setQueueing(true);
    try {
      await api.saveDraft(active);
      const rows = scheduledAt === null
        ? await api.postNow(active.id, active.destinationIds)
        : await api.enqueueDraft(active.id, scheduledAt, active.destinationIds);
      const where = destinationSummary(destinations, rows.map((r) => r.destinationId ?? -1));
      setNotice(scheduledAt === null
        ? `Queued to post now to ${where}.`
        : `Uploading now to ${where} — YouTube will publish ${rows.length > 1 ? "them" : "it"} ${new Date(scheduledAt).toLocaleString()}.`);
    } catch (e) { setError(String(e)); }
    finally { setQueueing(false); }
  }

  /* ---------- bulk selection / posting / scheduling ---------- */

  const checkedDrafts = drafts.filter((d) => checked.has(d.id));

  function toggleChecked(index: number, shiftKey: boolean) {
    const draft = drafts[index];
    if (!draft) return;
    setChecked((prev) => {
      const next = new Set(prev);
      const target = !prev.has(draft.id);
      if (shiftKey && lastCheckedRef.current !== null) {
        const [a, b] = [Math.min(lastCheckedRef.current, index), Math.max(lastCheckedRef.current, index)];
        for (let i = a; i <= b; i++) {
          if (target) next.add(drafts[i].id); else next.delete(drafts[i].id);
        }
      } else if (target) next.add(draft.id);
      else next.delete(draft.id);
      return next;
    });
    lastCheckedRef.current = index;
  }

  /** Save the active draft first if it's in the batch (unsaved edits). */
  async function saveActiveIfChecked() {
    if (active && checked.has(active.id)) await api.saveDraft(active);
  }

  async function bulkEnqueue(times: (Date | null)[], verb: string) {
    const items = checkedDrafts;
    if (items.length === 0 || bulkBusy) return;
    setBulkBusy(true);
    jobStart("queue", verb === "Queued" ? "Queueing posts" : "Scheduling posts", items.length);
    try {
      await saveActiveIfChecked();
      jobProgress(items.length - 1, items[items.length - 1].title);
      const result = await api.bulkEnqueueDrafts(
        items.map((d, i) => ({
          draftId: d.id,
          scheduledAt: times[i] ? times[i]!.toISOString() : null,
          destinationIds: bulkDestIds,
        })),
      );
      const summary = bulkResultSummary(result, verb);
      jobDone(summary);
      setNotice(summary + ". See Destination for the queue.");
      setError(null);
      setChecked(new Set());
      setBulkScheduleOpen(false);
    } catch (e) {
      jobError(String(e));
      setError(String(e));
    } finally { setBulkBusy(false); }
  }

  async function bulkPostNow() {
    if (checkedDrafts.length === 0 || bulkBusy) return;
    if (destinations.length > 0 && bulkDestIds.length === 0) {
      setError("Pick at least one destination channel for the bulk post.");
      return;
    }
    const warning = await bulkPostCapWarning(checkedDrafts.length * Math.max(1, bulkDestIds.length));
    if (warning && !window.confirm(warning)) return;
    await bulkEnqueue(checkedDrafts.map(() => null), "Queued");
  }

  async function bulkDelete() {
    const items = checkedDrafts;
    if (items.length === 0 || bulkBusy) return;
    if (!window.confirm(
      `Delete ${items.length} draft${items.length === 1 ? "" : "s"}? Downloaded files stay on disk; any queued uploads for them are removed too.`,
    )) return;
    setBulkBusy(true);
    jobStart("queue", "Deleting drafts", items.length);
    try {
      const n = await api.deleteDrafts(items.map((d) => d.id));
      jobDone(`Deleted ${n} draft${n === 1 ? "" : "s"}`);
      setChecked(new Set());
      if (activeId !== null && items.some((d) => d.id === activeId)) {
        const remaining = drafts.filter((d) => !items.some((x) => x.id === d.id));
        setActiveId(remaining[0]?.id ?? null);
        setFrames([]);
      }
      await reload();
      setNotice(`Deleted ${n} draft${n === 1 ? "" : "s"}.`);
      setError(null);
    } catch (e) {
      jobError(String(e));
      setError(String(e));
    } finally { setBulkBusy(false); }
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
        <p>Select videos in the Library and send them here, or import video files from this PC — drag them onto the window, or pick them. Each one becomes a draft you can edit and queue for your channels.</p>
        <button className="primary" onClick={() => void pickAndImportLocalFiles().then(() => void reload())}>
          <IconPlus size={15} /> Import local videos…
        </button>
      </div>
      </>
    );
  }

  if (active && tagsDraftRef.current !== active.id) {
    tagsDraftRef.current = active.id;
    setTagsText(active.tags.join(", "));
  }
  if (active && linksDraftRef.current !== active.id) {
    linksDraftRef.current = active.id;
    setLinksText(active.links.join("\n"));
  } else if (
    active && !linksFocusedRef.current &&
    linksText.split("\n").map((l) => l.trim()).filter(Boolean).join("\n") !==
      active.links.map((l) => l.trim()).filter(Boolean).join("\n")
  ) {
    // Links changed outside the textarea (e.g. extraction backfill) while
    // it isn't being edited — resync instead of showing stale text.
    setLinksText(active.links.join("\n"));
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
        <div className="rail-select-row">
          <label className="check">
            <input
              type="checkbox" className="checkbox"
              checked={checked.size === drafts.length && drafts.length > 0}
              ref={(el) => { if (el) el.indeterminate = checked.size > 0 && checked.size < drafts.length; }}
              onChange={(e) => setChecked(e.target.checked ? new Set(drafts.map((d) => d.id)) : new Set())}
              aria-label="Select all drafts"
            />
            Select all
          </label>
          {checked.size > 0 && (
            <span className="muted num">{checked.size} selected</span>
          )}
        </div>
        {drafts.map((d, index) => (
          <div key={d.id}
            className={(d.id === activeId ? "draft-wrap active" : "draft-wrap") + draftReorder.rowClass(d)}
            {...draftReorder.rowProps(d)}>
            <span className="drag-grip" aria-hidden="true"><IconGrip size={14} /></span>
            <input
              type="checkbox" className="checkbox draft-check"
              checked={checked.has(d.id)}
              aria-label={`Select draft ${d.title || "(untitled)"} for bulk actions`}
              title="Select for bulk post / schedule (Shift-click for a range)"
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => toggleChecked(index, (e.nativeEvent as MouseEvent).shiftKey)}
            />
            <button className={d.id === activeId ? "draft active" : "draft"}
              title="Drag to reorder · Alt+↑/↓ moves"
              onClick={() => { setActiveId(d.id); setFrames([]); setNotice(null); }}>
              <span className="draft-title">{d.title || "(untitled)"}</span>
              <span className="draft-sub">
                <span style={{ textTransform: "capitalize" }}>{d.privacy}</span>
                <span className="dot" />
                <span>{d.thumbPath ? "Thumbnail set" : "No thumbnail"}</span>
                {d.editedPath && <><span className="dot" /><span className="draft-edited">Edited</span></>}
                {destinations.length > 1 && d.destinationIds.length > 0 && (
                  <span className="draft-dests" title={`Posts to ${destinationSummary(destinations, d.destinationIds)}`}>
                    {d.destinationIds.slice(0, 3).map((id) => {
                      const dest = destinations.find((x) => x.id === id);
                      return dest?.avatarUrl
                        ? <img key={id} className="draft-dest-avatar" src={dest.avatarUrl} alt="" decoding="async" />
                        : <span key={id} className="draft-dest-avatar fallback">{dest?.title.charAt(0).toUpperCase() ?? "?"}</span>;
                    })}
                    {d.destinationIds.length > 3 && <span className="draft-dest-more">+{d.destinationIds.length - 3}</span>}
                  </span>
                )}
              </span>
            </button>
            <button
              className="draft-remove"
              aria-label={`Remove draft ${d.title || "(untitled)"}`}
              title="Remove draft"
              onClick={() => void removeDraft(d)}
            >
              <IconTrash size={14} />
            </button>
          </div>
        ))}
      </div>

      {active && (
        <div className="draft-main">
          <div className="draft-scroll">
            {jobBanner}
            <div className="draft-head">
              <h2>Edit draft</h2>
              <button onClick={() => void save()}><IconSave size={15} /> Save draft</button>
              <button className="danger" onClick={() => void removeDraft(active)}>
                <IconTrash size={15} /> Delete
              </button>
            </div>

            {error && <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>}
            {notice && <div className="banner ok inline"><IconCheck size={16} /><span>{notice}</span></div>}

            <div className="segmented editor-tabs" role="tablist" aria-label="Editor pages"
              onKeyDown={(e) => {
                if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
                e.preventDefault();
                const next = tab === "video" ? "details" : "video";
                switchTab(next);
                document.getElementById(`editor-tab-${next}`)?.focus();
              }}>
              <button id="editor-tab-video" role="tab" aria-selected={tab === "video"}
                tabIndex={tab === "video" ? 0 : -1}
                className={tab === "video" ? "active" : ""} onClick={() => switchTab("video")}>
                Video edit
              </button>
              <button id="editor-tab-details" role="tab" aria-selected={tab === "details"}
                tabIndex={tab === "details" ? 0 : -1}
                className={tab === "details" ? "active" : ""} onClick={() => switchTab("details")}>
                Details
              </button>
            </div>

            <div role="tabpanel" aria-labelledby="editor-tab-video" hidden={tab !== "video"}>
              <VideoEditPanel
                draft={active}
                visible={tab === "video"}
                onDraftChange={(d) => setDrafts((ds) => ds.map((x) => (x.id === d.id ? d : x)))}
                onNotice={(msg) => { setNotice(msg); setError(null); }}
                onError={(msg) => setError(msg)}
              />
            </div>

            <div role="tabpanel" aria-labelledby="editor-tab-details" hidden={tab !== "details"}>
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
                    <textarea rows={3} value={linksText}
                      placeholder={"https://…\nhttps://…"}
                      onFocus={() => { linksFocusedRef.current = true; }}
                      onBlur={() => { linksFocusedRef.current = false; setLinksText(active.links.join("\n")); }}
                      onChange={(e) => { setLinksText(e.target.value); patch({ links: e.target.value.split("\n").map((l) => l.trim()).filter(Boolean) }); }} />
                    <span className="field-hint">
                      One per line. {active.links.length > 0
                        ? `${active.links.length} link${active.links.length === 1 ? "" : "s"} extracted from the original description. `
                        : ""}
                      Appended on upload only if not already in the description.
                    </span>
                  </label>
                  <label className="field">
                    <span className="field-head">Auto-comment (optional override)</span>
                    <textarea rows={2} value={active.commentText ?? ""}
                      placeholder={"Leave empty to use the Settings template with these links"}
                      onChange={(e) => patch({ commentText: e.target.value || null })} />
                    <span className="field-hint">
                      Posted as a comment right after upload (pin it in Studio —
                      the API can't pin). {"{links}"} and {"{title}"} placeholders work here too.
                    </span>
                  </label>
                  <label className="field" style={{ marginBottom: 0 }}>
                    <span className="field-head">Tags
                      <span className={tagsLen > 500 ? "count over" : "count"}>{tagsLen} / 500</span>
                    </span>
                    <input value={tagsText} placeholder="gaming, montage, highlights"
                      onChange={(e) => { setTagsText(e.target.value); patch({ tags: e.target.value.split(",").map((t) => t.trim()).filter(Boolean) }); }}
                      onBlur={() => setTagsText(active.tags.join(", "))} />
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
                  <div className="field">
                    <span className="field-head">Post to</span>
                    <DestinationPicker
                      destinations={destinations}
                      selectedIds={active.destinationIds}
                      onChange={(ids) => patch({ destinationIds: ids })}
                    />
                  </div>
                  <div className="row actions">
                    <button className="primary" disabled={queueing} onClick={() => void queue(null)}>
                      <IconUpload size={16} /> Post now
                    </button>
                  </div>
                  {upload.current?.draftId === active.id && (
                    <div className="publish-upload" role="status" aria-live="polite">
                      <div className="publish-upload-head">
                        <span className="spinner" />
                        <span>Uploading {Math.floor(upload.current.percent)}%</span>
                      </div>
                      <span className="progress publish-progress">
                        <span style={{ width: `${Math.min(100, upload.current.percent)}%` }} />
                      </span>
                      <div className="q-upload-label">{uploadProgressLabel(upload.current)}</div>
                    </div>
                  )}
                  {upload.flash?.draftId === active.id && (
                    <p className="field-hint" style={{ marginTop: 10 }}>
                      {upload.flash.kind === "done"
                        ? upload.flash.scheduled
                          ? "Uploaded — scheduled on YouTube, publishes at the chosen time."
                          : `Posted${upload.flash.destinationTitle ? ` to ${upload.flash.destinationTitle}` : ""}.`
                        : `Upload failed${upload.flash.error ? `: ${upload.flash.error}` : ""} — retry from Destination.`}
                    </p>
                  )}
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
                      Scheduling uploads the video now as private; YouTube publishes
                      it at the chosen time, so the app can be closed after the
                      upload finishes. If the chosen time passes before the upload
                      can start, the item fails instead of posting public.
                      {active.privacy !== "public" && (
                        <> Note: publishing makes it <strong>public</strong> — this
                        draft's {active.privacy} setting won't apply to a scheduled post.</>
                      )}
                    </p>
                  </div>
                  <p className="field-hint" style={{ marginTop: 12 }}>
                    Posting saves the draft first, then queues one upload per
                    selected channel — each posts independently.
                  </p>
                </Panel>
              </div>
            </div>
            </div>
          </div>
        </div>
      )}

      {checked.size > 0 && (
        <div className="selection-dock bulk-dock">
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
            <span className="sel-count"><span>{checked.size}</span> selected</span>
            <button className="ghost" disabled={bulkBusy} onClick={() => setChecked(new Set())}>
              <IconX size={14} /> Clear
            </button>
            <button className="ghost danger" disabled={bulkBusy} onClick={() => void bulkDelete()}>
              <IconTrash size={14} /> Delete selected
            </button>
            <button disabled={bulkBusy} onClick={() => setBulkScheduleOpen(true)}>
              <IconClock size={15} /> Schedule bulk…
            </button>
            <button className="primary" disabled={bulkBusy} onClick={() => void bulkPostNow()}>
              {bulkBusy ? <span className="spinner" /> : <IconSend size={15} />}
              Post all now
            </button>
          </div>
        </div>
      )}

      {bulkScheduleOpen && (
        <BulkScheduleDialog
          items={checkedDrafts.map((d) => ({ id: d.id, title: d.title }))}
          busy={bulkBusy}
          destinations={destinations}
          destinationIds={bulkDestIds}
          onDestinationIdsChange={changeBulkDestIds}
          onCancel={() => setBulkScheduleOpen(false)}
          onConfirm={(times) => void bulkEnqueue(times, "Scheduled")}
        />
      )}
    </section>
  );
}
