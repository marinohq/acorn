/**
 * The user's own font files, and waiting for fonts.
 *
 * Files live in IndexedDB: localStorage holds about 5 MB for everything, less than one Nerd
 * Font. Only the family in use is read into memory.
 *
 * The terminal draws on a canvas. A canvas doesn't wait for a font and isn't redrawn when one
 * arrives, so whoever sets a terminal's font asks `ensureFont` first.
 */
import { safeFontFamily } from "./look";

/** Large enough for a Nerd Font with Chinese, Japanese and Korean. */
export const MAX_FONT_BYTES = 24 * 1024 * 1024;
export const FONT_TYPES = ".woff2,.woff,.ttf,.otf";

export interface FontFile {
  id: string;
  family: string;
  /** A CSS weight, or a range for a variable font. */
  weight: string;
  style: "normal" | "italic";
  size: number;
}

export interface FontStore {
  list(): Promise<FontFile[]>;
  bytes(id: string): Promise<ArrayBuffer | undefined>;
  put(info: FontFile, bytes: ArrayBuffer): Promise<void>;
  remove(id: string): Promise<void>;
}

const FALLBACK = {
  mono: '"JetBrains Mono", "Symbols Nerd Font Mono", ui-monospace, monospace',
  ui: '"IBM Plex Sans", "Acorn Symbols", system-ui, sans-serif',
};
export const stackFor = (family: string, kind: keyof typeof FALLBACK) =>
  `"${family}", ${FALLBACK[kind]}`;

export const familiesOf = (stack: string): string[] =>
  stack
    .split(",")
    .map((f) => f.trim().replace(/^["']|["']$/g, ""))
    .filter(Boolean);

const WEIGHTS: Record<string, string> = {
  thin: "100",
  extralight: "200",
  ultralight: "200",
  light: "300",
  regular: "400",
  normal: "400",
  book: "400",
  text: "400",
  retina: "450",
  medium: "500",
  semibold: "600",
  demibold: "600",
  bold: "700",
  extrabold: "800",
  ultrabold: "800",
  black: "900",
  heavy: "900",
};

/** Family and style from a file name like `Hack-BoldItalic.ttf`, the way font files are named. */
export function readFontName(filename: string): Pick<FontFile, "family" | "weight" | "style"> {
  let base = filename.replace(/\.[a-z0-9]+$/i, "");
  let weight = "400";
  let style: FontFile["style"] = "normal";
  const variable = /\[[^\]]*wght[^\]]*\]|[-_]?VariableFont[\w,]*$/i;
  if (variable.test(base)) {
    weight = "100 900";
    base = base.replace(variable, "");
  }
  const m = /^(.+)[-_ ]([a-z]+)$/i.exec(base);
  const ending = m?.[2]?.toLowerCase() ?? "";
  const thick = ending.replace(/(italic|oblique)$/, "");
  if (m?.[1] && (thick in WEIGHTS || (thick === "" && ending !== ""))) {
    base = m[1];
    if (thick !== ending) style = "italic";
    if (weight === "400") weight = WEIGHTS[thick] ?? "400";
  }
  const family = base
    .replace(/[^\p{L}\p{N} _-]/gu, "")
    .trim()
    .slice(0, 80);
  return { family: family || "My font", weight, style };
}

/** TrueType, OpenType, a collection, WOFF or WOFF2, by the first four bytes. */
function isFont(bytes: ArrayBuffer): boolean {
  if (bytes.byteLength < 4) return false;
  const tag = new DataView(bytes).getUint32(0);
  return [0x00010000, 0x4f54544f, 0x74727565, 0x774f4646, 0x774f4632].includes(tag);
}

// ---------- storage ----------

const promised = <T>(r: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });

/** Descriptions and bytes apart, so listing the fonts doesn't read them. */
function indexedDbStore(): FontStore {
  let db: Promise<IDBDatabase> | undefined;
  const open = () => {
    db ??= new Promise<IDBDatabase>((resolve, reject) => {
      const r = indexedDB.open("acorn-fonts", 1);
      r.onupgradeneeded = () => {
        r.result.createObjectStore("files", { keyPath: "id" });
        r.result.createObjectStore("bytes");
      };
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => reject(r.error);
    });
    return db;
  };
  const write = async (work: (t: IDBTransaction) => void) => {
    const t = (await open()).transaction(["files", "bytes"], "readwrite");
    work(t);
    await new Promise<void>((resolve, reject) => {
      t.oncomplete = () => resolve();
      t.onabort = () => reject(t.error);
    });
  };
  const read = async (name: string) => (await open()).transaction(name).objectStore(name);
  return {
    list: async () => promised<FontFile[]>((await read("files")).getAll()),
    bytes: async (id) => promised<ArrayBuffer | undefined>((await read("bytes")).get(id)),
    put: (info, bytes) =>
      write((t) => {
        t.objectStore("files").put(info);
        t.objectStore("bytes").put(bytes, info.id);
      }),
    remove: (id) =>
      write((t) => {
        t.objectStore("files").delete(id);
        t.objectStore("bytes").delete(id);
      }),
  };
}

const NO_STORE: FontStore = {
  list: async () => [],
  bytes: async () => undefined,
  put: async () => {
    throw new Error("Fonts can't be stored here.");
  },
  remove: async () => {},
};

