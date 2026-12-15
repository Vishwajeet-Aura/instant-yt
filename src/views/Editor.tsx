import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { Draft } from "../types";
import {
  IconAlert, IconCheck, IconClock, IconEditor, IconFilm, IconImage,
  IconSave, IconTrash, IconUpload,
} from "../icons";

export default function Editor() {
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const [loading, setLoading] = useState(true);
  const [activeId, setActiveId] = useState<number | null>(null);
  const [frames, setFrames] = useState<string[]>([]);
  const [grabbing, setGrabbing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const active = drafts.find((d) => d.id === activeId) ?? null;

  async function reload() {
    try {
      const list = await api.listDrafts();
      setDrafts(list);
      if (activeId === null && list.length > 0) setActiveId(list[0].id);
    } catch (e) { setError(String(e)); }
    finally { setLoading(false); }
  }
  useEffect(() => { void reload(); }, []);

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

  async function queue(scheduledAt: string | null) {
    if (!active) return;
    try {
      await api.saveDraft(active);
      if (scheduledAt === null) await api.postNow(active.id);
      else await api.enqueueDraft(active.id, scheduledAt);
      setNotice(scheduledAt === null ? "Queued to post now." : "Added to scheduled queue.");
    } catch (e) { setError(String(e)); }
  }

  if (loading) {
    return (
      <div className="editor" aria-busy="true">
        <div className="draft-rail">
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
      <div className="empty">
        <span className="empty-icon"><IconEditor size={30} /></span>
        <h3>No drafts yet</h3>
        <p>Select videos in the Library and send them here. Each one becomes a draft you can retitle, re-thumbnail, and queue for the destination channel.</p>
      </div>
    );
  }

  const tagsLen = active ? active.tags.join(",").length : 0;

  return (
    <section className="editor">
      <div className="draft-rail">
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
            <div className="draft-head">
              <h2>Edit draft</h2>
              <button onClick={() => void save()}><IconSave size={15} /> Save draft</button>
              <button className="danger" onClick={() => void api.deleteDraft(active.id).then(reload)}>
                <IconTrash size={15} /> Delete
              </button>
            </div>

            {error && <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>}
            {notice && <div className="banner ok inline"><IconCheck size={16} /><span>{notice}</span></div>}

            <div className="draft-cols">
              <div>
                <div className="panel">
                  <h3><IconEditor size={16} /> Details</h3>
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
                      placeholder="What viewers see under the video…"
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
                </div>

                <div className="panel">
                  <h3><IconFilm size={16} /> Visibility</h3>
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
                </div>
              </div>

              <div>
                <div className="panel">
                  <h3><IconImage size={16} /> Thumbnail</h3>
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
                </div>

                <div className="panel publish-panel">
                  <h3><IconUpload size={16} /> Publish</h3>
                  <div className="row actions">
                    <button className="primary" onClick={() => void queue(null)}>
                      <IconUpload size={16} /> Post now
                    </button>
                    <button onClick={() => void queue(new Date(Date.now() + 3600_000).toISOString())}>
                      <IconClock size={15} /> Schedule in 1 hour
                    </button>
                  </div>
                  <p className="field-hint" style={{ marginTop: 12 }}>
                    Posting saves the draft first, then queues the upload to your destination channel.
                  </p>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
