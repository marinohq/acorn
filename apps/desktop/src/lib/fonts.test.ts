import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  addFontFile,
  customFamilies,
  ensureFont,
  type FontFile,
  type FontStore,
  familiesOf,
  importLegacyFont,
  MAX_FONT_BYTES,
  readFontName,
  removeFamily,
  stackFor,
  useFontStore,
} from "./fonts";
import { sanitizeSettings } from "./settings";

const TTF = new Uint8Array([0, 1, 0, 0, 1, 2, 3, 4]);
const file = (name: string, bytes: Uint8Array = TTF) => new File([bytes as BlobPart], name);

class MemoryStore implements FontStore {
  files = new Map<string, { info: FontFile; bytes: ArrayBuffer }>();
  reads = 0;
  async list() {
    return [...this.files.values()].map((f) => f.info);
  }
  async bytes(id: string) {
    this.reads += 1;
    return this.files.get(id)?.bytes;
  }
  async put(info: FontFile, bytes: ArrayBuffer) {
    this.files.set(info.id, { info, bytes });
  }
  async remove(id: string) {
    this.files.delete(id);
  }
}

class FakeFace {
  status = "unloaded";
  constructor(
    public family: string,
    public source: ArrayBuffer,
    public descriptors: FontFaceDescriptors,
  ) {}
  async load() {
    this.status = "loaded";
    return this;
  }
}

