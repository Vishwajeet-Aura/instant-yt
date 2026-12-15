/**
 * Bulk-schedule time computation: start time + fixed spacing, optionally
 * confined to a daily window (e.g. only post 09:00–21:00, skip overnight).
 * Pure function — the dialog previews exactly what confirm will enqueue.
 */

export interface DailyWindow {
  enabled: boolean;
  /** "HH:MM" local */
  from: string;
  /** "HH:MM" local, must be after `from` */
  to: string;
}

function parseHm(hm: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hm);
  if (!m) return null;
  const mins = Number(m[1]) * 60 + Number(m[2]);
  return mins >= 0 && mins < 24 * 60 ? mins : null;
}

export function windowValid(w: DailyWindow): boolean {
  if (!w.enabled) return true;
  const from = parseHm(w.from);
  const to = parseHm(w.to);
  return from !== null && to !== null && from < to;
}

/** Push `t` forward into the daily window if it falls outside it. */
function clampToWindow(t: Date, w: DailyWindow): Date {
  if (!w.enabled || !windowValid(w)) return t;
  const from = parseHm(w.from)!;
  const to = parseHm(w.to)!;
  const mins = t.getHours() * 60 + t.getMinutes() + t.getSeconds() / 60;
  const out = new Date(t);
  if (mins < from) {
    out.setHours(Math.floor(from / 60), from % 60, 0, 0);
  } else if (mins >= to) {
    out.setDate(out.getDate() + 1);
    out.setHours(Math.floor(from / 60), from % 60, 0, 0);
  }
  return out;
}

/**
 * One time per item, in order: first at `start` (clamped into the window),
 * each next `spacingMinutes` after the previous, clamped again — so a
 * spacing that lands overnight rolls to the next window opening instead of
 * posting at 3 AM.
 */
export function computeBulkTimes(
  count: number,
  start: Date,
  spacingMinutes: number,
  window: DailyWindow,
): Date[] {
  const times: Date[] = [];
  let t = clampToWindow(new Date(start), window);
  for (let i = 0; i < count; i++) {
    times.push(new Date(t));
    t = clampToWindow(new Date(t.getTime() + spacingMinutes * 60_000), window);
  }
  return times;
}

export function fmtBulkTime(d: Date): string {
  const today = new Date();
  const sameDay = d.toDateString() === today.toDateString();
  const tomorrow = new Date(today);
  tomorrow.setDate(today.getDate() + 1);
  const day = sameDay
    ? "Today"
    : d.toDateString() === tomorrow.toDateString()
      ? "Tomorrow"
      : d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  return `${day} · ${time}`;
}

/** Value for <input type="datetime-local"> in local time. */
export function toLocalInput(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
