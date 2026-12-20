const PATHS: Record<string, string> = {
  record: "M12 4a8 8 0 100 16 8 8 0 000-16z",
  stop: "M7 7h10v10H7z",
  play: "M8 5.5v13l11-6.5z",
  pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
  settings:
    "M12 15.5a3.5 3.5 0 100-7 3.5 3.5 0 000 7zM19.4 13a7.5 7.5 0 000-2l2-1.5-2-3.4-2.4 1a7.5 7.5 0 00-1.7-1L15 3.5h-4l-.3 2.6a7.5 7.5 0 00-1.7 1l-2.4-1-2 3.4 2 1.5a7.5 7.5 0 000 2l-2 1.5 2 3.4 2.4-1a7.5 7.5 0 001.7 1l.3 2.6h4l.3-2.6a7.5 7.5 0 001.7-1l2.4 1 2-3.4z",
  folder: "M3 6.5A1.5 1.5 0 014.5 5h4l2 2h9A1.5 1.5 0 0121 8.5v9a1.5 1.5 0 01-1.5 1.5h-15A1.5 1.5 0 013 17.5z",
  more: "M5 12m-1.6 0a1.6 1.6 0 103.2 0 1.6 1.6 0 10-3.2 0M12 12m-1.6 0a1.6 1.6 0 103.2 0 1.6 1.6 0 10-3.2 0M19 12m-1.6 0a1.6 1.6 0 103.2 0 1.6 1.6 0 10-3.2 0",
  check: "M5 12.5l4.5 4.5L19 7.5",
  alert: "M12 4l9 16H3zM12 10v4M12 17v.5",
  trash: "M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12M10 11v5M14 11v5",
  search: "M11 4a7 7 0 100 14 7 7 0 000-14zM20 20l-4-4",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6L6 18",
  down: "M6 9l6 6 6-6",
  volumeOff: "M5 9v6h4l5 4V5L9 9zM17 9l4 6M21 9l-4 6",
  arrowDown: "M12 5v14M6 13l6 6 6-6",
};

const FILLED = new Set(["record", "stop", "play", "pause", "more"]);

export function Icon({ name, size = 16 }: { name: keyof typeof PATHS; size?: number }) {
  const filled = FILLED.has(name);
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      aria-hidden="true"
      fill={filled ? "currentColor" : "none"}
      stroke={filled ? "none" : "currentColor"}
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={PATHS[name]} />
    </svg>
  );
}
