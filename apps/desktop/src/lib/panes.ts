/**
 * How the terminal area is divided. A panel shows one session; a split holds two parts,
 * each a panel or another split. Everything here is plain data, so moving panels around
 * never touches the terminals in them.
 */
interface Split<T> {
  dir: "row" | "column";
  /** Share of the first part, 0 to 1. */
  ratio: number;
  a: Panes<T>;
  b: Panes<T>;
}
export type Panes<T> = T | Split<T>;
export type PaneTree = Panes<string>;
export type SplitDir = "row" | "column";
export type Arrangement = "columns" | "rows" | "grid" | "main";

export const MAX_PANES = 8;
const clampRatio = (r: number) => Math.min(0.85, Math.max(0.15, r));

const isSplit = <T extends string | number>(t: Panes<T>): t is Split<T> => typeof t === "object";

/** Every session on screen, left to right and top to bottom. */
export function paneIds<T extends string | number>(tree: Panes<T> | null): T[] {
  if (tree === null) return [];
  return isSplit(tree) ? [...paneIds(tree.a), ...paneIds(tree.b)] : [tree];
}

/** Replace panels by `f`; null takes one away and gives its room to its neighbour. */
export function mapPanes<T extends string | number, U extends string | number>(
  tree: Panes<T> | null,
  f: (id: T) => Panes<U> | null,
): Panes<U> | null {
  if (tree === null) return null;
  if (!isSplit(tree)) return f(tree);
  const a = mapPanes(tree.a, f);
  const b = mapPanes(tree.b, f);
  if (a === null || b === null) return a ?? b;
  return { dir: tree.dir, ratio: tree.ratio, a, b };
}

/** Put `id` beside `at`. If `at` is gone by now, beside the last panel. */
export function splitPane(
  tree: PaneTree | null,
  at: string | null,
  dir: SplitDir,
  id: string,
): PaneTree {
  const ids = paneIds(tree);
  if (tree === null) return id;
  if (ids.includes(id)) return tree;
  const beside = at !== null && ids.includes(at) ? at : (ids.at(-1) as string);
  if (ids.length >= MAX_PANES) return showIn(tree, beside, id);
  const next = mapPanes<string, string>(tree, (x) =>
    x === beside ? { dir, ratio: 0.5, a: x, b: id } : x,
  );
  return next ?? id;
}

/** Show `id` in the panel of `at`, unless it is already on screen. */
export function showIn(tree: PaneTree | null, at: string | null, id: string): PaneTree {
  const ids = paneIds(tree);
  if (tree === null) return id;
  if (ids.includes(id)) return tree;
  const slot = at !== null && ids.includes(at) ? at : ids.at(-1);
  return mapPanes<string, string>(tree, (x) => (x === slot ? id : x)) ?? id;
}

export const dropPane = (tree: PaneTree | null, id: string): PaneTree | null =>
  mapPanes<string, string>(tree, (x) => (x === id ? null : x));

export const swapPanes = (tree: PaneTree | null, one: string, other: string): PaneTree | null =>
  mapPanes<string, string>(tree, (x) => (x === one ? other : x === other ? one : x));

/** The panel before or after `id`, going round at the ends. */
export function stepPane(tree: PaneTree | null, id: string | null, step: 1 | -1): string | null {
  const ids = paneIds(tree);
  if (ids.length === 0) return null;
  const at = id === null ? 0 : Math.max(0, ids.indexOf(id));
  return ids[(at + step + ids.length) % ids.length] ?? null;
}

/** `path` names a split by the turns that lead to it: "ab" is the second part of the first. */
export function setRatio(tree: PaneTree | null, path: string, ratio: number): PaneTree | null {
  if (tree === null || !isSplit(tree)) return tree;
  if (path === "") return { ...tree, ratio: clampRatio(ratio) };
  const side = path[0] === "a" ? "a" : "b";
  return { ...tree, [side]: setRatio(tree[side], path.slice(1), ratio) as PaneTree };
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}
export interface Seam {
  path: string;
  dir: SplitDir;
  ratio: number;
  /** The area of the split this seam divides. */
  box: Box;
}

/** Where each panel and each draggable seam goes, as shares of the whole area. */
export function place(tree: PaneTree | null): { panes: Map<string, Box>; seams: Seam[] } {
  const panes = new Map<string, Box>();
  const seams: Seam[] = [];
  const walk = (t: PaneTree, box: Box, path: string) => {
    if (!isSplit(t)) {
      panes.set(t, box);
      return;
    }
    seams.push({ path, dir: t.dir, ratio: t.ratio, box });
    const { x, y, w, h } = box;
    const r = t.ratio;
    const row = t.dir === "row";
    walk(t.a, row ? { x, y, w: w * r, h } : { x, y, w, h: h * r }, `${path}a`);
    walk(
      t.b,
      row ? { x: x + w * r, y, w: w * (1 - r), h } : { x, y: y + h * r, w, h: h * (1 - r) },
      `${path}b`,
    );
  };
  if (tree !== null) walk(tree, { x: 0, y: 0, w: 1, h: 1 }, "");
  return { panes, seams };
}

/** Equal parts in one direction. */
function line(parts: PaneTree[], dir: SplitDir): PaneTree | null {
  const [first, ...rest] = parts;
  if (first === undefined) return null;
  const b = line(rest, dir);
  return b === null ? first : { dir, ratio: 1 / parts.length, a: first, b };
}

export function arrange(ids: string[], kind: Arrangement): PaneTree | null {
  if (kind === "columns") return line(ids, "row");
  if (kind === "rows") return line(ids, "column");
  if (kind === "main") {
    const [first, ...rest] = ids;
    const b = line(rest, "column");
    if (first === undefined || b === null) return first ?? null;
    return { dir: "row", ratio: 0.5, a: first, b };
  }
  const columns = Math.ceil(Math.sqrt(ids.length));
  const rows: PaneTree[] = [];
  for (let i = 0; i < ids.length; i += columns) {
    const row = line(ids.slice(i, i + columns), "row");
    if (row !== null) rows.push(row);
  }
  return line(rows, "column");
}

/** Read a saved arrangement whose panels are numbers below `count`. Repeats are dropped. */
export function panesFrom(v: unknown, count: number): Panes<number> | null {
  const seen = new Set<number>();
  const read = (x: unknown, depth: number): Panes<number> | null => {
    if (typeof x === "number") {
      if (!Number.isInteger(x) || x < 0 || x >= count || seen.has(x) || seen.size >= MAX_PANES)
        return null;
      seen.add(x);
      return x;
    }
    if (!x || typeof x !== "object" || depth > MAX_PANES) return null;
    const s = x as Partial<Split<number>>;
    const a = read(s.a, depth + 1);
    const b = read(s.b, depth + 1);
    if (a === null || b === null) return a ?? b;
    const ratio = typeof s.ratio === "number" && s.ratio > 0 && s.ratio < 1 ? s.ratio : 0.5;
    return { dir: s.dir === "column" ? "column" : "row", ratio, a, b };
  };
  return read(v, 0);
}
