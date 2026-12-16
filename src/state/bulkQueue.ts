import { api } from "../api";
import type { BulkEnqueueResult } from "../types";

/**
 * Before a bulk "post now": how the daily pacing cap splits the batch.
 * The worker uploads up to `uploadsPerDay` per local day and simply
 * leaves the rest queued — they roll to following days on their own.
 * Returns a confirm-dialog message when the batch won't all post today,
 * null when it fits (or stats can't be read — never block on that).
 */
export async function bulkPostCapWarning(count: number): Promise<string | null> {
  try {
    const s = await api.queueStats();
    const remaining = Math.max(0, s.uploadsPerDay - s.doneToday - s.dueQueued);
    if (count <= remaining) return null;
    const today = Math.min(count, remaining);
    const later = count - today;
    const days = Math.ceil(later / Math.max(1, s.uploadsPerDay));
    return (
      `Daily pacing cap is ${s.uploadsPerDay} uploads/day`
      + (s.doneToday > 0 ? ` (${s.doneToday} already posted today)` : "")
      + (s.dueQueued > 0 ? ` (${s.dueQueued} already queued ahead)` : "")
      + `.\n\n${today} of these ${count} will post today; the other ${later} stay queued`
      + ` and roll to the next ${days} day${days === 1 ? "" : "s"} automatically`
      + ` (app must be open for those uploads). Continue?`
    );
  } catch {
    return null;
  }
}

/** One-line summary of a bulk enqueue for notice / job-done label. */
export function bulkResultSummary(result: BulkEnqueueResult, verb: string): string {
  const q = result.queued.length;
  const skipped = result.skipped.length;
  let msg = `${verb} ${q} upload${q === 1 ? "" : "s"}`;
  if (skipped > 0) {
    const already = result.skipped.filter((s) => s.reason.includes("already")).length;
    msg += ` · skipped ${skipped}`
      + (already === skipped
        ? " (already in queue)"
        : already > 0
          ? ` (${already} already in queue)`
          : ` (${result.skipped[0].reason})`);
  }
  return msg;
}
