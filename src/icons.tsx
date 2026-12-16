/** Inline SVG icon set — one stroke weight (1.9), round caps, currentColor. */

type P = { size?: number; className?: string };

function base(size: number, className?: string) {
  return {
    width: size, height: size, viewBox: "0 0 24 24", fill: "none",
    stroke: "currentColor", strokeWidth: 1.9,
    strokeLinecap: "round" as const, strokeLinejoin: "round" as const,
    className, "aria-hidden": true,
  };
}

export const IconPlay = ({ size = 16, className }: P) => (
  <svg {...base(size, className)} fill="currentColor" stroke="none">
    <path d="M8.5 5.8v12.4c0 .9 1 1.5 1.8 1L20 13a1.15 1.15 0 0 0 0-2L10.3 4.8c-.8-.5-1.8.1-1.8 1Z" />
  </svg>
);
export const IconLibrary = ({ size = 18, className }: P) => (
  <svg {...base(size, className)}>
    <rect x="3" y="4" width="18" height="16" rx="3" />
    <path d="m10 9.5 5 2.5-5 2.5v-5Z" fill="currentColor" stroke="none" />
  </svg>
);
export const IconEditor = ({ size = 18, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M12 20h9" /><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5Z" />
  </svg>
);
export const IconUpload = ({ size = 18, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M12 16V4m0 0 4.5 4.5M12 4 7.5 8.5" />
    <path d="M4 16.5V19a1.5 1.5 0 0 0 1.5 1.5h13A1.5 1.5 0 0 0 20 19v-2.5" />
  </svg>
);
export const IconSettings = ({ size = 18, className }: P) => (
  <svg {...base(size, className)}>
    <circle cx="12" cy="12" r="3.2" />
    <path d="M12 2.8v2.6M12 18.6v2.6M2.8 12h2.6M18.6 12h2.6M5.5 5.5l1.8 1.8M16.7 16.7l1.8 1.8M18.5 5.5l-1.8 1.8M7.3 16.7l-1.8 1.8" />
  </svg>
);
export const IconPlus = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}><path d="M12 5v14M5 12h14" /></svg>
);
export const IconLink = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M10 14a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7" />
    <path d="M14 10a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" />
  </svg>
);
export const IconRefresh = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M20 12a8 8 0 1 1-2.3-5.6" /><path d="M20 3.5V8h-4.5" />
  </svg>
);
export const IconDownload = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M12 4v11m0 0 4.5-4.5M12 15 7.5 10.5" />
    <path d="M4 17.5V19a1.5 1.5 0 0 0 1.5 1.5h13A1.5 1.5 0 0 0 20 19v-1.5" />
  </svg>
);
export const IconSend = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M21 3 10.5 13.5" /><path d="M21 3 14 21l-3.5-7.5L3 10 21 3Z" />
  </svg>
);
export const IconX = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}><path d="M6 6l12 12M18 6 6 18" /></svg>
);
export const IconCheck = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}><path d="m4.5 12.5 5 5 10-11" /></svg>
);
export const IconAlert = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M12 4 2.8 20h18.4L12 4Z" /><path d="M12 10v4.5" /><path d="M12 17.4h.01" strokeWidth={2.6} />
  </svg>
);
export const IconTrash = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M4 7h16M9.5 7V4.5A1.5 1.5 0 0 1 11 3h2a1.5 1.5 0 0 1 1.5 1.5V7" />
    <path d="M6 7l1 13h10l1-13" /><path d="M10 11v6M14 11v6" />
  </svg>
);
export const IconClock = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}><circle cx="12" cy="12" r="8.5" /><path d="M12 7.5V12l3 2" /></svg>
);
export const IconImage = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <rect x="3" y="5" width="18" height="14" rx="2.5" />
    <circle cx="8.5" cy="10" r="1.6" /><path d="m4.5 17.5 5-5 3.5 3.5 3-3 3.5 3.5" />
  </svg>
);
export const IconFilm = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <rect x="3" y="4.5" width="18" height="15" rx="2.5" />
    <path d="M7.5 4.5v15M16.5 4.5v15M3 9h4.5M3 15h4.5M16.5 9H21M16.5 15H21" />
  </svg>
);
export const IconChevron = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}><path d="m9 5 7 7-7 7" /></svg>
);
export const IconExternal = ({ size = 13, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M14 4h6v6" /><path d="M20 4 11 13" />
    <path d="M19 13.5V19a1.5 1.5 0 0 1-1.5 1.5h-12A1.5 1.5 0 0 1 4 19V7a1.5 1.5 0 0 1 1.5-1.5H11" />
  </svg>
);
export const IconSave = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M5 3.5h11L20.5 8v12a1 1 0 0 1-1 1h-15a1 1 0 0 1-1-1v-15a1 1 0 0 1 1.5-1.5Z" />
    <path d="M8 3.5v5h8v-5M8 21v-7h8v7" />
  </svg>
);
export const IconZap = ({ size = 15, className }: P) => (
  <svg {...base(size, className)} fill="currentColor" stroke="none">
    <path d="M13 2 4.5 13.5H11L9.5 22 19 10h-6.5L13 2Z" />
  </svg>
);
export const IconScissors = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <circle cx="6" cy="6" r="2.6" /><circle cx="6" cy="18" r="2.6" />
    <path d="M8.2 7.8 20 19M8.2 16.2 20 5" />
  </svg>
);
export const IconCrop = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M6 2.5v13a2 2 0 0 0 2 2h13.5" /><path d="M2.5 6H15a2 2 0 0 1 2 2v13.5" />
  </svg>
);
export const IconRotate = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M20.5 12a8.5 8.5 0 1 1-2.5-6" /><path d="M21 3v5h-5" />
  </svg>
);
export const IconFlip = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M12 3v18" strokeDasharray="3 3" />
    <path d="M9 7 4.5 12 9 17V7Z" /><path d="m15 7 4.5 5L15 17V7Z" />
  </svg>
);
export const IconVolume = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M4 9.5v5h3.5L13 19V5L7.5 9.5H4Z" />
    <path d="M16 9.5a3.6 3.6 0 0 1 0 5M18.5 7a7 7 0 0 1 0 10" />
  </svg>
);
export const IconPause = ({ size = 16, className }: P) => (
  <svg {...base(size, className)} fill="currentColor" stroke="none">
    <rect x="6" y="4.5" width="4" height="15" rx="1.2" />
    <rect x="14" y="4.5" width="4" height="15" rx="1.2" />
  </svg>
);
export const IconWand = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="m5 19 9.5-9.5" /><path d="M15 4l.6 1.9L17.5 6.5l-1.9.6L15 9l-.6-1.9L12.5 6.5l1.9-.6L15 4Z" />
    <path d="M19.5 11l.4 1.2 1.2.4-1.2.4-.4 1.2-.4-1.2-1.2-.4 1.2-.4.4-1.2Z" />
  </svg>
);
export const IconGrip = ({ size = 15, className }: P) => (
  <svg {...base(size, className)} fill="currentColor" stroke="none">
    <circle cx="9" cy="6" r="1.7" /><circle cx="15" cy="6" r="1.7" />
    <circle cx="9" cy="12" r="1.7" /><circle cx="15" cy="12" r="1.7" />
    <circle cx="9" cy="18" r="1.7" /><circle cx="15" cy="18" r="1.7" />
  </svg>
);

export const IconType = ({ size = 16, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M5 6V4.5A1.5 1.5 0 0 1 6.5 3h11A1.5 1.5 0 0 1 19 4.5V6" />
    <path d="M12 3v18" /><path d="M9 21h6" />
  </svg>
);
export const IconCopy = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
  </svg>
);

export const IconStar = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z" />
  </svg>
);

export const IconInstagram = ({ size = 15, className }: P) => (
  <svg {...base(size, className)}>
    <rect x="3.5" y="3.5" width="17" height="17" rx="4.5" />
    <circle cx="12" cy="12" r="3.8" />
    <circle cx="17.2" cy="6.8" r="0.6" fill="currentColor" stroke="none" />
  </svg>
);
