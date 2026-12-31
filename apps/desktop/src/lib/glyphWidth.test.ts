import xterm from "@xterm/xterm/lib/xterm.mjs?raw";
import { afterEach, expect, it, vi } from "vitest";
import { measureOnCanvas } from "./glyphWidth";

afterEach(() => vi.restoreAllMocks());

/** What xterm.js 6 has inside when it draws without the graphics chip. */
class WidthCache {
  _font = "Mono";
  _fontSize = 14;
  _weight = "400";
  _weightBold = "700";
  laidOut = 0;
  _measure(_c: string, _variant: number) {
    this.laidOut++;
    return 9;
  }
}
const terminal = (cache: unknown) =>
  ({ _core: { _renderService: { _renderer: { value: { _widthCache: cache } } } } }) as never;

function canvas(width: number) {
  const context = { font: "", fontKerning: "", measureText: vi.fn(() => ({ width })) };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context as never);
  return context;
}

it("measures a character without laying the page out, in every weight and slant", () => {
  const context = canvas(8.4);
  const cache = new WidthCache();
  measureOnCanvas(terminal(cache));
  expect(cache._measure("a", 0)).toBe(8.4);
  expect(context.font).toBe("normal 400 14px Mono");
  cache._measure("a", 3);
  expect(context.font).toBe("italic 700 14px Mono");
  expect(cache.laidOut).toBe(0);
});

it("leaves xterm.js alone when it looks different, or the canvas gives no width", () => {
  canvas(0);
  const cache = new WidthCache();
  measureOnCanvas(terminal(cache));
  expect(cache._measure("a", 0)).toBe(9);
  expect(() => measureOnCanvas(terminal(undefined))).not.toThrow();
  expect(() => measureOnCanvas({} as never)).not.toThrow();
});

it("finds its place in the xterm.js that is installed", () => {
  // jsdom can't draw a terminal, so this looks for the names.
  for (const name of [
    "_core",
    "_renderService",
    "_renderer",
    "_widthCache=new",
    "_fontSize",
    "_weightBold",
  ])
    expect(xterm, `xterm.js changed: look at glyphWidth.ts (${name})`).toContain(name);
  expect(xterm).toMatch(/_measure\(\w+,\w+\)\{/);
});
