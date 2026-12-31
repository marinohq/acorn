/**
 * Per-host colours. A small named palette rather than free hex, so every
 * colour has a tuned value for both themes (see --hc-* in app.css) and stored
 * preferences can't smuggle arbitrary CSS.
 */
export const HOST_COLORS = [
  { key: "red", label: "Red" },
  { key: "amber", label: "Amber" },
  { key: "green", label: "Green" },
  { key: "teal", label: "Teal" },
  { key: "blue", label: "Blue" },
  { key: "violet", label: "Violet" },
  { key: "pink", label: "Pink" },
  { key: "slate", label: "Slate" },
] as const;

export type HostColor = (typeof HOST_COLORS)[number]["key"];

const KEYS = new Set<string>(HOST_COLORS.map((c) => c.key));

export function isHostColor(v: unknown): v is HostColor {
  return typeof v === "string" && KEYS.has(v);
}

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** "Just now", "5 min ago", "3 h ago", "Yesterday", "4 days ago", then a date. */
export function formatAgo(at: number, now: number = Date.now()): string {
  const d = now - at;
  if (d < MIN) return "Just now";
  if (d < HOUR) return `${Math.floor(d / MIN)} min ago`;
  if (d < DAY) return `${Math.floor(d / HOUR)} h ago`;
  if (d < 2 * DAY) return "Yesterday";
  if (d < 14 * DAY) return `${Math.floor(d / DAY)} days ago`;
  const date = new Date(at);
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  return date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  });
}
