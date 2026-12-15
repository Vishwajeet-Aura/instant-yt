import { useEffect, useState, type ReactElement } from "react";
import { api } from "./api";
import type { Channel } from "./types";
import Library from "./views/Library";
import Editor from "./views/Editor";
import DestinationView from "./views/Destination";
import SettingsView from "./views/Settings";
import {
  IconAlert, IconChevron, IconEditor, IconLibrary, IconLink,
  IconPlay, IconPlus, IconSettings, IconUpload,
} from "./icons";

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

  const active = channels.find((c) => c.id === activeChannel) ?? null;

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-mark"><IconPlay size={17} /></span>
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
              placeholder="Paste channel link or @handle"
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
              className={activeChannel === c.id && view === "library" ? "channel active" : "channel"}
              onClick={() => { setActiveChannel(c.id); setView("library"); }}
            >
              {c.avatarUrl
                ? <img className="avatar" src={c.avatarUrl} alt="" loading="lazy" decoding="async" />
                : <span className="avatar avatar-fallback">{c.title.charAt(0).toUpperCase()}</span>}
              <span className="channel-meta">
                <span className="channel-title">{c.title}</span>
                <span className="channel-counts">
                  {c.videoCount.toLocaleString()} videos · {c.shortCount.toLocaleString()} shorts
                </span>
              </span>
              <IconChevron size={15} className="chev" />
            </button>
          ))}
          {channels.length === 0 && (
            <div className="side-empty">
              No channels yet.<br />Paste a channel link above to pull in its videos and Shorts.
            </div>
          )}
        </div>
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
            onOpenEditor={() => setView("editor")}
          />
        )}
        {view === "editor" && <Editor />}
        {view === "destination" && <DestinationView />}
        {view === "settings" && <SettingsView />}
      </main>
    </div>
  );
}
