import logoB64 from "./logo.b64.txt?raw";
import { useEffect, useState, type ReactElement } from "react";
import { api } from "./api";
import type { Channel, IgIngestProgress } from "./types";
import Library from "./views/Library";
import Editor from "./views/Editor";
import DestinationView from "./views/Destination";
import SettingsView from "./views/Settings";
import UpdateModal from "./components/UpdateModal";
import {
  IconAlert, IconCheck, IconChevron, IconEditor, IconGrip, IconInstagram, IconLibrary, IconLink,
  IconPlay, IconPlus, IconSettings, IconTrash, IconUpload, IconX,
} from "./icons";
import { jobClear, useJob } from "./state/job";
import {
  initUploadListener, uploadFlashClear, uploadProgressLabel, useUpload,
} from "./state/upload";
import { useReorder } from "./state/useReorder";
import {
  initUpdateListener, loadVersion, openUpdateModal, startupUpdateCheck, useUpdate,
} from "./state/update";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen } from "@tauri-apps/api/event";
import { importLocalPaths, isVideoPath } from "./state/importLocal";

type View = "library" | "editor" | "destination" | "settings";

const NAV: { id: View; label: string; icon: (p: { size?: number }) => ReactElement }[] = [
  { id: "library", label: "Library", icon: IconLibrary },
  { id: "editor", label: "Editor", icon: IconEditor },
  { id: "destination", label: "Destination", icon: IconUpload },
  { id: "settings", label: "Settings", icon: IconSettings },
];

