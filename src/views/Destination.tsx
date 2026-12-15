import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { Destination, QueueItem, QueueStats, Settings } from "../types";
import { useReorder } from "../state/useReorder";
import { uploadProgressLabel, useUpload } from "../state/upload";
import {
  IconAlert, IconExternal, IconGrip, IconRefresh, IconTrash, IconUpload,
} from "../icons";

export default function DestinationView() {
  const [dest, setDest] = useState<Destination | null>(null);
  const [queue, setQueue] = useState<QueueItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [stats, setStats] = useState<QueueStats | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const upload = useUpload();

  async function reload() {
    try {
      const current = await api.getDestination();
      setDest(current);
      if (current) {
        api.refreshDestination().then((fresh) => { if (fresh) setDest(fresh); }).catch(() => {});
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
    try { setDest(await api.connectDestination()); await reload(); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }

  // Only not-yet-started items can move; uploading/done/failed keep slots.
  const queueReorder = useReorder(
    queue,
    (next) => {
      setQueue(next);
      api.reorderQueue(next.map((q) => q.id)).catch((e) => {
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

  return (
    <section className="page">
      <div className="page-head">
        <h2>Destination channel</h2>
        <p>Everything you post lands here. Uploads go through the YouTube Data API — 100 uploads per day per Google Cloud project.</p>
      </div>

      {error && <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>}

      {loading ? (
        <div className="skeleton" style={{ height: 94, marginBottom: 26 }} aria-busy="true" />
      ) : dest ? (
        <div className="dest-card">
          {dest.avatarUrl
            ? <img className="avatar" src={dest.avatarUrl} alt="" decoding="async" />
            : <span className="avatar avatar-fallback">{dest.title.charAt(0).toUpperCase()}</span>}
          <div style={{ flex: 1, minWidth: 0 }}>
            <div className="dest-name">{dest.title}</div>
            <div className="dest-sub"><span className="live-dot" /> Connected — ready to receive uploads</div>
          </div>
          <button className="danger" onClick={() => void api.disconnectDestination().then(reload)}>
            Disconnect
          </button>
        </div>
      ) : (
        <div className="dest-card">
          <span className="avatar avatar-fallback"><IconUpload size={22} /></span>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div className="dest-name">No channel connected</div>
            <div className="dest-sub">Connect the Google account that owns your new channel.</div>
          </div>
          <button className="primary" disabled={busy} onClick={() => void connect()}>
            {busy ? <span className="spinner" /> : null}
            {busy ? "Waiting for Google sign-in…" : "Connect with Google"}
          </button>
        </div>
      )}

      {dest && settings?.autoCommentEnabled && !settings.commentScopeGranted && (
        <div className="banner inline" role="alert" style={{ borderColor: "rgba(251, 191, 36, 0.4)", background: "rgba(251, 191, 36, 0.08)", color: "#fde68a" }}>
          <IconAlert size={16} />
          <span>
            Auto-comments are on, but this Google connection predates them and
            can't post comments. Disconnect and connect again to grant
            comment permission — uploads keep working either way.
          </span>
        </div>
      )}

      <div className="section-head">
        <h3>Upload queue{queue.length > 0 && <span className="muted num"> · {queue.length}</span>}</h3>
        {stats && (
          <span className="muted num" title="Daily pacing cap (Settings). Queued items beyond today's allowance upload on following days; scheduled videos already on YouTube publish on time regardless.">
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

      {loading ? (
        <div className="skeleton" style={{ height: 160 }} aria-busy="true" />
      ) : queue.length === 0 ? (
        <div className="empty" style={{ padding: "48px 32px" }}>
          <span className="empty-icon"><IconUpload size={28} /></span>
          <h3>Queue is empty</h3>
          <p>Post or schedule a draft from the Editor and it will show up here with its upload status.</p>
        </div>
      ) : (
        <div className="queue-wrap">
          <table className="queue">
            <thead>
              <tr><th aria-label="Reorder" /><th>Video</th><th>Status</th><th>Publishes</th><th>Attempts</th><th /></tr>
            </thead>
            <tbody>
              {queue.map((q) => (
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
