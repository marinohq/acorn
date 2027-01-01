/** How the window is arranged. Presets to start from, and switches to mix them. */
export interface Layout {
  /** Keep the server list in view, or hide it until asked for. */
  list: boolean;
  /** Leave the page icons in view while the server list is hidden. */
  icons: boolean;
  /** Open a server's files beside its terminal, or on a page with both computers. */
  files: "beside" | "page";
  /** Start with the server used last, a prompt and every server, what was going on, or the map. */
  start: "server" | "prompt" | "home" | "map";
  /** List servers by where they belong, or sessions by what needs you first. */
  order: "place" | "needs";
  /** Draw the way to the server above its terminal. */
  way: boolean;
  /** Show open sessions under their server, or as tabs on top. */
  sessions: "server" | "tabs";
  /** Widths in rem, so they follow the interface size. */
  listWidth: number;
  filesWidth: number;
}

export const LIST_WIDTH = { min: 11, max: 28 };
export const FILES_WIDTH = { min: 18, max: 48 };

type Switches = Omit<Layout, "listWidth" | "filesWidth" | "icons">;

const SERVERS: Switches = {
  list: true,
  files: "beside",
  start: "server",
  order: "place",
  way: false,
  sessions: "server",
};

export const PRESETS: ReadonlyArray<{ id: string; name: string; note: string; is: Switches }> = [
  {
    id: "servers",
    name: "Servers",
    note: "Every server in sight, with its sessions under it.",
    is: SERVERS,
  },
  {
    id: "focus",
    name: "Focus",
    note: "The terminal gets the window. Servers are one search away.",
    is: { ...SERVERS, list: false, start: "prompt", sessions: "tabs" },
  },
  {
    id: "den",
    name: "Den",
    note: "Starts where you left off: what finished, what failed, what you used last.",
    is: { ...SERVERS, start: "home" },
  },
  {
    id: "route",
    name: "Route",
    note: "Starts with the map, and draws the way to a server above its terminal.",
    is: { ...SERVERS, list: false, start: "map", way: true, sessions: "tabs" },
  },
  {
    id: "watch",
    name: "Watch",
    note: "Sessions sorted by what needs you. For many at once.",
    is: { ...SERVERS, start: "home", order: "needs" },
  },
];

export const DEFAULT_LAYOUT: Layout = {
  list: true,
  icons: false,
  files: "beside",
  start: "server",
  order: "place",
  way: false,
  sessions: "server",
  listWidth: 14,
  filesWidth: 26,
};

export function presetOf(l: Layout): string | null {
  const same = ({ is }: { is: Switches }) =>
    (Object.keys(is) as Array<keyof Switches>).every((k) => is[k] === l[k]);
  return PRESETS.find(same)?.id ?? null;
}

/** Sessions can only be under their server while the list is showing. */
export const tabsOnTop = (l: Layout): boolean => l.sessions === "tabs" || !l.list;

export const clampTo = (n: number, { min, max }: { min: number; max: number }): number =>
  Math.min(max, Math.max(min, n));

const STARTS: readonly unknown[] = ["server", "prompt", "home", "map"] satisfies Layout["start"][];

/** Read a layout from storage, one value at a time. */
export function sanitizeLayout(raw: unknown): Layout {
  const r = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const d = DEFAULT_LAYOUT;
  const width = (v: unknown, fallback: number, range: { min: number; max: number }) =>
    typeof v === "number" && Number.isFinite(v) ? clampTo(v, range) : fallback;
  return {
    list: typeof r.list === "boolean" ? r.list : d.list,
    icons: r.icons === true,
    files: r.files === "page" ? "page" : d.files,
    start: STARTS.includes(r.start) ? (r.start as Layout["start"]) : d.start,
    order: r.order === "needs" ? "needs" : d.order,
    way: r.way === true,
    sessions: r.sessions === "tabs" ? "tabs" : d.sessions,
    listWidth: width(r.listWidth, d.listWidth, LIST_WIDTH),
    filesWidth: width(r.filesWidth, d.filesWidth, FILES_WIDTH),
  };
}
