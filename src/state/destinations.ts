import type { Destination } from "../types";

/**
 * Remembered bulk destination selection (Editor bulk + Library
 * one-flow share it). Stored ids are filtered against the live
 * destination list; empty/invalid falls back to the default channel.
 */
const KEY = "instant-yt-bulk-destinations";

export function loadBulkDestinationIds(destinations: Destination[]): number[] {
  let stored: number[] = [];
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    if (Array.isArray(raw)) stored = raw.filter((v) => typeof v === "number");
  } catch { /* corrupted storage = no memory */ }
  const valid = stored.filter((id) => destinations.some((d) => d.id === id));
  if (valid.length > 0) return valid;
  const def = destinations.find((d) => d.isDefault) ?? destinations[0];
  return def ? [def.id] : [];
}

export function saveBulkDestinationIds(ids: number[]) {
  localStorage.setItem(KEY, JSON.stringify(ids));
}

/** "Aura Collection" / "Aura Collection +2 more" for notices. */
export function destinationSummary(destinations: Destination[], ids: number[]): string {
  const names = ids
    .map((id) => destinations.find((d) => d.id === id)?.title)
    .filter((n): n is string => !!n);
  if (names.length === 0) return "your destination channel";
  if (names.length === 1) return names[0];
  return `${names[0]} +${names.length - 1} more`;
}
