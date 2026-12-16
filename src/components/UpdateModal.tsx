import { useEffect } from "react";
import {
  dismissUpdateModal, installUpdate, skipThisVersion, useUpdate,
} from "../state/update";
import { IconAlert, IconCheck, IconDownload, IconExternal, IconX, IconZap } from "../icons";

function fmtMB(bytes: number): string {
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** Release notes are markdown; show them as readable plain text. */
function Notes({ text }: { text: string }) {
  const clean = text
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .trim();
  return <div className="update-notes">{clean}</div>;
}

export default function UpdateModal() {
  const u = useUpdate();
  const check = u.check;

  useEffect(() => {
    if (!u.modalOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") dismissUpdateModal();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [u.modalOpen]);

  if (!u.modalOpen || !check || check.status !== "update") return null;

  const p = u.progress;
  const pct = p ? Math.floor(p.percent) : 0;

  return (
    <div
      className="modal"
      role="dialog"
      aria-modal="true"
      aria-label={`Update available: version ${check.latestVersion}`}
      onClick={(e) => { if (e.target === e.currentTarget) dismissUpdateModal(); }}
    >
      <div className="modal-box update-box">
        <div className="modal-head">
          <span className="update-badge"><IconZap size={18} /></span>
          <div className="update-head-text">
            <h3>instant-yt v{check.latestVersion} is available</h3>
            <p className="muted">
              You&apos;re on v{check.currentVersion}
              {check.assetSize ? ` · installer ${fmtMB(check.assetSize)}` : ""}
              {check.publishedAt
                ? ` · released ${new Date(check.publishedAt).toLocaleDateString()}`
                : ""}
            </p>
          </div>
          <button
            className="ghost update-close"
            onClick={dismissUpdateModal}
            disabled={u.downloading}
            aria-label="Dismiss update"
          >
            <IconX size={16} />
          </button>
        </div>

        {check.notes && <Notes text={check.notes} />}

        {u.installError && (
          <div className="banner error inline" role="alert" style={{ marginTop: 14, marginBottom: 0 }}>
            <IconAlert size={16} />
            <span>{u.installError}</span>
          </div>
        )}

        {u.downloading ? (
          <div className="update-progress" role="status" aria-live="polite">
            <span className="progress">
              <span style={{ width: `${p?.status === "downloading" ? pct : 100}%` }} />
            </span>
            <div className="progress-label">
              <span>
                {p?.status === "installing"
                  ? "Installing — the app will close and reopen…"
                  : p?.status === "verifying"
                    ? "Verifying download…"
                    : `Downloading update… ${pct}%`}
              </span>
              {p && p.totalBytes > 0 && (
                <span>{fmtMB(p.downloadedBytes)} / {fmtMB(p.totalBytes)}</span>
              )}
            </div>
          </div>
        ) : (
          <>
            <p className="field-hint" style={{ marginTop: 14 }}>
              The app closes, installs silently, and reopens on the new
              version. Channels, drafts, downloads and your destination
              connection are untouched; interrupted uploads resume.
            </p>
            <div className="modal-foot">
              <button className="primary" autoFocus onClick={() => void installUpdate()}>
                <IconDownload size={15} /> Download &amp; install
              </button>
              <button onClick={dismissUpdateModal}>Later</button>
              <button className="ghost" onClick={() => void skipThisVersion()}>
                Skip this version
              </button>
              <span className="spacer" />
              {check.releaseUrl && (
                <a href={check.releaseUrl}>
                  Release page <IconExternal size={12} />
                </a>
              )}
            </div>
            {u.installError && (
              <p className="field-hint">
                <IconCheck size={12} /> Nothing was changed — you&apos;re still on
                v{check.currentVersion}. Retry, or grab the installer from the
                release page.
              </p>
            )}
          </>
        )}
      </div>
    </div>
  );
}
