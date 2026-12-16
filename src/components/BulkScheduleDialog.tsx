import { useEffect, useMemo, useState } from "react";
import { IconClock, IconX } from "../icons";
import {
  computeBulkTimes, fmtBulkTime, toLocalInput, windowValid, type DailyWindow,
} from "../state/bulkSchedule";
import type { Destination } from "../types";
import DestinationPicker from "./DestinationPicker";

export interface BulkItem {
  id: number;
  title: string;
}

const SPACINGS: [number, string][] = [
  [30, "Every 30 minutes"],
  [60, "Every 1 hour"],
  [120, "Every 2 hours"],
  [180, "Every 3 hours"],
  [360, "Every 6 hours"],
  [720, "Every 12 hours"],
  [1440, "Every 24 hours"],
];

/**
 * Bulk schedule: start + spacing (+ optional daily window) with a live
 * preview of every item's slot, in the order given. Confirm hands the
 * computed times back; the caller enqueues.
 */
export default function BulkScheduleDialog({
  items,
  busy,
  destinations,
  destinationIds,
  onDestinationIdsChange,
  onConfirm,
  onCancel,
}: {
  items: BulkItem[];
  busy: boolean;
  destinations: Destination[];
  destinationIds: number[];
  onDestinationIdsChange: (ids: number[]) => void;
  onConfirm: (times: Date[]) => void;
  onCancel: () => void;
}) {
  const [start, setStart] = useState(() => {
    const d = new Date();
    d.setDate(d.getDate() + 1);
    d.setHours(9, 0, 0, 0);
    return toLocalInput(d);
  });
  const [spacing, setSpacing] = useState(180);
  const [customHours, setCustomHours] = useState("");
  const [win, setWin] = useState<DailyWindow>({ enabled: false, from: "09:00", to: "21:00" });

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && !busy) onCancel(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, onCancel]);

  const spacingMinutes = customHours.trim() !== ""
    ? Math.round(Number(customHours) * 60)
    : spacing;
  const startDate = start ? new Date(start) : null;
  const startValid = !!startDate && !Number.isNaN(startDate.getTime())
    && startDate.getTime() > Date.now() + 5 * 60_000;
  const spacingValid = Number.isFinite(spacingMinutes) && spacingMinutes >= 5;
  const winOk = windowValid(win);
  const destCount = Math.max(1, destinationIds.length);
  const valid = startValid && spacingValid && winOk && items.length > 0
    && (destinations.length === 0 || destinationIds.length > 0);

  const times = useMemo(
    () => (valid && startDate
      ? computeBulkTimes(items.length, startDate, spacingMinutes, win)
      : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [items.length, start, spacingMinutes, win, valid],
  );

  const spanDays = times.length > 1
    ? Math.max(1, Math.ceil((times[times.length - 1].getTime() - times[0].getTime()) / 86_400_000) + 1)
    : 1;

  return (
    <div className="modal" role="dialog" aria-modal="true" aria-label="Bulk schedule"
      onMouseDown={(e) => { if (e.target === e.currentTarget && !busy) onCancel(); }}>
      <div className="modal-box bulk-box">
        <div className="modal-head">
          <h3>
            <IconClock size={17} /> Schedule {items.length} video{items.length === 1 ? "" : "s"}
          </h3>
          <button className="ghost" onClick={onCancel} disabled={busy} aria-label="Close">
            <IconX size={16} />
          </button>
        </div>

        <div className="bulk-controls">
          <div className="field">
            <span className="field-head">Post to</span>
            <DestinationPicker
              destinations={destinations}
              selectedIds={destinationIds}
              onChange={onDestinationIdsChange}
            />
            {destinationIds.length > 1 && (
              <span className="field-hint">
                Each video uploads once per channel — {items.length} videos ×{" "}
                {destinationIds.length} channels = {items.length * destinationIds.length} uploads
                against the shared daily quota.
              </span>
            )}
          </div>
          <label className="field">
            <span className="field-head">First post</span>
            <input
              type="datetime-local"
              className="schedule-input"
              value={start}
              min={toLocalInput(new Date())}
              onChange={(e) => setStart(e.target.value)}
            />
            {!startValid && <span className="field-hint warn-text">Pick a time at least 5 minutes ahead.</span>}
          </label>

          <label className="field">
            <span className="field-head">Spacing</span>
            <select
              value={customHours.trim() !== "" ? "custom" : String(spacing)}
              onChange={(e) => {
                if (e.target.value === "custom") setCustomHours("4");
                else { setCustomHours(""); setSpacing(Number(e.target.value)); }
              }}
            >
              {SPACINGS.map(([mins, label]) => (
                <option key={mins} value={mins}>{label}</option>
              ))}
              <option value="custom">Custom…</option>
            </select>
            {customHours.trim() !== "" && (
              <span className="bulk-custom">
                Every
                <input
                  type="number" min={0.1} step={0.5} value={customHours}
                  aria-label="Custom spacing in hours"
                  onChange={(e) => setCustomHours(e.target.value)}
                />
                hours
              </span>
            )}
            {!spacingValid && <span className="field-hint warn-text">Spacing must be at least 5 minutes.</span>}
          </label>

          <div className="field">
            <label className="check">
              <input
                type="checkbox" className="checkbox" checked={win.enabled}
                onChange={(e) => setWin((w) => ({ ...w, enabled: e.target.checked }))}
              />
              Only post within a daily window
            </label>
            {win.enabled && (
              <span className="bulk-window">
                <input type="time" className="schedule-input" value={win.from}
                  aria-label="Window start"
                  onChange={(e) => setWin((w) => ({ ...w, from: e.target.value }))} />
                to
                <input type="time" className="schedule-input" value={win.to}
                  aria-label="Window end"
                  onChange={(e) => setWin((w) => ({ ...w, to: e.target.value }))} />
              </span>
            )}
            {win.enabled && !winOk && (
              <span className="field-hint warn-text">Window end must be after its start.</span>
            )}
            {win.enabled && winOk && (
              <span className="field-hint">Slots that would land outside roll to the next window opening — nothing posts overnight.</span>
            )}
          </div>
        </div>

        <div className="bulk-preview-head">
          <span>Preview — in rail order</span>
          {times.length > 0 && (
            <span className="muted">
              {fmtBulkTime(times[0])} → {fmtBulkTime(times[times.length - 1])}
              {spanDays > 1 ? ` · spans ~${spanDays} days` : ""}
            </span>
          )}
        </div>
        <div className="bulk-preview">
          {items.map((item, i) => (
            <div key={item.id} className="bulk-preview-row">
              <span className="bulk-preview-idx num">{i + 1}</span>
              <span className="bulk-preview-title">{item.title || "(untitled)"}</span>
              <span className="bulk-preview-time num">
                {times[i] ? fmtBulkTime(times[i]) : "—"}
              </span>
            </div>
          ))}
        </div>

        <div className="modal-foot">
          <span className="field-hint" style={{ flex: 1, marginTop: 0 }}>
            Already-queued drafts are skipped automatically. Videos upload now as
            private and YouTube publishes each at its slot — the app can be closed
            once uploads finish. Publishing makes them public, whatever each
            draft's privacy setting says.
          </span>
          <button onClick={onCancel} disabled={busy}>Cancel</button>
          <button className="primary" disabled={!valid || busy}
            onClick={() => onConfirm(times)}>
            {busy ? <span className="spinner" /> : <IconClock size={15} />}
            Schedule {items.length * destCount}
          </button>
        </div>
      </div>
    </div>
  );
}
