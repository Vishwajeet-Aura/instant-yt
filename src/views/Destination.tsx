import { useEffect, useState } from "react";
import { api } from "../api";
import type { Destination, QueueItem } from "../types";

export default function DestinationView() {
  const [dest, setDest] = useState<Destination | null>(null);
  const [queue, setQueue] = useState<QueueItem[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function reload() {
    try {
      setDest(await api.getDestination());
      setQueue(await api.listQueue());
    } catch (e) { setError(String(e)); }
  }
  useEffect(() => { void reload(); }, []);

  async function connect() {
    setBusy(true);
    try { setDest(await api.connectDestination()); await reload(); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }

  return (
    <section className="pad">
      <h2>Destination channel</h2>
      {error && <div className="banner error">{error}</div>}
      {dest ? (
        <div className="row">
          {dest.avatarUrl && <img className="avatar" src={dest.avatarUrl} alt="" />}
          <strong>{dest.title}</strong>
          <button onClick={() => void api.disconnectDestination().then(reload)}>Disconnect</button>
        </div>
      ) : (
        <div>
          <p className="muted">
            Connect the Google account that owns your new channel. Uploads use the
            YouTube Data API (100 uploads/day per Google Cloud project).
          </p>
          <button className="primary" disabled={busy} onClick={() => void connect()}>
            {busy ? "Waiting for Google sign-in…" : "Connect with Google"}
          </button>
        </div>
      )}
      <h3>Upload queue</h3>
      {queue.length === 0 && <p className="muted">Queue is empty. Post or schedule drafts from the Editor.</p>}
      <table className="queue">
        <thead><tr><th>Video</th><th>Status</th><th>Scheduled</th><th>Attempts</th><th /></tr></thead>
        <tbody>
          {queue.map((q) => (
            <tr key={q.id}>
              <td>{q.videoTitle}{q.error && <div className="muted">{q.error}</div>}</td>
              <td>{q.status}{q.ytVideoId && <> · <a href={`https://youtu.be/${q.ytVideoId}`} target="_blank" rel="noreferrer">watch</a></>}</td>
              <td>{q.scheduledAt ? new Date(q.scheduledAt).toLocaleString() : "now"}</td>
              <td>{q.attempts}</td>
              <td><button onClick={() => void api.removeQueueItem(q.id).then(reload)}>Remove</button></td>
            </tr>
          ))}
        </tbody>
      </table>
      <button onClick={() => void reload()}>Refresh</button>
    </section>
  );
}
