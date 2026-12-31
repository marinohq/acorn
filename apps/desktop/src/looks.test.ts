import { describe, expect, it } from "vitest";
import { MAX_LOOK_BYTES, parseLook } from "./lib/look";
import type { RgbColor, TerminalTheme, UiTheme } from "./types";

const all = import.meta.glob<string>("../../../community/looks/*.json", {
  query: "?raw",
  import: "default",
  eager: true,
});
const byName = new Map(Object.entries(all).map(([p, text]) => [p.split("/").pop() ?? p, text]));
const read = (f: string) => byName.get(f) ?? "";
const files = [...byName.keys()].filter((f) => f !== "index.json");

function contrast(a: RgbColor, b: RgbColor): number {
  const lum = (c: RgbColor) => {
    const [r, g, bl] = [c.r, c.g, c.b].map((v) => {
      const s = v / 255;
      return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
    }) as [number, number, number];
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

describe("community looks", () => {
  it.each(files)("%s is valid, complete and readable", (file) => {
    expect(file).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*\.json$/);
    const text = read(file);
    expect(text.length).toBeLessThan(MAX_LOOK_BYTES);
    const raw = JSON.parse(text);
    // Nothing was dropped or corrected, so the file does what its author saw.
    expect(parseLook(raw, "FALLBACK")).toEqual(raw);
    if (raw.terminal)
      expect(contrast(raw.terminal.foreground, raw.terminal.background)).toBeGreaterThan(4.5);
    if (raw.ui) {
      expect(contrast(raw.ui.text, raw.ui.background)).toBeGreaterThan(4.5);
      expect(contrast(raw.ui.text_muted, raw.ui.background)).toBeGreaterThan(4.5);
    }
  });

  // Programs print whole lines in these colours, and menus use the raised background.
  it.each(files)("%s can be read in every colour", (file) => {
    const { terminal, ui } = JSON.parse(read(file)) as { terminal: TerminalTheme; ui: UiTheme };
    terminal.ansi.forEach((c, i) => {
      // 0 is a background for most programs, 8 is meant to be faint.
      if (i === 0) return;
      const least = i === 8 ? 3 : 4.5;
      expect(contrast(c, terminal.background), `colour ${i}`).toBeGreaterThanOrEqual(least);
    });
    expect(contrast(terminal.foreground, terminal.selection_background)).toBeGreaterThan(4.5);
    for (const key of ["text", "text_muted", "accent", "danger"] as const)
      expect(contrast(ui[key], ui.surface_elevated), key).toBeGreaterThanOrEqual(4.5);
  });

  it("no two looks share a name, and each uses its own colours", () => {
    const looks = files.map((f) => JSON.parse(read(f)));
    expect(new Set(looks.map((l) => l.name.toLowerCase())).size).toBe(looks.length);
    expect(new Set(looks.map((l) => JSON.stringify(l.terminal.ansi))).size).toBe(looks.length);
  });

  it("index.json is up to date (run `pnpm community`)", () => {
    const looks = files.sort().map((f) => JSON.parse(read(f)));
    expect(JSON.parse(read("index.json"))).toEqual({ looks });
  });
});
