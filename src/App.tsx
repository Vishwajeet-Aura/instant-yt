import { useEffect, useState } from "react";
import { api } from "./api";
import type { Channel } from "./types";
import Library from "./views/Library";
import Editor from "./views/Editor";
import DestinationView from "./views/Destination";
import SettingsView from "./views/Settings";

type View = "library" | "editor" | "destination" | "settings";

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

  return (
    <div className="app">
      <aside className="sidebar">
        <h1 className="logo">instant-yt</h1>
        <nav className="main-nav">
          {(["library", "editor", "destination", "settings"] as View[]).map((v) => (
            <button key={v} className={view === v ? "active" : ""} onClick={() => setView(v)}>
              {v[0].toUpperCase() + v.slice(1)}
            </button>
          ))}
        </nav>
        <div className="add-channel">
          <input
            placeholder="Paste channel link or @handle"
            value={newUrl}
            onChange={(e) => setNewUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void addChannel()}
          />
          <button onClick={() => void addChannel()} disabled={adding}>
            {adding ? "Fetching…" : "Add channel"}
          </button>
        </div>
        <div className="channel-list">
          {channels.map((c) => (
            <button
              key={c.id}
              className={activeChannel === c.id && view === "library" ? "channel active" : "channel"}
              onClick={() => { setActiveChannel(c.id); setView("library"); }}
            >
              {c.avatarUrl && <img src={c.avatarUrl} alt="" />}
              <span className="channel-meta">
                <span className="channel-title">{c.title}</span>
                <span className="channel-counts">{c.videoCount} videos · {c.shortCount} shorts</span>
              </span>
            </button>
          ))}
          {channels.length === 0 && <p className="muted">No channels yet. Paste a link above.</p>}
        </div>
      </aside>
      <main className="content">
        {error && <div className="banner error">{error}</div>}
        {view === "library" && (
          <Library channelId={activeChannel} onOpenEditor={() => setView("editor")} />
        )}
        {view === "editor" && <Editor />}
        {view === "destination" && <DestinationView />}
        {view === "settings" && <SettingsView />}
      </main>
    </div>
  );
}
