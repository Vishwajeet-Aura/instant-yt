import { useEffect, useState } from "react";
import { api } from "../api";
import type { Settings } from "../types";
import { IconAlert, IconCheck, IconDownload, IconSave, IconSettings } from "../icons";

export default function SettingsView() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);

  useEffect(() => {
    void api.getSettings().then(setSettings).catch((e) => setError(String(e)));
  }, []);

  if (!settings) {
    return (
      <section className="page form">
        <div className="page-head"><h2>Settings</h2></div>
        {error
          ? <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>
          : <div aria-busy="true">
              <div className="skeleton" style={{ height: 150, marginBottom: 18 }} />
              <div className="skeleton" style={{ height: 220 }} />
            </div>}
      </section>
    );
  }

  async function save() {
    if (!settings) return;
    try { setSettings(await api.saveSettings(settings)); setNotice("Settings saved."); setError(null); }
    catch (e) { setError(String(e)); }
  }

  async function updateYtDlp() {
    setUpdating(true);
    try { setNotice(await api.updateYtDlp()); setError(null); }
    catch (e) { setError(String(e)); }
    finally { setUpdating(false); }
  }

  return (
    <section className="page form">
      <div className="page-head">
        <h2>Settings</h2>
        <p>Upload pacing, download quality, and your own Google OAuth client.</p>
      </div>

      {error && <div className="banner error inline" role="alert"><IconAlert size={16} /><span>{error}</span></div>}
      {notice && <div className="banner ok inline"><IconCheck size={16} /><span>{notice}</span></div>}

      <div className="panel">
        <h3><IconSettings size={16} /> Uploads &amp; downloads</h3>
        <div className="settings-grid">
          <label className="field">
            <span className="field-head">Max uploads per day</span>
            <input type="number" min={1} max={100} value={settings.uploadsPerDay}
              onChange={(e) => setSettings({ ...settings, uploadsPerDay: Number(e.target.value) })} />
            <span className="field-hint">The API bucket is 100/day per Google Cloud project.</span>
          </label>
          <label className="field">
            <span className="field-head">Download quality</span>
            <select value={settings.downloadQuality}
              onChange={(e) => setSettings({ ...settings, downloadQuality: e.target.value as Settings["downloadQuality"] })}>
              <option value="h264">H.264 MP4 — smooth preview, fast upload</option>
              <option value="best">Best quality — VP9/AV1, remuxed</option>
            </select>
            <span className="field-hint">Applies to videos downloaded from now on.</span>
          </label>
        </div>
      </div>

      <div className="panel">
        <h3><IconSettings size={16} /> Your own Google OAuth client <span className="muted" style={{ fontWeight: 500 }}>(optional)</span></h3>
        <p className="muted" style={{ marginBottom: 18, lineHeight: 1.6 }}>
          Upload quota is per Google Cloud project. Bring your own Desktop-app
          OAuth client to get your own 100 uploads/day instead of sharing.
          See the README for setup steps. Leave blank to use the built-in client.
        </p>
        <label className="field">
          <span className="field-head">Client ID</span>
          <input value={settings.oauthClientId} autoComplete="off" spellCheck={false}
            placeholder="1234567890-….apps.googleusercontent.com"
            onChange={(e) => setSettings({ ...settings, oauthClientId: e.target.value })} />
        </label>
        <label className="field" style={{ marginBottom: 0 }}>
          <span className="field-head">Client secret</span>
          <input type="password" value={settings.oauthClientSecret} autoComplete="off"
            placeholder="GOCSPX-…"
            onChange={(e) => setSettings({ ...settings, oauthClientSecret: e.target.value })} />
        </label>
      </div>

      <div className="row">
        <button className="primary" onClick={() => void save()}>
          <IconSave size={15} /> Save settings
        </button>
        <button onClick={() => void updateYtDlp()} disabled={updating}>
          {updating ? <span className="spinner" /> : <IconDownload size={15} />}
          {updating ? "Updating…" : "Update yt-dlp"}
        </button>
      </div>
    </section>
  );
}
