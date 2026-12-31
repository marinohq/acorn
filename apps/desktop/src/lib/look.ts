/**
 * Looks: a whole appearance in one small file that people can share.
 *
 * A look from someone else is untrusted. It holds only colours, numbers and choices from
 * fixed lists, never CSS or URLs, so it can't hide a security warning or load anything.
 */
import type {
  CursorStyle,
  RgbColor,
  TerminalSettings,
  TerminalTheme,
  UiStyle,
  UiTheme,
} from "../types";

const LOOK_FORMAT = "acorn-look/1";
const LOOK_CODE_PREFIX = "acorn-look:";
export const MAX_LOOK_BYTES = 16 * 1024;

export const DENSITIES = ["compact", "cozy", "roomy"] as const;
export const BACKDROPS = ["none", "grid", "dots", "lines", "glow", "aurora", "dusk"] as const;
export const PANELS = ["solid", "glass"] as const;
export const TAB_STYLES = ["flush", "pill", "line"] as const;
export const SIDEBARS = ["left", "right"] as const;
export const UI_FONTS = {
  plex: '"IBM Plex Sans", "Acorn Symbols", system-ui, sans-serif',
  system: "system-ui, -apple-system, sans-serif",
  mono: '"JetBrains Mono", ui-monospace, monospace',
} as const;

export const DEFAULT_STYLE: UiStyle = {
  accent: null,
  radius: 9,
  density: "cozy",
  backdrop: "none",
  panels: "solid",
  tabs: "flush",
  sidebar: "left",
  uiFont: "plex",
};

export interface Look {
  format: typeof LOOK_FORMAT;
  name: string;
  author: string;
  mode: "dark" | "light";
  terminal: TerminalTheme | null;
  ui: UiTheme | null;
  style: UiStyle;
  font: {
    family: string;
    size: number;
    lineHeight: number;
    letterSpacing: number;
    cursor: CursorStyle;
    blink: boolean;
  };
}

