import { expect, it } from "vitest";
import css from "./app.css?raw";

function luminance(hex: string) {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => {
    const v = Number.parseInt(hex.slice(i, i + 2), 16) / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const ratio = (a: string, b: string) => {
  const [hi = 0, lo = 0] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

// jsdom draws nothing, so the accessibility tests can't see colours. Regression: in the light
// theme, "dev" and "Never connected" were too pale to read.
it.each([
  ["dark", css.slice(0, css.indexOf('[data-theme="light"] {'))],
  ["light", css.slice(css.indexOf('[data-theme="light"] {'))],
])("text colours of the %s theme can be read on its backgrounds", (_, block) => {
  const token = (name: string) => new RegExp(`--${name}: (#[0-9a-f]{6});`).exec(block)?.[1] ?? "";
  // Faint text is for pages, not for menus and dialogs.
  for (const text of ["text-primary", "text-muted", "text-faint", "ok", "danger", "info", "violet"])
    for (const back of [
      "bg-canvas",
      "bg-surface",
      ...(text === "text-faint" ? [] : ["bg-elevated"]),
    ])
      expect(ratio(token(text), token(back)), `${text} on ${back}`).toBeGreaterThanOrEqual(4.5);
});

/** `a` over `b`, with so much of `a`. */
const mix = (a: string, b: string, part: number) =>
  `#${[1, 3, 5]
    .map((i) => {
      const [x, y] = [a, b].map((c) => Number.parseInt(c.slice(i, i + 2), 16)) as [number, number];
      return Math.round(x * part + y * (1 - part))
        .toString(16)
        .padStart(2, "0");
    })
    .join("")}`;

// Regression: nobody could see where a field began, and its example text was too pale in light.
it("fields can be seen, and their example text read", () => {
  const light = css.slice(css.indexOf('[data-theme="light"] {'));
  const dark = css.slice(0, css.indexOf('[data-theme="light"] {'));
  const borders = [
    ...css.matchAll(/--field-border: color-mix\(in srgb, var\(--text-primary\) (\d+)%/g),
  ];
  const faded = /::placeholder \{\s*color: color-mix\(in srgb, var\(--text-muted\) (\d+)%/.exec(
    css,
  );
  expect(borders).toHaveLength(2);
  [dark, light].forEach((block, i) => {
    const token = (name: string) => new RegExp(`--${name}: (#[0-9a-f]{6});`).exec(block)?.[1] ?? "";
    for (const back of ["bg-canvas", "bg-surface", "bg-elevated"].map(token)) {
      const border = mix(token("text-primary"), back, Number(borders[i]?.[1]) / 100);
      expect(ratio(border, back)).toBeGreaterThanOrEqual(3);
      const example = mix(token("text-muted"), back, Number(faded?.[1]) / 100);
      expect(ratio(example, back)).toBeGreaterThanOrEqual(4.5);
    }
  });
});
