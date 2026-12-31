import type { Terminal } from "@xterm/xterm";

/** The part of xterm.js that measures characters when it draws without the graphics chip. */
interface WidthCache {
  _font: string;
  _fontSize: number;
  _weight: string;
  _weightBold: string;
  _measure(c: string, variant: number): number;
}
interface Inside {
  _core?: { _renderService?: { _renderer?: { value?: { _widthCache?: WidthCache } } } };
}

const done = new WeakSet<WidthCache>();

/**
 * Measure characters on a canvas. xterm.js puts each new one into the page between two rows it is
 * writing, so the page is laid out again for every character: 80 ms for a new panel on a fast
 * laptop. Returns whether xterm.js looks the way this expects; if not, it goes on by itself.
 */
export function measureOnCanvas(term: Terminal): boolean {
  const cache = (term as unknown as Inside)._core?._renderService?._renderer?.value?._widthCache;
  if (typeof cache?._measure !== "function" || typeof cache._fontSize !== "number") return false;
  if (done.has(cache)) return true;
  done.add(cache);
  const slow = cache._measure;
  const on = document.createElement("canvas").getContext("2d");
  cache._measure = function (c, variant) {
    if (!on) return slow.call(this, c, variant);
    const weight = variant & 1 ? this._weightBold : this._weight;
    on.font = `${variant & 2 ? "italic" : "normal"} ${weight} ${this._fontSize}px ${this._font}`;
    on.fontKerning = "none";
    return on.measureText(c).width || slow.call(this, c, variant);
  };
  return true;
}
