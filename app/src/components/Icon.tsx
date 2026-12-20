const PATHS: Record<string, string> = {
  record: "M12 4a8 8 0 100 16 8 8 0 000-16z",
  stop: "M7 7h10v10H7z",
  play: "M8 5.5v13l11-6.5z",
  pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
  // 6개의 이가 있는 톱니바퀴: 이 뿌리 반지름 6.8, 끝 반지름 9.5, 가운데 원 반지름 3 (24 격자의 중심 12,12)
  settings:
    "M10.22 5.44L10.61 2.60L13.39 2.60L13.78 5.44A6.8 6.8 0 0 1 16.79 7.18L19.44 6.09L20.84 8.51L18.57 10.26A6.8 6.8 0 0 1 18.57 13.74L20.84 15.49L19.44 17.91L16.79 16.82A6.8 6.8 0 0 1 13.78 18.56L13.39 21.40L10.61 21.40L10.22 18.56A6.8 6.8 0 0 1 7.21 16.82L4.56 17.91L3.16 15.49L5.43 13.74A6.8 6.8 0 0 1 5.43 10.26L3.16 8.51L4.56 6.09L7.21 7.18A6.8 6.8 0 0 1 10.22 5.44ZM15.00 12.00a3 3 0 1 0 -6 0a3 3 0 1 0 6 0",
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
