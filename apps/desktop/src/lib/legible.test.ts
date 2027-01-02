import { describe, expect, it } from "vitest";
import css from "../styles/app.css?raw";
import type { RgbColor, UiTheme } from "../types";
import { contrast, legibleAccent, legibleLines, legibleTheme, lightnessLimit } from "./legible";

const c = (r: number, g: number, b: number): RgbColor => ({ r, g, b });
const theme = (more: Partial<UiTheme>): UiTheme => ({
  is_dark: false,
  background: c(249, 242, 237),
  surface: c(255, 255, 255),
  surface_elevated: c(255, 255, 255),
  border: c(230, 215, 204),
  text: c(44, 26, 18),
  text_muted: c(109, 87, 75),
  accent: c(156, 93, 63),
  danger: c(176, 40, 35),
  ...more,
});
const grounds = (t: UiTheme) => [t.background, t.surface, t.surface_elevated];
const worst = (t: UiTheme, colour: RgbColor) =>
  Math.min(...grounds(t).map((g) => contrast(colour, g)));

describe("colours that can be read", () => {
  it("leaves a theme alone that is fine", () => {
    const t = theme({});
    const { text, muted, accent, danger } = legibleTheme(t);
    expect([text, muted, accent, danger]).toEqual([t.text, t.text_muted, t.accent, t.danger]);
  });

  it("moves status colours on a ground nobody planned for, and keeps them apart", () => {
    const t = theme({ background: c(221, 165, 138), surface: c(240, 205, 186) });
    const { violet, ok, warn, info } = legibleTheme(t);
    for (const colour of [violet, ok, warn, info])
      expect(worst(t, colour)).toBeGreaterThanOrEqual(4.5);
    expect(new Set([violet, ok, warn, info].map((x) => JSON.stringify(x))).size).toBe(4);
  });

  it("reaches the tints too: a banner for dangers, a row under the pointer", () => {
    const mix = (a: RgbColor, b: RgbColor, part: number) =>
      c(
        ...([
          a.r * part + b.r * (1 - part),
          a.g * part + b.g * (1 - part),
          a.b * part + b.b * (1 - part),
        ] as [number, number, number]),
      );
    // The colours of Den, and of a theme whose muted text only just passes on its pages.
    const t = theme({
      background: c(221, 165, 138),
      surface: c(240, 205, 186),
      surface_elevated: c(246, 220, 205),
      danger: c(140, 20, 20),
      text_muted: c(95, 55, 38),
    });
    const { text, muted, danger } = legibleTheme(t);
    for (const page of grounds(t)) {
      expect(contrast(danger, mix(danger, page, 0.14)), "danger").toBeGreaterThanOrEqual(4.45);
      expect(contrast(muted, mix(text, page, 0.06)), "muted").toBeGreaterThanOrEqual(4.45);
    }
    // Just enough on the pages, too little on the tints.
    const close = theme({ danger: c(191, 48, 43), text_muted: c(123, 101, 89) });
    expect(worst(close, close.danger)).toBeGreaterThan(4.5);
    const fixed = legibleTheme(close);
    for (const page of grounds(close)) {
      const [tint, hover] = [mix(fixed.danger, page, 0.14), mix(close.text, page, 0.06)];
      expect(contrast(fixed.danger, tint)).toBeGreaterThanOrEqual(4.45);
      expect(contrast(fixed.muted, hover)).toBeGreaterThanOrEqual(4.45);
    }
  });

  it("lets our own two themes show a danger on its tint", () => {
    const hex = (name: string, which: number): RgbColor => {
      const found = [...css.matchAll(new RegExp(`--${name}: #([0-9a-f]{6});`, "g"))][which]?.[1];
      const n = Number.parseInt(found ?? "", 16);
      return c(n >> 16, (n >> 8) & 255, n & 255);
    };
    for (const which of [0, 1]) {
      const danger = hex("danger", which);
      for (const name of ["bg-canvas", "bg-surface", "bg-elevated"]) {
        const page = hex(name, which);
        const at = (k: keyof RgbColor) => danger[k] * 0.14 + page[k] * 0.86;
        const tint = c(at("r"), at("g"), at("b"));
        expect(contrast(danger, tint), `${name} ${which}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("holds for any colours somebody could choose", () => {
    // Always the same numbers, so a failure can be repeated.
    let seed = 7;
    const next = () => {
      seed = (seed * 16807) % 2147483647;
      return seed % 256;
    };
    const any = () => c(next(), next(), next());
    for (let i = 0; i < 2_000; i++) {
      const ground = any();
      const near = (by: number) =>
        c(
          ...([ground.r, ground.g, ground.b].map((v) => Math.min(255, v + by)) as [
            number,
            number,
            number,
          ]),
        );
      const t = theme({
        is_dark: next() > 127,
        background: ground,
        surface: near(6),
        surface_elevated: near(12),
        text: any(),
        text_muted: any(),
        accent: any(),
        danger: any(),
      });
      // On a middle grey even black and white only just pass, so they are the limit.
      const best = Math.max(worst(t, c(0, 0, 0)), worst(t, c(255, 255, 255)));
      for (const [name, colour] of Object.entries(legibleTheme(t)))
        expect(worst(t, colour), `${name} of theme ${i}`).toBeGreaterThanOrEqual(
          Math.min(name === "edge" ? 3 : 4.5, best) - 0.01,
        );
    }
  });

  it("limits people's own colours only as far as the background asks for", () => {
    expect(lightnessLimit(theme({}))).toBe(0.48);
    const den = lightnessLimit(theme({ background: c(221, 165, 138) }));
    expect(den).toBeLessThan(0.45);
    expect(den).toBeGreaterThan(0.1);
    expect(lightnessLimit(theme({ background: c(128, 128, 128) }))).toBeGreaterThanOrEqual(0.1);
    const black = c(10, 10, 10);
    expect(
      lightnessLimit(
        theme({ is_dark: true, background: black, surface: black, surface_elevated: black }),
      ),
    ).toBe(0.72);
  });

  it("moves an accent somebody picked, on our own themes too", () => {
    const pale = c(240, 208, 96);
    const white = c(255, 255, 255);
    expect(contrast(pale, white)).toBeLessThan(2);
    expect(contrast(legibleAccent(pale, null, false), white)).toBeGreaterThanOrEqual(4.5);
    expect(legibleAccent(pale, null, true)).toEqual(pale);
  });

  it("keeps the lines of a map visible on any ground", () => {
    const t = theme({ background: c(221, 165, 138), surface: c(240, 205, 186) });
    for (const line of Object.values(legibleLines(t)))
      expect(worst(t, line)).toBeGreaterThanOrEqual(3);
  });

  it("goes by the mode of the page when a look says something else about its colours", () => {
    const t = theme({ is_dark: true });
    expect(lightnessLimit(t, false)).toBeLessThanOrEqual(0.48);
  });
});