let store: FontStore = typeof indexedDB === "undefined" ? NO_STORE : indexedDbStore();
/** Files that are registered with the page, by id. */
const loaded = new Map<string, FontFace>();

/** For tests. Forgets what was loaded, like a restart. */
export function useFontStore(next: FontStore) {
  store = next;
  loaded.clear();
  asking.clear();
  drawn.clear();
}

// ---------- the user's files ----------

export interface CustomFamily {
  family: string;
  files: number;
  bytes: number;
}

export async function customFamilies(): Promise<CustomFamily[]> {
  const by = new Map<string, CustomFamily>();
  for (const f of await store.list().catch(() => [])) {
    const entry = by.get(f.family) ?? { family: f.family, files: 0, bytes: 0 };
    entry.files += 1;
    entry.bytes += f.size;
    by.set(f.family, entry);
  }
  return [...by.values()].sort((a, b) => a.family.localeCompare(b.family));
}

async function register(info: FontFile, bytes: ArrayBuffer) {
  if (typeof FontFace === "undefined" || !document.fonts) return;
  const face = new FontFace(info.family, bytes, { weight: info.weight, style: info.style });
  await face.load();
  const old = loaded.get(info.id);
  if (old) document.fonts.delete(old);
  document.fonts.add(face);
  loaded.set(info.id, face);
}

async function keep(name: Pick<FontFile, "family" | "weight" | "style">, bytes: ArrayBuffer) {
  if (!isFont(bytes)) throw new Error("That file isn't a font. Use TTF, OTF, WOFF or WOFF2.");
  const info: FontFile = {
    ...name,
    id: `${name.family}|${name.weight}|${name.style}`,
    size: bytes.byteLength,
  };
  // FontFace may take the buffer over, so it gets a copy.
  await register(info, bytes.slice(0)).catch(() => {
    throw new Error("That font can't be read. It may be damaged.");
  });
  await store.put(info, bytes);
  return info;
}

/** Keep a font file and make it usable at once. Returns what it is. */
export async function addFontFile(file: File): Promise<FontFile> {
  if (file.size > MAX_FONT_BYTES)
    throw new Error(`${file.name} is too large. The limit is ${MAX_FONT_BYTES / 1024 / 1024} MB.`);
  return keep(readFontName(file.name), await readBytes(file));
}

const readBytes = (file: File) =>
  new Promise<ArrayBuffer>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(r.result as ArrayBuffer);
    r.onerror = () => reject(r.error ?? new Error(`${file.name} can't be read.`));
    r.readAsArrayBuffer(file);
  });

export async function removeFamily(family: string): Promise<void> {
  for (const f of await store.list()) {
    if (f.family !== family) continue;
    await store.remove(f.id);
    const face = loaded.get(f.id);
    if (face) document.fonts?.delete(face);
    loaded.delete(f.id);
  }
}

/** Fonts used to be kept inside the settings, where larger ones were lost at the next start. */
export async function importLegacyFont(name: string, dataUrl: string): Promise<boolean> {
  const m = /^data:[^,]*;base64,(.+)$/s.exec(dataUrl);
  if (!m?.[1]) return false;
  try {
    const bytes = Uint8Array.from(atob(m[1]), (c) => c.charCodeAt(0));
    // The settings name this exact family, whatever the file was called.
    const family = safeFontFamily(name, "My font");
    await keep({ family, weight: "400", style: "normal" }, bytes.buffer);
    return true;
  } catch {
    return false;
  }
}

// ---------- waiting ----------

/** Bold and italic, too: a terminal needs them from the first line with colours. */
const VARIANTS = ["", "bold ", "italic "];
/** A letter, and signs that the included font keeps in a file of its own. */
const SAMPLE = "a❯─";

/**
 * Make every font of a list usable. True when something had to be loaded, so that text already
 * measured or drawn with it is wrong and has to be done again.
 */
export function ensureFont(stack: string): Promise<boolean> {
  // Whoever asks while it loads has measured without it, too, and gets the same answer.
  const same = asking.get(stack);
  if (same) return same;
  const answer = load(stack).finally(() => {
    if (asking.get(stack) === answer) asking.delete(stack);
  });
  asking.set(stack, answer);
  return answer;
}

const asking = new Map<string, Promise<boolean>>();
/**
 * What could be drawn before. WebKit forgets now and then that the bold font is loaded. Taken for a
 * new font, it made xterm.js draw all letters again in the middle of a split.
 */
const drawn = new Set<string>();

async function load(stack: string): Promise<boolean> {
  if (typeof document === "undefined" || !document.fonts) return false;
  let fresh = false;
  const wanted = new Set(familiesOf(stack));
  for (const f of await store.list().catch(() => [])) {
    if (!wanted.has(f.family) || loaded.has(f.id)) continue;
    const bytes = await store.bytes(f.id).catch(() => undefined);
    if (!bytes) continue;
    await register(f, bytes).then(
      () => {
        fresh = true;
      },
      () => {},
    );
  }
  for (const v of VARIANTS) {
    const font = `${v}14px ${stack}`;
    try {
      if (document.fonts.check(font, SAMPLE)) {
        drawn.add(font);
        continue;
      }
      await document.fonts.load(font, SAMPLE);
      const known = drawn.has(font);
      drawn.add(font);
      // Characters are measured with the plain one, so that one always counts.
      if (!known || v === "") fresh = true;
    } catch {
      // Not a valid list, while it is being typed.
    }
  }
  return fresh;
}
