import type { Destination } from "../types";
import { IconCheck, IconStar } from "../icons";

/**
 * Multi-select destination chips: avatar + name, designed check state,
 * star on the default channel. Used by the Editor publish panel, the
 * bulk schedule dialog, and the Library selection dock.
 */
export default function DestinationPicker({
  destinations,
  selectedIds,
  onChange,
  compact = false,
  showHint = true,
}: {
  destinations: Destination[];
  selectedIds: number[];
  onChange: (ids: number[]) => void;
  compact?: boolean;
  showHint?: boolean;
}) {
  if (destinations.length === 0) {
    return (
      <p className="field-hint dest-picker-empty">
        No destination channel connected yet — connect one in the
        Destination tab, then pick where this posts.
      </p>
    );
  }
  const toggle = (id: number) => {
    onChange(
      selectedIds.includes(id)
        ? selectedIds.filter((x) => x !== id)
        : [...selectedIds, id],
    );
  };
  return (
    <div className={compact ? "dest-picker compact" : "dest-picker"}>
      <div className="dest-chips" role="group" aria-label="Post to channels">
        {destinations.map((d) => {
          const on = selectedIds.includes(d.id);
          return (
            <button
              key={d.id}
              type="button"
              className={on ? "dest-chip on" : "dest-chip"}
              aria-pressed={on}
              title={`${on ? "Don't post" : "Post"} to ${d.title}${d.handle ? ` (${d.handle})` : ""}`}
              onClick={() => toggle(d.id)}
            >
              {d.avatarUrl
                ? <img className="dest-chip-avatar" src={d.avatarUrl} alt="" decoding="async" />
                : <span className="dest-chip-avatar fallback">{d.title.charAt(0).toUpperCase()}</span>}
              <span className="dest-chip-name">{d.title}</span>
              {d.isDefault && (
                <span className="dest-chip-default" title="Default channel">
                  <IconStar size={11} />
                </span>
              )}
              <span className="dest-chip-check" aria-hidden="true">
                {on && <IconCheck size={11} />}
              </span>
            </button>
          );
        })}
      </div>
      {showHint && selectedIds.length > 1 && (
        <p className="field-hint dest-picker-hint">
          Same video on {selectedIds.length} channels — YouTube may treat
          identical uploads as duplicate content. Vary title/description
          per channel if that matters.
        </p>
      )}
      {showHint && selectedIds.length === 0 && (
        <p className="field-hint warn-text">Pick at least one channel to post to.</p>
      )}
    </div>
  );
}
