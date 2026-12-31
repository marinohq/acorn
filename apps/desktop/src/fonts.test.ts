import { expect, it } from "vitest";

/**
 * A character no included font has sends WebKitGTK through every font on the computer: 50 ms for
 * the first "❯" on a fast laptop, in the middle of opening a page.
 */
const css = Object.values(
  import.meta.glob<string>("./fonts/symbols.css", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
)[0] as string;
const files = import.meta.glob("./fonts/*.woff2");
const sources = import.meta.glob<string>(["./**/*.{ts,tsx}", "!./**/*.test.*", "!./test/**"], {
  query: "?raw",
  import: "default",
  eager: true,
});
const covered = [...css.matchAll(/U\+([0-9A-F]+)(?:-([0-9A-F]+))?/g)].map(([, from, to]) => [
  Number.parseInt(from as string, 16),
  Number.parseInt(to ?? (from as string), 16),
]);
const has = (c: string) =>
  covered.some(
    ([a, b]) => (c.codePointAt(0) ?? 0) >= (a ?? 0) && (c.codePointAt(0) ?? 0) <= (b ?? 0),
  );

it("includes the arrows, box lines and signs that prompts and this app draw", () => {
  for (const c of "❯➜→←↑↓≠─│├└╭╰●⚠✗\ue0b0\ue0a0") expect(has(c), c).toBe(true);
});

it("has no sign in the app that no included font can draw", () => {
  const elsewhere = /[ -\u024f\n\t\u0370-\u03ff\u2000-\u206f\u20ac\u2122\u{1f000}-\u{1ffff}]/u;
  const missing = new Set<string>();
  for (const source of Object.values(sources))
    for (const c of source) if (!elsewhere.test(c) && !has(c)) missing.add(c);
  expect(Object.keys(sources).length).toBeGreaterThan(50);
  expect([...missing]).toEqual([]);
});

it("names font files that exist", () => {
  const named = [...css.matchAll(/url\("\.\/([^"]+)"\)/g)].map((m) => `./fonts/${m[1]}`);
  expect([...new Set(named)].sort()).toEqual(Object.keys(files).sort());
  expect(named).toHaveLength(3);
});
