/**
 * The one search. Every list uses it, so a query means the same everywhere:
 *
 * - each word has to be found, in any order and in any field ("prod pg")
 * - letters may be left out between the beginnings of words ("ppp" finds prod-pg-primary)
 * - accents and case don't matter
 * - when nothing fits, one typing mistake per word is forgiven, two swapped letters included
 */

/** Character for character, so positions stay those of the text on the screen. */
const fold = (text: string) =>
  Array.from({ length: text.length }, (_, i) => {
    const c = text.charAt(i);
    return c < "\x80" ? c.toLowerCase() : c.normalize("NFD").charAt(0).toLowerCase().charAt(0);
  }).join("");

const isWord = (c: string | undefined) => c !== undefined && /[\p{L}\p{N}]/u.test(c);
const isDigit = (c: string | undefined) => c !== undefined && c >= "0" && c <= "9";

/** Beginnings of words: after a separator, or where letters and digits meet. */
function startsAt(text: string, i: number): boolean {
  if (!isWord(text[i])) return false;
  return i === 0 || !isWord(text[i - 1]) || isDigit(text[i]) !== isDigit(text[i - 1]);
}

/** Longer than this, it's a sentence and not an abbreviation. */
const MAX_ABBREVIATION = 16;

interface Hit {
  score: number;
  at: number[];
}

const span = (from: number, length: number) => Array.from({ length }, (_, i) => from + i);

/** Both already folded. */
function findTerm(term: string, text: string): Hit | null {
  let best = -1;
  for (let i = text.indexOf(term); i >= 0; i = text.indexOf(term, i + 1)) {
    if (best < 0) best = i;
    if (startsAt(text, i)) {
      best = i;
      break;
    }
  }
  if (best >= 0) {
    const place = best === 0 ? 400 : startsAt(text, best) ? 300 : 200;
    const whole = !isWord(text[best + term.length]) ? 20 : 0;
    return { score: place + whole - Math.min(text.length, 100) / 10, at: span(best, term.length) };
  }
  if (term.length < 2 || term.length > MAX_ABBREVIATION) return null;
  let have = 0;
  for (const c of text) if (c === term[have]) have++;
  if (have < term.length) return null;
  // Letters in order, each beside the last one or at the beginning of a word.
  const dead = new Set<number>();
  const walk = (ti: number, from: number): number[] | null => {
    if (ti === term.length) return [];
    const key = ti * 4096 + from;
    if (dead.has(key)) return null;
    for (let i = from; i < text.length; i++) {
      if (text[i] !== term[ti] || !((ti > 0 && i === from) || startsAt(text, i))) continue;
      const rest = walk(ti + 1, i + 1);
      if (rest) return [i, ...rest];
    }
    dead.add(key);
    return null;
  };
  const at = walk(0, 0);
  if (!at) return null;
  const jumps = at.filter((p, i) => i > 0 && p !== (at[i - 1] ?? 0) + 1).length;
  return { score: Math.max(20, 120 - jumps * 10 - (at[0] ?? 0) / 10), at };
}

/** One letter wrong, missing, extra or swapped. */
export function nearly(a: string, b: string): boolean {
  if (Math.abs(a.length - b.length) > 1) return false;
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  const [x, y] = [a.slice(i), b.slice(i)];
  return (
    x.slice(1) === y.slice(1) ||
    x === y.slice(1) ||
    x.slice(1) === y ||
    (x[0] === y[1] && x[1] === y[0] && x.slice(2) === y.slice(2))
  );
}

function findTypo(term: string, text: string): Hit | null {
  if (term.length < 4) return null;
  for (const m of text.matchAll(/[\p{L}\p{N}]+/gu)) {
    // The word may go on: what was typed can be the beginning of a longer one.
    for (const n of [term.length, term.length + 1, term.length - 1]) {
      const head = m[0].slice(0, n);
      if (head.length === n && head[0] === term[0] && nearly(term, head))
        return { score: 10, at: span(m.index, n) };
    }
  }
  return null;
}

const wordsOf = (query: string) => fold(query).split(/\s+/).filter(Boolean);

function scoreOf(terms: string[], fields: string[], find: typeof findTerm): number {
  let total = 0;
  for (const term of terms) {
    let best = 0;
    // The first field is the name. What matches there counts for more.
    fields.forEach((f, i) => {
      best = Math.max(best, (find(term, f)?.score ?? 0) * (i === 0 ? 1.5 : 1));
    });
    if (!best) return 0;
    total += best;
  }
  return total / terms.length;
}

export interface Ranked<T> {
  item: T;
  score: number;
}

/** The items that match, best first. Without a query, all of them in the order they came. */
export function rank<T>(
  items: readonly T[],
  query: string,
  /** What to look in, the name first. */
  fieldsOf: (item: T) => ReadonlyArray<string | null | undefined>,
): Ranked<T>[] {
  const terms = wordsOf(query);
  if (!terms.length) return items.map((item) => ({ item, score: 0 }));
  const folded = items.map((item) => fieldsOf(item).map((f) => fold(f ?? "")));
  const run = (find: typeof findTerm) =>
    items
      .map((item, i) => ({ item, score: scoreOf(terms, folded[i] ?? [], find) }))
      .filter((r) => r.score > 0)
      .sort((a, b) => b.score - a.score);
  const strict = run(findTerm);
  if (strict.length) return strict;
  return run((term, text) => findTerm(term, text) ?? findTypo(term, text));
}

export function search<T>(
  items: readonly T[],
  query: string,
  fieldsOf: (item: T) => ReadonlyArray<string | null | undefined>,
): T[] {
  return rank(items, query, fieldsOf).map((r) => r.item);
}

/**
 * Why something is in the results when what is on screen doesn't show it: for each word that is
 * in none of the `shown` texts, the hidden one it was found in.
 */
export function because(
  query: string,
  shown: readonly string[],
  hidden: readonly string[],
): string[] {
  const why = new Set<string>();
  for (const term of wordsOf(query))
    for (const find of [findTerm, findTypo]) {
      const has = (text: string) => find(term, fold(text)) !== null;
      if (shown.some(has)) break;
      const found = hidden.find(has);
      if (found === undefined) continue;
      why.add(found);
      break;
    }
  return [...why];
}

/** `text` cut into pieces, those that match the query marked. */
export function pieces(text: string, query: string): Array<{ text: string; hit: boolean }> {
  const folded = fold(text);
  const on = new Set<number>();
  for (const term of wordsOf(query)) {
    const hit = findTerm(term, folded) ?? findTypo(term, folded);
    for (const i of hit?.at ?? []) on.add(i);
  }
  const out: Array<{ text: string; hit: boolean }> = [];
  for (let i = 0; i < text.length; i++) {
    const last = out[out.length - 1];
    const hit = on.has(i);
    if (last && last.hit === hit) last.text += text[i];
    else out.push({ text: text.charAt(i), hit });
  }
  return out;
}
