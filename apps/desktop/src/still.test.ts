import { expect, it } from "vitest";
import css from "./styles/app.css?raw";

// The light of a working session pulsed. Every key typed set it off, and WebKit then looked at the
// page 60 times a second: half the work of typing, also where nothing was painted.
it("nothing moves for as long as a session works, records or waits", () => {
  const endless = [...css.matchAll(/animation: (\S+) [^;]*infinite/g)].map(([, name]) => name);
  // While the user waits for one thing, and the example cursor in Appearance.
  expect(endless).toEqual(["spin", "pulse", "packet"]);
});

it("no two animations share a name", () => {
  const names = [...css.matchAll(/@keyframes (\S+)/g)].map(([, name]) => name);
  expect(new Set(names).size).toBe(names.length);
});

// Only these two are moved by the graphics chip alone. For anything else, clip-path above all,
// WebKit draws that part of the page again on the processor for every single frame.
it("everything that moves only slides, turns or fades", () => {
  const files = import.meta.glob("./**/*.{ts,tsx}", {
    query: "?raw",
    import: "default",
    eager: true,
  });
  for (const [name, text] of Object.entries(files) as [string, string][]) {
    // A new theme draws the whole window again anyway. Its circle was measured without a graphics
    // chip: 22 frames, a glow alone 19, every element fading by itself 20.
    const body = name.endsWith("/lib/motion.ts")
      ? text.replace(/function openTheme[\s\S]*?\n\}/, "")
      : text;
    if (!name.includes(".test.")) expect(body, name).not.toMatch(/\bclipPath\b/);
  }
  const costly = /(?<![\w-])(clip-path|width|height|top|left|box-shadow|filter|background[\w-]*):/;
  for (const [, name, body] of css.matchAll(/@keyframes (\S+) \{([\s\S]*?)\n\}/g))
    expect(body, name).not.toMatch(costly);
});

it("dozens of preview cards don't each fade in on a layer of their own", () => {
  const enter = [...css.matchAll(/\.page-enter[^{]*\{/g)].map(([rule]) => rule).join("\n");
  expect(enter).not.toBe("");
  expect(enter).not.toMatch(/look-grid|theme-grid/);
});
