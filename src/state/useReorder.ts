import { useRef, useState, type DragEvent, type KeyboardEvent } from "react";

/**
 * Drag-and-drop + keyboard reordering for a vertical list of rows.
 *
 * Usage: spread `rowProps(item)` on each row element and append
 * `rowClass(item)` to its className. Clicks still work (HTML5 drag only
 * starts after movement). Alt+ArrowUp/Down on a focused row moves it.
 * `canDrag` restricts which rows may be dragged / dropped onto
 * (e.g. only queued upload items); non-draggable rows keep their slots.
 */
export function useReorder<T extends { id: number }>(
  items: T[],
  onReorder: (next: T[]) => void,
  canDrag: (item: T) => boolean = () => true,
) {
  const [dragId, setDragId] = useState<number | null>(null);
  const [drop, setDrop] = useState<{ id: number; before: boolean } | null>(null);
  const dragIdRef = useRef<number | null>(null);

  function move(fromId: number, toId: number, before: boolean) {
    if (fromId === toId) return;
    const from = items.findIndex((i) => i.id === fromId);
    if (from < 0) return;
    const next = [...items];
    const [moved] = next.splice(from, 1);
    let to = next.findIndex((i) => i.id === toId);
    if (to < 0) return;
    if (!before) to += 1;
    next.splice(to, 0, moved);
    if (next.every((item, i) => item.id === items[i].id)) return;
    onReorder(next);
  }

  function rowProps(item: T) {
    const draggable = canDrag(item);
    return {
      draggable,
      onDragStart: (e: DragEvent) => {
        if (!draggable) return;
        dragIdRef.current = item.id;
        setDragId(item.id);
        e.dataTransfer.effectAllowed = "move";
        // Firefox/WebView2 need data set for the drag to start.
        e.dataTransfer.setData("text/plain", String(item.id));
      },
      onDragOver: (e: DragEvent) => {
        if (dragIdRef.current === null || !draggable) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
        const before = e.clientY < rect.top + rect.height / 2;
        setDrop((d) => (d && d.id === item.id && d.before === before ? d : { id: item.id, before }));
      },
      onDrop: (e: DragEvent) => {
        e.preventDefault();
        const fromId = dragIdRef.current;
        if (fromId !== null && drop) move(fromId, drop.id, drop.before);
        dragIdRef.current = null;
        setDragId(null);
        setDrop(null);
      },
      onDragEnd: () => {
        dragIdRef.current = null;
        setDragId(null);
        setDrop(null);
      },
      onKeyDown: (e: KeyboardEvent) => {
        if (!e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown") || !draggable) return;
        e.preventDefault();
        const idx = items.findIndex((i) => i.id === item.id);
        const dir = e.key === "ArrowUp" ? -1 : 1;
        // Skip over non-draggable rows so queue items hop past done rows.
        let target = idx + dir;
        while (target >= 0 && target < items.length && !canDrag(items[target])) target += dir;
        if (target < 0 || target >= items.length) return;
        move(item.id, items[target].id, dir < 0);
      },
    };
  }

  function rowClass(item: T): string {
    let cls = "";
    if (dragId === item.id) cls += " reorder-dragging";
    if (drop && drop.id === item.id && dragId !== item.id) {
      cls += drop.before ? " reorder-drop-before" : " reorder-drop-after";
    }
    return cls;
  }

  return { rowProps, rowClass, dragging: dragId !== null };
}
