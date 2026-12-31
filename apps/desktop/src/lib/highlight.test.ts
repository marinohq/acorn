import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  addHighlight,
  highlightWords,
  recolorHighlight,
  removeHighlight,
  WordHighlighter,
} from "./highlight";

let term: Terminal;
let words: WordHighlighter;
const write = (s: string) => new Promise<void>((done) => term.write(s, done));

beforeEach(() => {
  term = new Terminal({ cols: 20, rows: 5, allowProposedApi: true });
  words = new WordHighlighter(term);
});
afterEach(() => {
  words.dispose();
  term.dispose();
  for (const w of highlightWords()) removeHighlight(w.text);
});

it("colours a word wherever it stands, whatever its case", async () => {
  addHighlight("error");
  await write("ok\r\nan ERROR, 2 errors");
  words.scan();
  expect(words.marked).toEqual([
    { row: 1, x: 3, width: 5, color: "amber" },
    { row: 1, x: 12, width: 5, color: "amber" },
  ]);
});

it("takes the text as it is, and the longest word first", async () => {
  addHighlight("10.0.0.1");
  addHighlight("fail");
  addHighlight("fail (x");
  await write("10a0b0c1 fail (x");
  words.scan();
  expect(words.marked).toEqual([{ row: 0, x: 9, width: 7, color: "green" }]);
});

it("counts columns behind wide letters, and follows a word into the next row", async () => {
  addHighlight("timeout");
  await write("日本 timeout --- timeout");
  words.scan();
  expect(words.marked.map(({ row, x, width }) => [row, x, width])).toEqual([
    [0, 5, 7],
    [0, 17, 3],
    [1, 0, 4],
  ]);
});

it("marks only what is on the screen, and forgets what changed", async () => {
  addHighlight("warn");
  for (let i = 0; i < 100; i++) await write(`warn ${i}\r\n`);
  words.scan();
  expect(words.marked).toHaveLength(4);
  const before = words.marked;
  words.scan();
  expect(words.marked).toEqual(before);
  await write("\x1b[2J");
  words.scan();
  expect(words.marked).toEqual([]);
});

it("leaves full-screen programs alone", async () => {
  addHighlight("warn");
  await write("warn");
  words.scan();
  expect(words.marked).toHaveLength(1);
  await write("\x1b[?1049hwarn");
  words.scan();
  expect(words.marked).toEqual([]);
});

it("follows the list of words, and stops when the terminal closes", async () => {
  await write("warn");
  const settle = () => new Promise((r) => setTimeout(r, 120));
  addHighlight("warn");
  await settle();
  expect(words.marked).toHaveLength(1);
  recolorHighlight("WARN");
  await settle();
  expect(words.marked[0]?.color).toBe("red");
  removeHighlight("warn");
  await settle();
  expect(words.marked).toEqual([]);
  words.dispose();
  addHighlight("warn");
  await settle();
  expect(words.marked).toEqual([]);
});

it("keeps the words, and refuses what is no word", async () => {
  expect(addHighlight("  ")).toBe(false);
  expect(addHighlight("x".repeat(65))).toBe(false);
  expect(addHighlight(" down ")).toBe(true);
  expect(addHighlight("DOWN")).toBe(true);
  expect(highlightWords()).toEqual([{ text: "down", color: "amber" }]);
  vi.resetModules();
  expect((await import("./highlight")).highlightWords()).toEqual(highlightWords());
  localStorage.setItem("acorn.highlight.v1", '[{"text":5},{"text":"up","color":"url(x)"},null]');
  vi.resetModules();
  expect((await import("./highlight")).highlightWords()).toEqual([{ text: "up", color: "amber" }]);
  for (let i = 0; i < 19; i++) expect(addHighlight(`w${i}`)).toBe(true);
  expect(addHighlight("one too many")).toBe(false);
});