let store: MemoryStore;
let faces: Set<FakeFace>;
beforeEach(() => {
  store = new MemoryStore();
  useFontStore(store);
  faces = new Set();
  vi.stubGlobal("FontFace", FakeFace);
  Object.defineProperty(document, "fonts", {
    configurable: true,
    value: Object.assign(faces, { check: () => true, load: async () => [] }),
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, "fonts");
});

describe("reading a font's name", () => {
  it.each([
    ["JetBrainsMonoNerdFont-Bold.ttf", "JetBrainsMonoNerdFont", "700", "normal"],
    ["MonaspaceNeon-SemiBoldItalic.otf", "MonaspaceNeon", "600", "italic"],
    ["Iosevka-ExtraLight.woff2", "Iosevka", "200", "normal"],
    ["Berkeley Mono.woff", "Berkeley Mono", "400", "normal"],
    ["Hack-Italic.ttf", "Hack", "400", "italic"],
    ["CascadiaCode[wght].ttf", "CascadiaCode", "100 900", "normal"],
    ["Recursive-VariableFont_wght.ttf", "Recursive", "100 900", "normal"],
    ["Fira-Code.ttf", "Fira-Code", "400", "normal"],
    ['Ev"il; } body {.ttf', "Evil  body", "400", "normal"],
  ])("%s", (name, family, weight, style) => {
    expect(readFontName(name)).toEqual({ family, weight, style });
  });
});

describe("the user's own fonts", () => {
  it("keeps the styles of one family together", async () => {
    await addFontFile(file("Mona-Regular.ttf"));
    await addFontFile(file("Mona-Bold.ttf"));
    await addFontFile(file("Mona-Bold.ttf"));
    expect(await customFamilies()).toEqual([{ family: "Mona", files: 2, bytes: 16 }]);
    await removeFamily("Mona");
    expect(await customFamilies()).toEqual([]);
  });

  it("refuses what isn't a font, or is far too large", async () => {
    await expect(
      addFontFile(file("notes.ttf", new TextEncoder().encode("hello!!!"))),
    ).rejects.toThrow("isn't a font");
    const huge = Object.defineProperty(file("Big.ttf"), "size", { value: MAX_FONT_BYTES + 1 });
    await expect(addFontFile(huge)).rejects.toThrow("too large");
    expect(await customFamilies()).toEqual([]);
  });

  it("does not keep a file the browser can't read", async () => {
    vi.spyOn(FakeFace.prototype, "load").mockRejectedValueOnce(new Error("bad table"));
    await expect(addFontFile(file("Broken.ttf"))).rejects.toThrow("can't be read");
    expect(await customFamilies()).toEqual([]);
    expect(faces.size).toBe(0);
  });

  it("reads files from the disk only for the font in use, and only once", async () => {
    for (const n of ["A-Regular.ttf", "A-Bold.ttf", "B-Regular.ttf"]) await addFontFile(file(n));
    // As after a restart.
    faces.clear();
    useFontStore(store);
    await ensureFont("ui-monospace, monospace");
    expect(store.reads).toBe(0);
    expect(await ensureFont('"A", monospace')).toBe(true);
    expect(store.reads).toBe(2);
    expect([...faces].map((f) => f.family)).toEqual(["A", "A"]);
    expect(await ensureFont('"A", monospace')).toBe(false);
    expect(store.reads).toBe(2);
  });

  it("tells everyone who waited for a font at the same time that it was loaded", async () => {
    await addFontFile(file("A-Regular.ttf"));
    faces.clear();
    useFontStore(store);
    // The app asks at its start, a terminal a moment later. A terminal that hears "it was there
    // already" keeps the width of the letters it was made with.
    const app = ensureFont('"A", monospace');
    const terminal = ensureFont('"A", monospace');
    expect(await Promise.all([app, terminal])).toEqual([true, true]);
    expect(store.reads).toBe(1);
  });

  it("says when a bundled web font had to be fetched first", async () => {
    let ready = false;
    Object.assign(document.fonts, {
      check: () => ready,
      load: async () => {
        ready = true;
        return [];
      },
    });
    expect(await ensureFont('"JetBrains Mono", monospace')).toBe(true);
    expect(await ensureFont('"JetBrains Mono", monospace')).toBe(false);
  });

  it("doesn't take a font for known that could not be loaded the first time", async () => {
    let works = false;
    Object.assign(document.fonts, {
      check: (font: string) => !font.startsWith("bold"),
      load: async () => {
        if (!works) throw new Error("no");
        return [];
      },
    });
    expect(await ensureFont('"C", monospace')).toBe(false);
    works = true;
    expect(await ensureFont('"C", monospace')).toBe(true);
  });

  it("asks for the signs of prompts too, which are in a file of their own", async () => {
    const asked: string[] = [];
    Object.assign(document.fonts, {
      check: () => false,
      load: async (_font: string, text = "") => {
        asked.push(text);
        return [];
      },
    });
    await ensureFont('"JetBrains Mono", monospace');
    for (const text of asked) expect(text).toMatch(/[a-z].*❯.*─/);
    expect(asked.length).toBeGreaterThan(0);
  });

  it("moves a font out of the old settings", async () => {
    const url = `data:font/ttf;base64,${btoa(String.fromCharCode(...TTF))}`;
    expect(await importLegacyFont("Old Font", url)).toBe(true);
    expect(await customFamilies()).toEqual([{ family: "Old Font", files: 1, bytes: 8 }]);
    expect(await importLegacyFont("Nope", "https://example.com/a.ttf")).toBe(false);
  });
});

describe("font lists", () => {
  it("puts the choice first and always ends in something installed", () => {
    expect(stackFor("Mona Sans", "mono")).toMatch(/^"Mona Sans", .*monospace$/);
    expect(stackFor("Mona Sans", "ui")).toMatch(/^"Mona Sans", .*sans-serif$/);
    expect(familiesOf(stackFor("Mona Sans", "mono"))[0]).toBe("Mona Sans");
    expect(familiesOf("'A B', C,  \"D\"")).toEqual(["A B", "C", "D"]);
  });
  it("drops an interface font that could end a CSS value", () => {
    expect(sanitizeSettings({ uiFontFamily: "x; } body { display: none" }).uiFontFamily).toBe("");
    expect(sanitizeSettings({ uiFontFamily: '"Inter", sans-serif' }).uiFontFamily).toBe(
      '"Inter", sans-serif',
    );
  });
});

it("doesn't take a bold font for new because WebKit forgot that it is loaded", async () => {
  let missing = "";
  const load = vi.fn(async () => []);
  Object.defineProperty(document, "fonts", {
    configurable: true,
    value: { check: (font: string) => !missing || !font.startsWith(missing), load },
  });
  const stack = '"Forgotten Mono", monospace';
  expect(await ensureFont(stack), "all there").toBe(false);
  missing = "bold";
  expect(await ensureFont(stack)).toBe(false);
  expect(load, "loaded again all the same").toHaveBeenCalledTimes(1);
  missing = "14px";
  expect(await ensureFont(stack), "characters were measured without it").toBe(true);
  missing = "bold";
  expect(await ensureFont('"Never Seen Mono", monospace')).toBe(true);
});
