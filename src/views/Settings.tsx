import { useEffect, useState } from "react";
import { api } from "../api";
import type { Settings } from "../types";
import { IconAlert, IconCheck, IconDownload, IconRefresh, IconSave, IconSettings } from "../icons";
import { checkUpdate, openUpdateModal, useUpdate } from "../state/update";

export default function SettingsView() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);
  const upd = useUpdate();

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

  async function updateGalleryDl() {
    setUpdating(true);
    try { setNotice(await api.updateGalleryDl()); setError(null); }
    catch (e) { setError(String(e)); }
    finally { setUpdating(false); }
  }

  async function toggleAutoUpdate(value: boolean) {
    if (!settings) return;
    setSettings({ ...settings, autoUpdateCheck: value });
    try {
      // Save just this toggle against fresh settings so unsaved edits
      // elsewhere on the page aren't clobbered or half-saved.
      const fresh = await api.getSettings();
      await api.saveSettings({ ...fresh, autoUpdateCheck: value });
    } catch (e) { setError(String(e)); }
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
          <label className="field">
            <span className="field-head">Use browser cookies for downloads</span>
            <select value={settings.cookiesBrowser}
              onChange={(e) => setSettings({ ...settings, cookiesBrowser: e.target.value as Settings["cookiesBrowser"] })}>
              <option value="none">Off — no cookies</option>
              <option value="chrome">Chrome</option>
              <option value="edge">Edge</option>
              <option value="firefox">Firefox</option>
            </select>
            <span className="field-hint">
              Signed-in cookies stop most "HTTP Error 403" throttling on bulk
              downloads. Chrome/Edge lock their cookie database while running —
              close the browser fully before downloading, or use Firefox
              (works while open). The browser must be signed in to YouTube.
            </span>
            <span className="field-hint">
              Instagram sources also fetch through these cookies — the browser
              must be signed in to Instagram too. Use a secondary Instagram
              account for fetching, never the account you post to: automated
              fetching is against Instagram's terms, and enforcement (rate
              limits, checkpoints) lands on the cookie account. Fetching is
              paced slowly on purpose to keep that risk low.
            </span>
          </label>
          <label className="field">
            <span className="field-head">Pause between bulk downloads (seconds)</span>
            <input type="number" min={0} max={30} value={settings.bulkDelaySecs}
              onChange={(e) => setSettings({ ...settings, bulkDelaySecs: Number(e.target.value) })} />
            <span className="field-hint">
              Jittered ±25% so batches don't look like a bot. 3s is a good
              default; 0 turns pacing off (more 403s).
            </span>
          </label>
        </div>
      </div>

      <div className="panel">
        <h3><IconSettings size={16} /> Auto-comment product links</h3>
        <label className="check" style={{ marginBottom: 14 }}>
          <input type="checkbox" className="checkbox" checked={settings.autoCommentEnabled}
            onChange={(e) => setSettings({ ...settings, autoCommentEnabled: e.target.checked })} />
          Post a comment with the draft's affiliate links right after upload
        </label>
        <label className="field" style={{ marginBottom: 0 }}>
          <span className="field-head">Comment template</span>
          <textarea rows={3} value={settings.autoCommentTemplate}
            disabled={!settings.autoCommentEnabled}
            placeholder={"🛒 Product link:\n{links}"}
            onChange={(e) => setSettings({ ...settings, autoCommentTemplate: e.target.value })} />
          <span className="field-hint">
            {"{links}"} = the draft's affiliate links, {"{title}"} = video title.
            Skipped when a draft has no links. Pinning isn't available in the
            YouTube API — pin the posted comment once in Studio/app.
            Scheduled videos get the comment at upload; it appears when they publish.
          </span>
        </label>
        {settings.autoCommentEnabled && !settings.commentScopeGranted && (
          <div className="banner inline" role="alert" style={{ marginTop: 14, marginBottom: 0, borderColor: "rgba(251, 191, 36, 0.4)", background: "rgba(251, 191, 36, 0.08)", color: "#fde68a" }}>
            <IconAlert size={16} />
            <span>
              Your default channel was connected before auto-comments
              existed and can't post comments yet. Go to Destination →
              remove it and connect again to grant comment permission.
            </span>
          </div>
        )}
      </div>

      <div className="panel">
        <h3><IconRefresh size={16} /> Updates
          <span className="muted" style={{ fontWeight: 500 }}>
            {upd.version ? `— you're on v${upd.version}` : ""}
          </span>
        </h3>
        <label className="check" style={{ marginBottom: 14 }}>
          <input type="checkbox" className="checkbox" checked={settings.autoUpdateCheck}
            onChange={(e) => void toggleAutoUpdate(e.target.checked)} />
          Check for updates on startup
        </label>
        <div className="row">
          <button onClick={() => void checkUpdate(true)} disabled={upd.checking || upd.downloading}>
            {upd.checking ? <span className="spinner" /> : <IconRefresh size={15} />}
            {upd.checking ? "Checking…" : "Check for updates"}
          </button>
          {upd.check?.status === "update" && (
            <button className="primary" onClick={openUpdateModal}>
              <IconDownload size={15} /> Update to v{upd.check.latestVersion}
            </button>
          )}
        </div>
        {upd.manualMessage && (
          <div className="banner ok inline" style={{ marginTop: 14, marginBottom: 0 }}>
            <IconCheck size={16} /><span>{upd.manualMessage}</span>
          </div>
        )}
        {upd.error && (
          <div className="banner error inline" role="alert" style={{ marginTop: 14, marginBottom: 0 }}>
            <IconAlert size={16} /><span>{upd.error}</span>
          </div>
        )}
        <p className="field-hint" style={{ marginTop: 12 }}>
          Updates come from GitHub Releases. Installing closes the app,
          runs the installer silently, and reopens on the new version —
          your channels, drafts and downloads stay put.
        </p>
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
        <button onClick={() => void updateGalleryDl()} disabled={updating}
          title="gallery-dl fetches Instagram sources; update it if Instagram fetch breaks">
          {updating ? <span className="spinner" /> : <IconDownload size={15} />}
          {updating ? "Updating…" : "Update gallery-dl"}
        </button>
      </div>
    </section>
  );
}
