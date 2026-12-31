// Fails when a text size, weight, gap, padding or corner isn't one of the named values in app.css.
// Lines that need another value say why: `/* size: reason */` on the same line.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const src = fileURLToPath(new URL("../src", import.meta.url));

const inPx = (v) => {
  const m = /^-?(\d*\.?\d+)(rem|px)$/.exec(v);
  return m && Number(m[1]) * (m[2] === "rem" ? 16 : 1);
};
const raw = (value) => value.split(/[\s,()*+]+/).map(inPx).filter((n) => n);
// Hairlines and the corners of thin bars are not spacing.
const small = (max) => (value) => raw(value).every((n) => n <= max);

const RULES = [
  [/^font-size$/, small(0), "use --text-xs … --text-xl"],
  [/^font-weight$/, (v) => /^(400|500|600|inherit)$/.test(v), "use 400, 500 or 600"],
  [/^(row-|column-)?gap$/, small(2), "use --space-1 … --space-8"],
  // Above 40px it is page layout, not spacing between things.
  [
    /^(padding|margin)(-[a-z-]+)?$/,
    (v) => raw(v).every((n) => n <= 2 || n > 40),
    "use --space-1 … --space-8",
  ],
  [
    /^border-(.+-)?radius$/,
    (v) => raw(v).every((n) => n <= 3 || n > 100),
    "use --radius-sm, --radius or --radius-lg",
  ],
  // Loops are not moves from one state to another, and Motion off ends them.
  [
    /^(transition|animation)(-duration|-delay)?$/,
    (v) => v.includes("infinite") || v.includes("!important") || !/[\d.]m?s\b/.test(v),
    "use --quick, --dur or --far",
  ],
];

const problems = [];
for (const file of readdirSync(src, { recursive: true }).filter((f) => f.endsWith(".css"))) {
  const lines = readFileSync(join(src, file), "utf8").split("\n");
  lines.forEach((line, i) => {
      // A selector left behind when its rule was deleted silently joins the next rule.
      if (/^[.a-z#[][^{}]*,$/.test(line) && /^\s*(\/\*|$)/.test(lines[i + 1] ?? "")) {
        problems.push(`src/${file}:${i + 1}  ${line}  → a selector list can't continue past a comment`);
      }
      const m = /^\s*([a-z-]+):\s*([^;]+);/.exec(line);
      if (!m || line.includes("/* size:") || line.includes("--ui-scale")) return; // the root size
      const rule = RULES.find(([prop]) => prop.test(m[1]));
      if (rule && !rule[1](m[2])) problems.push(`src/${file}:${i + 1}  ${line.trim()}  → ${rule[2]}`);
    });
}
if (problems.length) {
  console.error(`${problems.length} sizes outside the interface rules:\n${problems.join("\n")}`);
  process.exit(1);
}