const num = (v: unknown, min: number, max: number, fallback: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;
const oneOf = <T extends string>(v: unknown, list: readonly T[], fallback: T): T =>
  (list as readonly unknown[]).includes(v) ? (v as T) : fallback;
const obj = (v: unknown): Record<string, unknown> =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
const text = (v: unknown, max: number, fallback: string) => {
  const s = typeof v === "string" ? v.replace(/[\p{Cc}\p{Cf}]/gu, "").trim() : "";
  return s.slice(0, max) || fallback;
};

function rgb(v: unknown): RgbColor | null {
  // As Rust writes it. For a while such colours also got into saved settings.
  const hex = typeof v === "string" ? /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(v) : null;
  if (hex) {
    const [r, g, b] = hex.slice(1).map((x) => Number.parseInt(x, 16)) as [number, number, number];
    return { r, g, b };
  }
  const c = obj(v);
  const ok = (n: unknown): n is number =>
    typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= 255;
  return ok(c.r) && ok(c.g) && ok(c.b) ? { r: c.r, g: c.g, b: c.b } : null;
}

function colors<K extends string>(v: unknown, keys: readonly K[]): Record<K, RgbColor> | null {
  const src = obj(v);
  const out = {} as Record<K, RgbColor>;
  for (const k of keys) {
    const c = rgb(src[k]);
    if (!c) return null;
    out[k] = c;
  }
  return out;
}

/** A terminal theme from outside, or null when a colour is missing. */
export function terminalTheme(v: unknown): TerminalTheme | null {
  const c = colors(v, ["foreground", "background", "cursor", "selection_background"]);
  const ansi = obj(v).ansi;
  if (!c || !Array.isArray(ansi) || ansi.length !== 16) return null;
  const all = ansi.map(rgb);
  if (all.some((x) => x === null)) return null;
  return { name: text(obj(v).name, 60, "Theme"), ...c, ansi: all as RgbColor[] };
}

export function uiTheme(v: unknown): UiTheme | null {
  const c = colors(v, [
    "background",
    "surface",
    "surface_elevated",
    "border",
    "text",
    "text_muted",
    "accent",
    "danger",
  ]);
  return c && { is_dark: obj(v).is_dark !== false, ...c };
}

/** A font list with nothing in it that could end a CSS value. */
export function safeFontFamily(v: unknown, fallback: string): string {
  return typeof v === "string" && /^[\p{L}\p{N} ,"'_-]{1,200}$/u.test(v) ? v : fallback;
}

export function sanitizeStyle(v: unknown): UiStyle {
  const s = obj(v);
  const d = DEFAULT_STYLE;
  return {
    accent:
      typeof s.accent === "string" && /^#[0-9a-f]{6}$/i.test(s.accent)
        ? s.accent.toLowerCase()
        : null,
    radius: Math.round(num(s.radius, 0, 16, d.radius)),
    density: oneOf(s.density, DENSITIES, d.density),
    backdrop: oneOf(s.backdrop, BACKDROPS, d.backdrop),
    panels: oneOf(s.panels, PANELS, d.panels),
    tabs: oneOf(s.tabs, TAB_STYLES, d.tabs),
    sidebar: oneOf(s.sidebar, SIDEBARS, d.sidebar),
    uiFont: oneOf(s.uiFont, Object.keys(UI_FONTS) as (keyof typeof UI_FONTS)[], d.uiFont),
  };
}

/** Check an untrusted object. Throws a message a person can act on. */
export function parseLook(raw: unknown, defaultFont: string): Look {
  const r = obj(raw);
  if (r.format !== LOOK_FORMAT)
    throw new Error("This isn't an Acorn look (or it needs a newer version).");
  const terminal = r.terminal == null ? null : terminalTheme(r.terminal);
  const ui = r.ui == null ? null : uiTheme(r.ui);
  if ((r.terminal != null && !terminal) || (r.ui != null && !ui))
    throw new Error("This look has missing or invalid colours.");
  const f = obj(r.font);
  return {
    format: LOOK_FORMAT,
    name: text(r.name, 40, "Untitled look"),
    author: text(r.author, 40, "Unknown"),
    mode: r.mode === "light" ? "light" : "dark",
    terminal,
    ui,
    style: sanitizeStyle(r.style),
    font: {
      family: safeFontFamily(f.family, defaultFont),
      size: num(f.size, 8, 32, 14),
      lineHeight: num(f.lineHeight, 1, 2, 1.2),
      letterSpacing: num(f.letterSpacing, -2, 6, 0),
      cursor: oneOf(f.cursor, ["block", "bar", "underline"] as const, "block"),
      blink: f.blink !== false,
    },
  };
}

/** Accepts a share code or the JSON file itself. */
export function readLook(input: string, defaultFont: string): Look {
  const s = input.trim();
  if (s.length > MAX_LOOK_BYTES * 2) throw new Error("That is too large to be a look.");
  let raw: unknown;
  try {
    if (s.startsWith(LOOK_CODE_PREFIX)) {
      const b64 = s.slice(LOOK_CODE_PREFIX.length).replaceAll("-", "+").replaceAll("_", "/");
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      raw = JSON.parse(new TextDecoder().decode(bytes));
    } else raw = JSON.parse(s);
  } catch {
    throw new Error("Couldn't read that. Paste a whole acorn-look code or the JSON file.");
  }
  return parseLook(raw, defaultFont);
}

export function lookToCode(look: Look): string {
  const bytes = new TextEncoder().encode(JSON.stringify(look));
  const b64 = btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(""));
  return LOOK_CODE_PREFIX + b64.replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

export function lookFromSettings(s: TerminalSettings, name: string, author: string): Look {
  const raw = {
    format: LOOK_FORMAT,
    name,
    author,
    mode: s.theme,
    terminal: s.terminalTheme ?? null,
    ui: s.uiTheme ?? null,
    style: s.style,
    font: {
      family: s.fontFamily,
      size: s.fontSize,
      lineHeight: s.lineHeight,
      letterSpacing: s.letterSpacing,
      cursor: s.cursorStyle,
      blink: s.cursorBlink,
    },
  };
  return parseLook(raw, "monospace");
}

/** Everything a look doesn't cover (motion, scrollback, own CSS and font file) stays yours. */
export function applyLook(s: TerminalSettings, look: Look): TerminalSettings {
  return {
    ...s,
    theme: look.mode,
    themeId: null,
    terminalTheme: look.terminal,
    uiTheme: look.ui,
    style: look.style,
    // The included font is what a look has when its author chose none. That is no reason to
    // take away the font you chose.
    fontFamily: /^"?JetBrains ?Mono/.test(look.font.family) ? s.fontFamily : look.font.family,
    fontSize: look.font.size,
    lineHeight: look.font.lineHeight,
    letterSpacing: look.font.letterSpacing,
    cursorStyle: look.font.cursor,
    cursorBlink: look.font.blink,
  };
}

/** Black or white, whichever reads better on `hex`. */
export function readableOn(hex: string): "#000000" | "#ffffff" {
  const channel = (i: number) => {
    const c = Number.parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const luminance = 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
  return luminance > 0.179 ? "#000000" : "#ffffff";
}
