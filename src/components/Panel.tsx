import { useState, type ReactNode } from "react";
import { IconChevron } from "../icons";

/** Collapsible editor panel; collapse state persists per panel id. */
export default function Panel({ id, title, icon, className, children }: {
  id: string; title: string; icon: ReactNode; className?: string; children: ReactNode;
}) {
  const [collapsed, setCollapsed] = useState<boolean>(() => {
    try { return !!JSON.parse(localStorage.getItem("instant-yt-editor-collapsed") || "{}")[id]; }
    catch { return false; }
  });
  function toggle() {
    setCollapsed((c) => {
      try {
        const map = JSON.parse(localStorage.getItem("instant-yt-editor-collapsed") || "{}");
        map[id] = !c;
        localStorage.setItem("instant-yt-editor-collapsed", JSON.stringify(map));
      } catch { /* storage unavailable */ }
      return !c;
    });
  }
  return (
    <div className={`panel${className ? ` ${className}` : ""}${collapsed ? " collapsed" : ""}`}>
      <button type="button" className="panel-head" onClick={toggle} aria-expanded={!collapsed}>
        {icon}
        <span className="panel-title">{title}</span>
        <IconChevron size={15} className="panel-chev" />
      </button>
      <div className="panel-body"><div className="panel-body-inner">{children}</div></div>
    </div>
  );
}

