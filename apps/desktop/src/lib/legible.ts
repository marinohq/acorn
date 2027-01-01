import type { RgbColor, UiTheme } from "../types";

// A theme brings eight colours. The others, such as the one for staging, are ours, and were chosen
// for our own backgrounds. On somebody else's they have to move until they can be read.

/** WCAG AA for text. */
const ENOUGH = 4.5;
/** A colour that has to move anyway goes a little further: some lines stand on a tint. */
const ROOM = 5.8;
/** WCAG AA for the edge of a field or a card. */
const EDGE = 3;

function luminance({ r, g, b }: RgbColor): number {
  const [x, y, z] = [r, g, b].map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * x + 0.7152 * y + 0.0722 * z;
}

export function contrast(a: RgbColor, b: RgbColor): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** `part` of `a`, the rest `b`. */
const mix = (a: RgbColor, b: RgbColor, part: number): RgbColor => {
  const at = (k: keyof RgbColor) => Math.round(a[k] * part + b[k] * (1 - part));
  return { r: at("r"), g: at("g"), b: at("b") };
};

const BLACK: RgbColor = { r: 0, g: 0, b: 0 };
const WHITE: RgbColor = { r: 255, g: 255, b: 255 };

const STATES = {
  dark: {
    faint: { r: 169, g: 146, b: 127 },
    ok: { r: 127, g: 207, b: 149 },
    warn: { r: 232, g: 176, b: 79 },
    info: { r: 121, g: 184, b: 224 },
    violet: { r: 183, g: 156, b: 242 },
  },
  light: {
    faint: { r: 119, g: 96, b: 79 },
    ok: { r: 28, g: 106, b: 58 },
    warn: { r: 147, g: 92, b: 6 },
    info: { r: 31, g: 106, b: 158 },
    violet: { r: 106, g: 75, b: 201 },
  },
};

/** The colours of lines and dots, as in app.css. They need less than text does. */
const LINES = {
  dark: {
    red: { r: 240, g: 122, b: 114 },
    amber: { r: 232, g: 176, b: 79 },
    green: { r: 111, g: 208, b: 143 },
    teal: { r: 79, g: 207, b: 192 },
    blue: { r: 106, g: 168, b: 240 },
    violet: { r: 178, g: 154, b: 245 },
    pink: { r: 239, g: 134, b: 192 },
    slate: { r: 154, g: 167, b: 184 },
  },
  light: {
    red: { r: 200, g: 55, b: 47 },
    amber: { r: 168, g: 103, b: 15 },
    green: { r: 47, g: 138, b: 76 },
    teal: { r: 27, g: 134, b: 121 },
    blue: { r: 47, g: 111, b: 196 },
    violet: { r: 114, g: 85, b: 200 },
    pink: { r: 184, g: 58, b: 132 },
    slate: { r: 93, g: 106, b: 124 },
  },
};
export const LINE_NAMES = Object.keys(LINES.dark) as (keyof typeof LINES.dark)[];

/** The pages of our own two themes, as in app.css. */
const OUR_PAGES = {
  dark: [
    { r: 33, g: 25, b: 22 },
    { r: 42, g: 32, b: 28 },
    { r: 51, g: 40, b: 35 },
  ],
  light: [{ r: 249, g: 242, b: 237 }, WHITE],
};

const pagesOf = (ui: UiTheme) => [ui.background, ui.surface, ui.surface_elevated];
const worst = (c: RgbColor, grounds: RgbColor[]) => Math.min(...grounds.map((g) => contrast(c, g)));
/** Where colours have to move to on these pages: to black or to white. */
const endOf = (pages: RgbColor[]) => (worst(BLACK, pages) > worst(WHITE, pages) ? BLACK : WHITE);

/** `c`, moved towards `end` until it has `need` on every ground. */
function moved(c: RgbColor, end: RgbColor, grounds: RgbColor[], need: number): RgbColor | null {
  for (let part = 1; part > 0; part -= 0.04) {
    const to = mix(c, end, part);
    if (worst(to, grounds) >= need) return to;
  }
  return null;
}

