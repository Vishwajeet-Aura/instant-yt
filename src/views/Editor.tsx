import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { Draft } from "../types";

export default function Editor() {
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [frames, setFrames] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const active = drafts.find((d) => d.id === activeId) ?? null;

  async function reload() {
    try {
      const list = await api.listDrafts();
      setDrafts(list);
      if (activeId === null && list.length > 0) setActiveId(list[0].id);
    } catch (e) { setError(String(e)); }
  }
  useEffect(() => { void reload(); }, []);

  function patch(p: Partial<Draft>) {
    if (!active) return;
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
    } catch (e) { setError(String(e)); }
  }

  async function grabFrames() {
    if (!active) return;
    try { setFrames(await api.extractFrames(active.videoId, 8)); }
    catch (e) { setError(String(e)); }
  }

  async function pickFrame(path: string) {
    if (!active) return;
    try {
      const saved = await api.setDraftThumbnail(active.id, path);
      setDrafts((ds) => ds.map((d) => (d.id === saved.id ? saved : d)));
      setNotice("Thumbnail set from frame.");
    } catch (e) { setError(String(e)); }
  }

  async function queue(scheduledAt: string | null) {
    if (!active) return;
    try {
      await api.saveDraft(active);
      if (scheduledAt === null) await api.postNow(active.id);
      else await api.enqueueDraft(active.id, scheduledAt);
      setNotice(scheduledAt === null ? "Queued to post now." : "Added to scheduled queue.");
    } catch (e) { setError(String(e)); }
  }

  if (drafts.length === 0) {
    return <p className="muted pad">No drafts yet. Select videos in the Library and send them here.</p>;
  }

  return (
    <section className="editor">
      <div className="draft-list">
        {drafts.map((d) => (
          <button key={d.id} className={d.id === activeId ? "draft active" : "draft"}
            onClick={() => { setActiveId(d.id); setFrames([]); }}>
            {d.title || "(untitled)"}
          </button>
        ))}
      </div>
      {active && (
        <div className="draft-form">
          {error && <div className="banner error">{error}</div>}
          {notice && <div className="banner">{notice}</div>}
          <label>Title <span className="muted">{active.title.length}/100</span>
            <input value={active.title} maxLength={100}
              onChange={(e) => patch({ title: e.target.value })} />
          </label>
          <label>Description <span className="muted">{active.description.length}/5000</span>
            <textarea rows={8} value={active.description} maxLength={5000}
              onChange={(e) => patch({ description: e.target.value })} />
          </label>
          <label>Affiliate / extra links (one per line, appended to description on upload)
            <textarea rows={3} value={active.links.join("\n")}
              onChange={(e) => patch({ links: e.target.value.split("\n").filter(Boolean) })} />
          </label>
          <label>Tags (comma separated) <span className="muted">{active.tags.join(",").length}/500</span>
            <input value={active.tags.join(", ")}
              onChange={(e) => patch({ tags: e.target.value.split(",").map((t) => t.trim()).filter(Boolean) })} />
          </label>
          <div className="row">
            <label>Privacy
              <select value={active.privacy}
                onChange={(e) => patch({ privacy: e.target.value as Draft["privacy"] })}>
                <option value="public">Public</option>
                <option value="unlisted">Unlisted</option>
                <option value="private">Private</option>
              </select>
            </label>
            <label className="check">
              <input type="checkbox" checked={active.madeForKids}
                onChange={(e) => patch({ madeForKids: e.target.checked })} /> Made for kids
            </label>
          </div>
          <div className="thumb-panel">
            <h4>Thumbnail</h4>
            {active.thumbPath && <p className="muted">Current: {active.thumbPath}</p>}
            <div className="row">
              <button onClick={() => void uploadThumbnail()}>Upload / replace</button>
              <button onClick={() => void grabFrames()}>Pick from video frames</button>
            </div>
            {frames.length > 0 && (
              <div className="frames">
                {frames.map((f) => (
                  <button key={f} onClick={() => void pickFrame(f)} title="Use this frame">
                    <img src={`http://127.0.0.1:47331/file?path=${encodeURIComponent(f)}`} alt="" />
                  </button>
                ))}
              </div>
            )}
          </div>
          <div className="row actions">
            <button onClick={() => void save()}>Save draft</button>
            <button onClick={() => void queue(new Date(Date.now() + 3600_000).toISOString())}>
              Schedule (+1h)
            </button>
            <button className="primary" onClick={() => void queue(null)}>Post now</button>
            <button className="danger" onClick={() => void api.deleteDraft(active.id).then(reload)}>
              Delete draft
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
