import type { IDecoration, IDisposable, IMarker, Terminal } from "@xterm/xterm";

/** Light enough for dark text, so a coloured word can be read on every theme. */
export const HIGHLIGHT_COLORS = {
  amber: "#f2c97d",
  red: "#ff8fa3",
  green: "#8bd5a0",
  blue: "#a9bcff",
  violet: "#dcbcfa",
} as const;
export type HighlightColor = keyof typeof HIGHLIGHT_COLORS;
const COLOR_NAMES = Object.keys(HIGHLIGHT_COLORS) as HighlightColor[];
const INK = "#111412";

export interface HighlightWord {
  text: string;
  color: HighlightColor;
}

const STORAGE_KEY = "acorn.highlight.v1";
const MAX_WORDS = 20;
const MAX_LENGTH = 64;

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** From storage, so nothing about it is certain. */
function sanitize(raw: unknown): HighlightWord[] {
  if (!Array.isArray(raw)) return [];
  const out: HighlightWord[] = [];
  for (const w of raw) {
    const text = typeof w?.text === "string" ? w.text.trim() : "";
    if (!text || text.length > MAX_LENGTH || out.some((o) => same(o.text, text))) continue;
    out.push({ text, color: COLOR_NAMES.includes(w.color) ? w.color : "amber" });
    if (out.length === MAX_WORDS) break;
  }
  return out;
}

let words: readonly HighlightWord[] | null = null;
const listeners = new Set<() => void>();

/** The words to colour in every terminal. The same array until they change. */
export function highlightWords(): readonly HighlightWord[] {
  if (!words) {
    try {
      words = sanitize(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null"));
    } catch {
      words = [];
    }
  }
  return words;
}

export function onHighlightWords(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function set(next: readonly HighlightWord[]) {
  words = sanitize(next);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(words));
  } catch {
    // They still work until the window closes.
  }
  for (const l of listeners) l();
}

/** False when it can't be added: empty, too long, or there are too many. */
export function addHighlight(text: string): boolean {
  const now = highlightWords();
  const wanted = text.trim();
  if (!wanted || wanted.length > MAX_LENGTH) return false;
  if (now.some((w) => same(w.text, wanted))) return true;
  if (now.length >= MAX_WORDS) return false;
  // The colour used least, so the first five words all look different.
  const uses = (c: HighlightColor) => now.filter((w) => w.color === c).length;
  const color = COLOR_NAMES.reduce((a, b) => (uses(b) < uses(a) ? b : a));
  set([...now, { text: wanted, color }]);
  return true;
}

export const removeHighlight = (text: string) =>
  set(highlightWords().filter((w) => !same(w.text, text)));

export const recolorHighlight = (text: string) =>
  set(
    highlightWords().map((w) => {
      if (!same(w.text, text)) return w;
      const next = COLOR_NAMES[(COLOR_NAMES.indexOf(w.color) + 1) % COLOR_NAMES.length];
      return { ...w, color: next ?? "amber" };
    }),
  );

/** Often enough to look immediate, rare enough not to slow a flood of output down. */
const EVERY_MS = 60;
/** A longer line is a dump, and its beginning can be out of sight. */
const MAX_WRAPPED = 40;

interface Mark {
  marker: IMarker;
  decoration: IDecoration;
  x: number;
  width: number;
  color: HighlightColor;
}

/**
 * Colours the chosen words where a terminal shows them. Only the rows on the screen are looked at
 * and marked, so the length of the scrollback doesn't matter. Text and selection stay as they are.
 */
export class WordHighlighter implements IDisposable {
  private marks: Mark[] = [];
  private words: readonly HighlightWord[] = [];
  private pattern: RegExp | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly sub: IDisposable;
  private readonly stop: () => void;

  constructor(private readonly term: Terminal) {
    this.sub = term.onRender(() => this.soon());
    this.stop = onHighlightWords(() => this.load());
    this.load();
  }