/** The accent somebody picked, on the pages it will stand on. `ui` is null for our own themes. */
export function legibleAccent(accent: RgbColor, ui: UiTheme | null, dark: boolean): RgbColor {
  const pages = ui ? pagesOf(ui) : OUR_PAGES[dark ? "dark" : "light"];
  const end = endOf(pages);
  return moved(accent, end, pages, ENOUGH) ?? end;
}

/** Lines and dots of a map, and the colours of hosts. */
export function legibleLines(ui: UiTheme): Record<(typeof LINE_NAMES)[number], RgbColor> {
  const pages = pagesOf(ui);
  const end = endOf(pages);
  const from = LINES[end === BLACK ? "light" : "dark"];
  const to = { ...from };
  for (const name of LINE_NAMES) to[name] = moved(from[name], end, pages, EDGE) ?? end;
  return to;
}

export type Legible = Record<
  "text" | "muted" | "accent" | "danger" | "faint" | "edge" | "ok" | "warn" | "info" | "violet",
  RgbColor
>;

/** The text colours of a theme, each moved no further than it takes to read it on every ground. */
export function legibleTheme(ui: UiTheme, dark = ui.is_dark): Legible {
  const pages = pagesOf(ui);
  // The strip beside the pages (--bg-rail).
  const withRail = [...pages, mix(ui.background, BLACK, dark ? 0.84 : 0.96)];
  const end = endOf(pages);
  const legible = (c: RgbColor, ...wanted: RgbColor[][]): RgbColor => {
    if (wanted[0] && worst(c, wanted[0]) >= ENOUGH) return c;
    for (const grounds of wanted)
      for (const need of [ROOM, ENOUGH]) {
        const to = moved(c, end, grounds, need);
        if (to) return to;
      }
    return end;
  };
  // What the author chose is only changed when a page can't be read with it.
  const text = legible(ui.text, pages);
  // Also on a tint of itself, as in the banner for broadcasting (--danger-soft).
  const onItsTint = (c: RgbColor): RgbColor => {
    for (let part = 1; part > 0; part -= 0.04) {
      const to = mix(c, end, part);
      if (worst(to, [...pages, ...pages.map((p) => mix(to, p, 0.14))]) >= ENOUGH) return to;
    }
    return legible(c, pages);
  };
  // Under the pointer (--hover).
  const hovered = pages.map((p) => mix(text, p, 0.06));
  // And a row that is chosen.
  const everywhere = [...withRail, mix(ui.background, text, 0.9)];
  const ours = (c: RgbColor) => legible(c, everywhere, pages);
  const states = STATES[end === BLACK ? "light" : "dark"];
  return {
    text,
    muted: legible(ui.text_muted, [...withRail, ...hovered], withRail, pages),
    accent: legible(ui.accent, pages),
    danger: onItsTint(ui.danger),
    faint: ours(states.faint),
    edge: moved(ui.border, end, pages, EDGE) ?? end,
    ok: ours(states.ok),
    warn: ours(states.warn),
    info: ours(states.info),
    violet: ours(states.violet),
  };
}

/**
 * How light (OKLCH) a colour of any hue may be at most on a light theme, or has to be at least on a
 * dark one. For the colours people give their own environments, which app.css limits with this.
 */
export function lightnessLimit(ui: UiTheme, dark = ui.is_dark): number {
  const grounds = pagesOf(ui).map(luminance);
  // For greys, luminance is the third power of this lightness. The rest is room for strong hues.
  const need = ENOUGH * 1.25;
  return dark
    ? Math.min(0.97, Math.max(0.72, Math.cbrt((Math.max(...grounds) + 0.05) * need - 0.05)))
    : Math.max(0.1, Math.min(0.48, Math.cbrt((Math.min(...grounds) + 0.05) / need - 0.05)));
}
