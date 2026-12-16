import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { Destination, QueueItem, QueueStats, Settings } from "../types";
import { useReorder } from "../state/useReorder";
import { uploadProgressLabel, useUpload } from "../state/upload";
import {
  IconAlert, IconExternal, IconGrip, IconPlus, IconRefresh, IconStar,
  IconTrash, IconUpload,
} from "../icons";

export default function DestinationView() {
  const [dests, setDests] = useState<Destination[]>([]);
  const [queue, setQueue] = useState<QueueItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [stats, setStats] = useState<QueueStats | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [filterDest, setFilterDest] = useState<number | null>(null);
  const upload = useUpload();

  async function reload() {
    try {
      const list = await api.listDestinations();
      setDests(list);
      // Refresh title/avatar per channel in the background (pfp may be
      // set after connecting); failures keep the stored values.
      for (const d of list) {
        api.refreshDestination(d.id).then((fresh) => {
          if (fresh) setDests((prev) => prev.map((x) => (x.id === fresh.id ? fresh : x)));
        }).catch(() => {});
      }
      setQueue(await api.listQueue());
      setStats(await api.queueStats().catch(() => null));
      setSettings(await api.getSettings().catch(() => null));
      setError(null);
    } catch (e) { setError(String(e)); }
    finally { setLoading(false); }
  }
  useEffect(() => { void reload(); }, []);

  const uploadPhase = upload.current
    ? `uploading:${upload.current.queueId}`
    : upload.flash
      ? `${upload.flash.kind}:${upload.flash.queueId}`
      : "idle";
  const lastPhase = useRef(uploadPhase);
  useEffect(() => {
    if (lastPhase.current !== uploadPhase) {
      lastPhase.current = uploadPhase;
      void reload();
    }
  }, [uploadPhase]);

  async function connect() {
    setBusy(true);
    try { await api.connectDestination(); await reload(); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }

  async function remove(d: Destination) {
    if (!window.confirm(
      `Remove ${d.title}? Its Google connection is deleted from this PC. `
      + "Queued uploads for it will fail; videos already posted stay on YouTube. "
      + "You can reconnect it any time.",
    )) return;
    try {
      await api.disconnectDestination(d.id);
      if (filterDest === d.id) setFilterDest(null);
      await reload();
    } catch (e) { setError(String(e)); }
  }

  const destReorder = useReorder(dests, (next) => {
    setDests(next);
    api.reorderDestinations(next.map((d) => d.id)).catch((e) => {
      setError(String(e));
      void reload();
    });
  });

  // Only not-yet-started items can move; uploading/done/failed keep slots.
  const visibleQueue = filterDest === null
    ? queue
    : queue.filter((q) => q.destinationId === filterDest);
  const queueReorder = useReorder(
    visibleQueue,
    (next) => {
      // Persist against the full queue order, filtered rows keep slots.
      const nextIds = new Set(next.map((q) => q.id));
      let i = 0;
      const merged = queue.map((q) => (nextIds.has(q.id) ? next[i++] : q));
      setQueue(merged);
      api.reorderQueue(merged.map((q) => q.id)).catch((e) => {
        setError(String(e));
        void reload();
      });
    },
    (q) => q.status === "queued",
  );

  const pillClass = (s: QueueItem["status"]) =>
    s === "done" ? "state-pill uploaded"
    : s === "failed" ? "state-pill failed"
    : "state-pill queued";

  // Scheduling is YouTube-native: scheduled items upload immediately as
  // private and YouTube publishes them at the chosen time.
  const publishesInFuture = (q: QueueItem) =>
    !!q.scheduledAt && new Date(q.scheduledAt).getTime() > Date.now();
  const statusLabel = (q: QueueItem) =>
    q.status === "done" && publishesInFuture(q) ? "scheduled on YouTube"
    : q.status === "done" ? "live"
    : q.status === "queued" && publishesInFuture(q) ? "waiting to upload"
    : q.status;
  const fmtWhen = (iso: string) =>
    new Date(iso).toLocaleString(undefined, {
      month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
    });

  const scopeMissing = dests.filter((d) => !d.commentScopeGranted);

  return (
    <section className="page">
      <div className="page-head">
        <h2>Destination channels</h2>
        <p>
          Connect every channel you post to, then pick destinations per draft —
          one click can fan a video out to several channels. Uploads share one
          quota: 100 per day per Google Cloud project, across all channels
          connected with the same OAuth client.
        </p>
      </div>

      {error && <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>}

      {loading ? (
        <div className="skeleton" style={{ height: 94, marginBottom: 26 }} aria-busy="true" />
      ) : dests.length === 0 ? (
        <div className="dest-card">
          <span className="avatar avatar-fallback"><IconUpload size={22} /></span>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div className="dest-name">No channel connected</div>
            <div className="dest-sub">Connect the Google account that owns your channel — pick the channel in Google's picker.</div>
          </div>
          <button className="primary" disabled={busy} onClick={() => void connect()}>
            {busy ? <span className="spinner" /> : null}
            {busy ? "Waiting for Google sign-in…" : "Connect with Google"}
          </button>
        </div>
      ) : (
        <>
          <div className="dest-list">
            {dests.map((d) => (
              <div key={d.id}
                className={"dest-card" + destReorder.rowClass(d)}
                tabIndex={0}
                title="Drag to reorder · Alt+↑/↓ moves"
                {...destReorder.rowProps(d)}>
                <span className="drag-grip" aria-hidden="true"><IconGrip size={14} /></span>
                {d.avatarUrl
                  ? <img className="avatar" src={d.avatarUrl} alt="" decoding="async" />
                  : <span className="avatar avatar-fallback">{d.title.charAt(0).toUpperCase()}</span>}
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div className="dest-name">
                    {d.title}
                    {d.isDefault && <span className="dest-default-badge"><IconStar size={11} /> Default</span>}
                  </div>
                  <div className="dest-sub">
                    <span className="live-dot" />
                    {d.handle ? `${d.handle} · ` : ""}Connected — ready to receive uploads
                    {!d.commentScopeGranted && settings?.autoCommentEnabled
                      ? " · no comment permission"
                      : ""}
                  </div>
                </div>
                {!d.isDefault && (
                  <button className="ghost"
                    onClick={() => void api.setDefaultDestination(d.id).then(reload).catch((e) => setError(String(e)))}
                    title="New drafts aim here by default">
                    <IconStar size={15} /> Make default
                  </button>
                )}
                <button className="ghost danger" onClick={() => void remove(d)}
                  aria-label={`Remove ${d.title}`}>
                  <IconTrash size={15} /> Remove
                </button>
              </div>
            ))}
          </div>
          <div className="row" style={{ marginBottom: 22 }}>
            <button disabled={busy} onClick={() => void connect()}>
              {busy ? <span className="spinner" /> : <IconPlus size={15} />}
              {busy ? "Waiting for Google sign-in…" : "Connect another channel"}
            </button>
            <span className="field-hint" style={{ marginTop: 0 }}>
              Sign in and pick a different channel in Google's picker — brand
              accounts and other Google accounts both work.
            </span>
          </div>
        </>
      )}

      {settings?.autoCommentEnabled && scopeMissing.length > 0 && (
        <div className="banner inline" role="alert" style={{ borderColor: "rgba(251, 191, 36, 0.4)", background: "rgba(251, 191, 36, 0.08)", color: "#fde68a" }}>
          <IconAlert size={16} />
          <span>
            Auto-comments are on, but {scopeMissing.map((d) => d.title).join(", ")}
            {scopeMissing.length === 1 ? " was" : " were"} connected before
            auto-comments existed and can't post comments. Remove and reconnect
            {scopeMissing.length === 1 ? " it" : " them"} to grant comment
            permission — uploads keep working either way.
          </span>
        </div>
      )}

      <div className="section-head">
        <h3>Upload queue{queue.length > 0 && <span className="muted num"> · {queue.length}</span>}</h3>
        {stats && (
          <span className="muted num" title="Daily pacing cap (Settings), shared across all destination channels. Queued items beyond today's allowance upload on following days; scheduled videos already on YouTube publish on time regardless.">
            {stats.doneToday} of {stats.uploadsPerDay} uploaded today
            {stats.dueQueued > 0 ? ` · ${stats.dueQueued} waiting to upload` : ""}
            {stats.scheduledOnYoutube > 0 ? ` · ${stats.scheduledOnYoutube} scheduled on YouTube` : ""}
          </span>
        )}
        <span className="spacer" />
        {queue.some((q) => q.status === "queued") && (
          <button className="ghost danger" onClick={() => {
            const n = queue.filter((q) => q.status === "queued").length;
            if (!window.confirm(`Remove all ${n} queued item${n === 1 ? "" : "s"}? Uploading, done and failed items stay.`)) return;
            void api.clearQueued().then(reload).catch((e) => setError(String(e)));
          }}>
            <IconTrash size={15} /> Clear queued
          </button>
        )}
        <button className="ghost" onClick={() => void reload()}>
          <IconRefresh size={15} /> Refresh
        </button>
      </div>

      {dests.length > 1 && (
        <div className="queue-filter" role="group" aria-label="Filter queue by channel">
          <button className={filterDest === null ? "preset-chip on" : "preset-chip"}
            aria-pressed={filterDest === null} onClick={() => setFilterDest(null)}>
            All channels
          </button>
          {dests.map((d) => (
            <button key={d.id}
              className={filterDest === d.id ? "preset-chip on" : "preset-chip"}
              aria-pressed={filterDest === d.id}
              onClick={() => setFilterDest(filterDest === d.id ? null : d.id)}>
              {d.avatarUrl && <img className="queue-filter-avatar" src={d.avatarUrl} alt="" decoding="async" />}
              {d.title}
              <span className="num muted">
                {queue.filter((q) => q.destinationId === d.id).length}
              </span>
            </button>
          ))}
        </div>
      )}

      {loading ? (
        <div className="skeleton" style={{ height: 160 }} aria-busy="true" />
      ) : visibleQueue.length === 0 ? (
        <div className="empty" style={{ padding: "48px 32px" }}>
          <span className="empty-icon"><IconUpload size={28} /></span>
          <h3>{queue.length === 0 ? "Queue is empty" : "Nothing for this channel"}</h3>
          <p>{queue.length === 0
            ? "Post or schedule a draft from the Editor and it will show up here with its upload status."
            : "No uploads target this channel yet."}</p>
        </div>
      ) : (
        <div className="queue-wrap">
          <table className="queue">
            <thead>
              <tr><th aria-label="Reorder" /><th>Video</th><th>Channel</th><th>Status</th><th>Publishes</th><th>Attempts</th><th /></tr>
            </thead>
            <tbody>
              {visibleQueue.map((q) => (
                <tr key={q.id} className={queueReorder.rowClass(q).trim() || undefined}
                  tabIndex={q.status === "queued" ? 0 : undefined}
                  title={q.status === "queued" ? "Drag to reorder · Alt+↑/↓ moves" : undefined}
                  {...queueReorder.rowProps(q)}>
                  <td className="q-grip">
                    {q.status === "queued" && (
                      <span className="drag-grip" aria-hidden="true"><IconGrip size={14} /></span>
                    )}
                  </td>
                  <td>
                    <span className="q-title">{q.videoTitle}</span>
                    {q.error && <div className="q-error">{q.error}</div>}
                    {q.note && <div className="q-note">{q.note}</div>}
                    {q.commentStatus === "posted" && (
                      <div className="q-note">
                        💬 Comment posted — pin it in YouTube Studio
                        {publishesInFuture(q) ? " (appears when the video publishes)" : ""}
                      </div>
                    )}
                    {q.commentStatus === "failed" && (
                      <div className="q-error">
                        Comment failed{q.commentError ? `: ${q.commentError}` : ""}
                      </div>
                    )}
                    {q.status === "uploading" && (
                      upload.current?.queueId === q.id ? (
                        <div className="q-upload">
                          <span className="progress q-progress">
                            <span style={{ width: `${Math.min(100, upload.current.percent)}%` }} />
                          </span>
                          <div className="q-upload-label">{uploadProgressLabel(upload.current)}</div>
                        </div>
                      ) : (
                        <div className="q-upload-label" style={{ marginTop: 6 }}>Uploading…</div>
                      )
                    )}
                  </td>
                  <td>
                    <span className="q-dest" title={q.destinationTitle ?? undefined}>
                      {q.destinationAvatarUrl
                        ? <img className="q-dest-avatar" src={q.destinationAvatarUrl} alt="" decoding="async" />
                        : <span className="q-dest-avatar fallback">{(q.destinationTitle ?? "?").charAt(0).toUpperCase()}</span>}
                      <span className="q-dest-name">{q.destinationTitle ?? "—"}</span>
                    </span>
                  </td>
                  <td>
                    <span className={pillClass(q.status)} style={{ marginLeft: 0 }}>{statusLabel(q)}</span>
                    {q.ytVideoId && (
                      <>{" "}
                        <a href={`https://youtu.be/${q.ytVideoId}`} onClick={(e) => { e.preventDefault(); void api.openUrl(`https://youtu.be/${q.ytVideoId}`); }}>
                          Watch <IconExternal size={12} />
                        </a>
                      </>
                    )}
                  </td>
                  <td className="q-when">
                    {q.scheduledAt
                      ? publishesInFuture(q)
                        ? `Publishes ${fmtWhen(q.scheduledAt)}`
                        : fmtWhen(q.scheduledAt)
                      : "Immediately"}
                  </td>
                  <td className="q-attempts">{q.attempts}</td>
                  <td style={{ textAlign: "right" }}>
                    {q.status === "failed" && (
                      <button className="ghost" onClick={() => void api.retryQueueItem(q.id).then(reload).catch((e) => setError(String(e)))}>
                        <IconRefresh size={15} /> Retry
                      </button>
                    )}
                    {q.status === "done" && q.commentStatus === "failed" && (
                      <button className="ghost" title="Post the product-links comment again"
                        onClick={() => void api.retryQueueComment(q.id).then(reload).catch((e) => setError(String(e)))}>
                        <IconRefresh size={15} /> Retry comment
                      </button>
                    )}
                    {q.status !== "uploading" && (
                      <button className="ghost danger" onClick={() => void api.removeQueueItem(q.id).then(reload).catch((e) => setError(String(e)))}
                        aria-label={`Remove ${q.videoTitle} from queue`}>
                        <IconTrash size={15} /> Remove
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