export default function App() {
  const [view, setView] = useState<View>("library");
  const [channels, setChannels] = useState<Channel[]>([]);
  const [activeChannel, setActiveChannel] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [newUrl, setNewUrl] = useState("");
  const [adding, setAdding] = useState(false);
  const [dragOver, setDragOver] = useState(false);

  async function reloadChannels() {
    try {
      const list = await api.listChannels();
      setChannels(list);
      if (activeChannel === null && list.length > 0) setActiveChannel(list[0].id);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => { void reloadChannels(); }, []);
  useEffect(() => {
    const un = listen<IgIngestProgress>("ig-ingest-progress", (ev) => {
      if (ev.payload.status !== "running") void reloadChannels();
    });
    return () => { void un.then((f) => f()); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => { initUploadListener(); }, []);
  useEffect(() => {
    initUpdateListener();
    void loadVersion();
    // Quiet startup check (Settings toggle); modal only if an update exists.
    const t = setTimeout(() => void startupUpdateCheck(), 2500);
    return () => clearTimeout(t);
  }, []);
  // External links open in the system browser (webview ignores _blank).
  useEffect(() => {
    const onClick = (e: MouseEvent) => {
      const a = (e.target as HTMLElement).closest?.("a[href]");
      const href = a?.getAttribute("href") ?? "";
      if (/^https?:\/\//.test(href)) {
        e.preventDefault();
        void api.openUrl(href);
      }
    };
    document.addEventListener("click", onClick);
    return () => document.removeEventListener("click", onClick);
  }, []);

  // Drag local video files anywhere onto the window to import them
  // as drafts. Tauri gives real file paths (HTML5 drop would not).
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let live = true;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragOver(true);
        } else if (event.payload.type === "leave") {
          setDragOver(false);
        } else if (event.payload.type === "drop") {
          setDragOver(false);
          const paths = event.payload.paths;
          if (paths.some(isVideoPath)) {
            void importLocalPaths(paths).then((n) => {
              if (n > 0) {
                void reloadChannels();
                setView("editor");
              }
            });
          } else if (paths.length > 0) {
            void importLocalPaths(paths); // surfaces the "no video files" note
          }
        }
      })
      .then((un) => { if (live) unlisten = un; else un(); })
      .catch(() => undefined);
    return () => { live = false; unlisten?.(); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function addChannel() {
    if (!newUrl.trim()) return;
    setAdding(true);
    try {
      const ch = await api.addChannel(newUrl.trim());
      setNewUrl("");
      await reloadChannels();
      setActiveChannel(ch.id);
      setView("library");
    } catch (e) {
      setError(String(e));
    } finally {
      setAdding(false);
    }
  }

  async function removeChannel(c: Channel) {
    if (!window.confirm(`Remove ${c.title}? Its video list is deleted from the app (downloaded files and drafts stay).`)) return;
    try {
      await api.removeChannel(c.id);
      if (activeChannel === c.id) setActiveChannel(null);
      await reloadChannels();
    } catch (e) {
      setError(String(e));
    }
  }

  const channelReorder = useReorder(channels, (next) => {
    setChannels(next);
    api.reorderChannels(next.map((c) => c.id)).catch((e) => {
      setError(String(e));
      void reloadChannels();
    });
  });

  const active = channels.find((c) => c.id === activeChannel) ?? null;

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <img className="brand-logo" src={`data:image/png;base64,${logoB64.trim()}`} alt="instant-yt" />
          <span>
            <span className="brand-name">instant-yt</span>
            <br />
            <span className="brand-sub">Channel merger studio</span>
          </span>
        </div>
        <nav className="main-nav">
          {NAV.map(({ id, label, icon: Icon }) => (
            <button key={id} className={view === id ? "active" : ""} onClick={() => setView(id)}>
              <Icon size={18} />
              {label}
            </button>
          ))}
        </nav>
        <div className="side-label">
          Source channels
          {channels.length > 0 && <span className="num">{channels.length}</span>}
        </div>
        <div className="add-channel">
          <div className="input-wrap">
            <IconLink size={16} />
            <input
              placeholder="YouTube link/@handle or Instagram link"
              value={newUrl}
              onChange={(e) => setNewUrl(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void addChannel()}
            />
          </div>
          <button onClick={() => void addChannel()} disabled={adding || !newUrl.trim()}>
            {adding ? <span className="spinner" /> : <IconPlus size={15} />}
            {adding ? "Fetching channel…" : "Add channel"}
          </button>
        </div>
        <div className="channel-list">
          {channels.map((c) => (
            <button
              key={c.id}
              className={(activeChannel === c.id && view === "library" ? "channel active" : "channel") + channelReorder.rowClass(c)}
              onClick={() => { setActiveChannel(c.id); setView("library"); }}
              title="Drag to reorder · Alt+↑/↓ moves"
              {...channelReorder.rowProps(c)}
            >
              <span className="drag-grip" aria-hidden="true"><IconGrip size={14} /></span>
              {c.avatarUrl
                ? <img className="avatar" src={c.avatarUrl} alt="" loading="lazy" decoding="async" draggable={false} />
                : <span className="avatar avatar-fallback">{c.title.charAt(0).toUpperCase()}</span>}
              <span className="channel-meta">
                <span className="channel-title">
                  {c.title}
                  {c.platform === "instagram" && (
                    <span className="platform-badge"><IconInstagram size={11} /> Instagram</span>
                  )}
                </span>
                <span className="channel-counts">
                  {c.videoCount.toLocaleString()} videos · {c.shortCount.toLocaleString()} {c.platform === "instagram" ? "reels" : "shorts"}
                </span>
              </span>
              {c.ytChannelId !== "local" && (
                <span
                  className="channel-remove"
                  role="button"
                  aria-label={`Remove ${c.title}`}
                  title="Remove channel"
                  onClick={(e) => { e.stopPropagation(); void removeChannel(c); }}
                >
                  <IconTrash size={14} />
                </span>
              )}
            </button>
          ))}
          {channels.length === 0 && (
            <div className="side-empty">
              No channels yet.<br />Paste a YouTube or Instagram link above to pull in its videos.
            </div>
          )}
        </div>
        <SidebarFooter />
      </aside>
      <main className="content">
        {error && (
          <div className="banner error" role="alert">
            <IconAlert size={16} />
            <span>{error}</span>
          </div>
        )}
        {view === "library" && (
          <Library
            channelId={activeChannel}
            channelTitle={active?.title ?? null}
            channelPlatform={active?.platform ?? null}
            onOpenEditor={() => setView("editor")}
          />
        )}
        {view === "editor" && <Editor />}
        {view === "destination" && <DestinationView />}
        {view === "settings" && <SettingsView />}
      </main>
      {dragOver && (
        <div className="drop-overlay" aria-hidden="true">
          <div className="drop-overlay-box">
            <IconUpload size={30} />
            <span className="drop-overlay-title">Drop videos to import</span>
            <span className="drop-overlay-sub">
              They become drafts, copied into the app — originals stay untouched.
            </span>
          </div>
        </div>
      )}
      <UpdateModal />
      <div className="indicator-stack">
        <UploadIndicator onOpenDestination={() => setView("destination")} />
        <JobIndicator onOpenEditor={() => setView("editor")} />
      </div>
    </div>
  );
}

/** Floating progress for bulk jobs — visible on every tab. */
function JobIndicator({ onOpenEditor }: { onOpenEditor: () => void }) {
  const job = useJob();
  if (!job) return null;
  const pct = job.total > 0 ? Math.round((job.done / job.total) * 100) : 0;
  return (
    <div className={`job-indicator ${job.status}`} role="status" aria-live="polite">
      <div className="job-head">
        {job.status === "running" && <span className="spinner" />}
        {job.status === "done" && <span className="job-icon ok"><IconCheck size={14} /></span>}
        {job.status === "error" && <span className="job-icon err"><IconAlert size={14} /></span>}
        <span className="job-label">
          {job.status === "running"
            ? `${job.label} ${Math.min(job.done + 1, job.total)} of ${job.total}`
            : job.status === "done" ? job.label : "Something failed"}
        </span>
        <span className="spacer" />
        {job.status === "done" && job.kind === "draft" && (
          <button className="ghost job-open" onClick={onOpenEditor}>Open editor</button>
        )}
        <button className="ghost job-close" onClick={jobClear} aria-label="Dismiss">
          <IconX size={14} />
        </button>
      </div>
      {job.status === "running" && job.currentTitle && (
        <div className="job-title" title={job.currentTitle}>{job.currentTitle}</div>
      )}
      {job.status === "error" && job.error && (
        <div className="job-title err" title={job.error}>{job.error}</div>
      )}
      <span className="progress job-progress">
        <span style={{ width: `${job.status === "done" ? 100 : pct}%` }} />
      </span>
    </div>
  );
}

/** Floating upload progress — visible on every tab while posting. */
function UploadIndicator({ onOpenDestination }: { onOpenDestination: () => void }) {
  const { current, queuedCount, flash } = useUpload();
  if (!current && !flash) return null;
  return (
    <div
      className={`job-indicator upload-indicator ${flash ? (flash.kind === "done" ? "done" : "error") : ""}`}
      role="status"
      aria-live="polite"
    >
      <div className="job-head">
        {current && <span className="spinner" />}
        {flash?.kind === "done" && <span className="job-icon ok"><IconCheck size={14} /></span>}
        {flash?.kind === "failed" && <span className="job-icon err"><IconAlert size={14} /></span>}
        <span className="job-label">
          {current
            ? `Uploading ${Math.floor(current.percent)}%`
            : flash?.kind === "done"
              ? flash.scheduled ? "Scheduled on YouTube" : "Posted"
              : "Upload failed"}
        </span>
        <span className="spacer" />
        <button className="ghost job-open" onClick={onOpenDestination}>View queue</button>
        {flash && (
          <button className="ghost job-close" onClick={uploadFlashClear} aria-label="Dismiss">
            <IconX size={14} />
          </button>
        )}
      </div>
      <div className="job-title" title={current?.title ?? flash?.title}>
        {current?.title ?? flash?.title}
        {(current?.destinationTitle ?? flash?.destinationTitle) && (
          <span className="job-dest"> → {current?.destinationTitle ?? flash?.destinationTitle}</span>
        )}
      </div>
      {current && (
        <>
          <span className="progress job-progress">
            <span style={{ width: `${Math.min(100, current.percent)}%` }} />
          </span>
          <div className="upload-meta">
            {uploadProgressLabel(current)}
            {queuedCount > 0 && ` · ${queuedCount} more queued`}
          </div>
        </>
      )}
      {flash?.kind === "failed" && flash.error && (
        <div className="job-title err" title={flash.error}>{flash.error}</div>
      )}
    </div>
  );
}

/** Version + update state pinned to the sidebar bottom. */
function SidebarFooter() {
  const u = useUpdate();
  const hasUpdate = u.check?.status === "update";
  return (
    <div className="side-footer">
      {hasUpdate ? (
        <button className="side-update" onClick={openUpdateModal}>
          <span className="update-dot" aria-hidden="true" />
          Update to v{u.check?.latestVersion} available
        </button>
      ) : (
        <span className="side-version">
          {u.version ? `instant-yt v${u.version}` : "instant-yt"}
        </span>
      )}
    </div>
  );
}
