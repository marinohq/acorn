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

export type Legible = Record<
  "text" | "muted" | "accent" | "danger" | "faint" | "edge" | "ok" | "warn" | "info" | "violet",
  RgbColor
>;

/** The text colours of a theme, each moved no further than it takes to read it on every ground. */
export function legibleTheme(ui: UiTheme): Legible {
  const pages = [ui.background, ui.surface, ui.surface_elevated];
  // The strip beside the pages (--bg-rail).
  const withRail = [...pages, mix(ui.background, BLACK, ui.is_dark ? 0.84 : 0.96)];
  // And a row that is chosen.
  const everywhere = [...withRail, mix(ui.background, ui.text, 0.9)];
  const worst = (c: RgbColor, grounds: RgbColor[]) =>
    Math.min(...grounds.map((g) => contrast(c, g)));
  const end = worst(BLACK, pages) > worst(WHITE, pages) ? BLACK : WHITE;
  const moved = (c: RgbColor, grounds: RgbColor[], need: number) => {
    for (let part = 1; part > 0; part -= 0.04) {
      const to = mix(c, end, part);
      if (worst(to, grounds) >= need) return to;
    }
    return null;
  };
  const legible = (c: RgbColor, ...wanted: RgbColor[][]): RgbColor => {
    if (wanted[0] && worst(c, wanted[0]) >= ENOUGH) return c;
    for (const grounds of wanted)
      for (const need of [ROOM, ENOUGH]) {
        const to = moved(c, grounds, need);
        if (to) return to;
      }
    return end;
  };
  // What the author chose is only changed when a page can't be read with it.
  const theirs = (c: RgbColor) => legible(c, pages);
  const ours = (c: RgbColor) => legible(c, everywhere, pages);
  const states = STATES[end === BLACK ? "light" : "dark"];
  return {
    text: theirs(ui.text),
    muted: legible(ui.text_muted, withRail, pages),
    accent: theirs(ui.accent),
    danger: theirs(ui.danger),
    faint: ours(states.faint),
    edge: moved(ui.border, pages, EDGE) ?? end,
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
export function lightnessLimit(ui: UiTheme): number {
  const grounds = [ui.background, ui.surface, ui.surface_elevated].map(luminance);
  // For greys, luminance is the third power of this lightness. The rest is room for strong hues.
  const need = ENOUGH * 1.25;
  return ui.is_dark
    ? Math.min(0.97, Math.max(0.72, Math.cbrt((Math.max(...grounds) + 0.05) * need - 0.05)))
    : Math.max(0.1, Math.min(0.48, Math.cbrt((Math.min(...grounds) + 0.05) / need - 0.05)));
}
