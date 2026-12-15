import { useEffect, useState } from "react";
import { api } from "../api";
import type { Settings } from "../types";

export default function SettingsView() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void api.getSettings().then(setSettings).catch((e) => setError(String(e)));
  }, []);

  if (!settings) return <p className="muted pad">{error ?? "Loading settings…"}</p>;

  async function save() {
    if (!settings) return;
    try { setSettings(await api.saveSettings(settings)); setNotice("Settings saved."); }
    catch (e) { setError(String(e)); }
  }

  return (
    <section className="pad form">
      <h2>Settings</h2>
      {error && <div className="banner error">{error}</div>}
      {notice && <div className="banner">{notice}</div>}
      <label>Max uploads per day (API bucket is 100/day per project)
        <input type="number" min={1} max={100} value={settings.uploadsPerDay}
          onChange={(e) => setSettings({ ...settings, uploadsPerDay: Number(e.target.value) })} />
      </label>
      <label>Download quality
        <select value={settings.downloadQuality}
          onChange={(e) => setSettings({ ...settings, downloadQuality: e.target.value as Settings["downloadQuality"] })}>
          <option value="h264">H.264 MP4 (smooth preview, fast upload)</option>
          <option value="best">Best quality (VP9/AV1, remuxed)</option>
        </select>
      </label>
      <h3>Your own Google OAuth client (optional)</h3>
      <p className="muted">
        Upload quota is per Google Cloud project. Bring your own Desktop-app
        OAuth client to get your own 100 uploads/day instead of sharing.
        See the README for setup steps. Leave blank to use the built-in client.
      </p>
      <label>Client ID
        <input value={settings.oauthClientId} autoComplete="off"
          onChange={(e) => setSettings({ ...settings, oauthClientId: e.target.value })} />
      </label>
      <label>Client secret
        <input type="password" value={settings.oauthClientSecret} autoComplete="off"
          onChange={(e) => setSettings({ ...settings, oauthClientSecret: e.target.value })} />
      </label>
      <div className="row">
        <button className="primary" onClick={() => void save()}>Save settings</button>
        <button onClick={() => void api.updateYtDlp().then(setNotice).catch((e) => setError(String(e)))}>
          Update yt-dlp
        </button>
      </div>
    </section>
  );
}