  private load() {
    this.words = highlightWords();
    // The longest first: "error 500" wins over "error".
    const parts = this.words
      .map((w) => w.text.replace(/[\\^$.*+?()[\]{}|/]/g, "\\$&"))
      .sort((a, b) => b.length - a.length);
    this.pattern = parts.length ? new RegExp(parts.join("|"), "giu") : null;
    this.soon();
  }

  private soon() {
    if (this.timer !== undefined || (!this.pattern && !this.marks.length)) return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      this.scan();
    }, EVERY_MS);
  }

  /** What should be coloured now, by row, column, width and colour. */
  private wanted(): Map<string, { row: number; x: number; width: number; color: HighlightColor }> {
    const out = new Map<string, { row: number; x: number; width: number; color: HighlightColor }>();
    const buffer = this.term.buffer.active;
    // Programs that take the whole screen have colours of their own.
    if (!this.pattern || buffer.type !== "normal") return out;
    const last = Math.min(buffer.length, buffer.viewportY + this.term.rows);
    let row = buffer.viewportY;
    for (let n = 0; n < MAX_WRAPPED && row > 0 && buffer.getLine(row)?.isWrapped; n++) row--;
    while (row < last) {
      const top = row;
      let text = "";
      do {
        text += buffer.getLine(row)?.translateToString(false) ?? "";
        row++;
      } while (row < last && buffer.getLine(row)?.isWrapped);
      const found = [...text.matchAll(this.pattern)];
      if (!found.length) continue;
      // Wide characters take two cells, so a place in the text is not a column.
      const cells: Array<{ row: number; x: number; width: number }> = [];
      for (let y = top; y < row; y++) {
        const line = buffer.getLine(y);
        for (let x = 0; line && x < line.length; x++) {
          const cell = line.getCell(x);
          const width = cell?.getWidth() ?? 0;
          if (!cell || width === 0) continue;
          for (let i = 0; i < (cell.getChars() || " ").length; i++)
            cells.push({ row: y, x, width });
        }
      }
      for (const m of found) {
        const color = this.words.find((w) => same(w.text, m[0]))?.color ?? "amber";
        // A word that goes on in the next row needs a mark in each.
        const word = cells.slice(m.index, m.index + m[0].length);
        for (const y of new Set(word.map((c) => c.row))) {
          const part = word.filter((c) => c.row === y);
          const [from, to] = [part[0], part[part.length - 1]];
          if (!from || !to) continue;
          const width = to.x + to.width - from.x;
          out.set(`${y}:${from.x}:${width}:${color}`, { row: y, x: from.x, width, color });
        }
      }
    }
    return out;
  }

  /** Bring the marks in line with the screen. Changes nothing when they already are. */
  scan() {
    const wanted = this.wanted();
    this.marks = this.marks.filter((m) => {
      const key = `${m.marker.line}:${m.x}:${m.width}:${m.color}`;
      if (!m.marker.isDisposed && wanted.delete(key)) return true;
      m.decoration.dispose();
      m.marker.dispose();
      return false;
    });
    const { baseY, cursorY } = this.term.buffer.active;
    for (const { row, x, width, color } of wanted.values()) {
      const marker = this.term.registerMarker(row - baseY - cursorY);
      const decoration = this.term.registerDecoration({
        marker,
        x,
        width,
        backgroundColor: HIGHLIGHT_COLORS[color],
        foregroundColor: INK,
      });
      if (decoration) this.marks.push({ marker, decoration, x, width, color });
      else marker.dispose();
    }
  }

  /** What is coloured, for tests. */
  get marked() {
    return this.marks.map((m) => ({ row: m.marker.line, x: m.x, width: m.width, color: m.color }));
  }

  dispose() {
    clearTimeout(this.timer);
    this.sub.dispose();
    this.stop();
    for (const m of this.marks) m.decoration.dispose();
    this.marks = [];
  }
}
