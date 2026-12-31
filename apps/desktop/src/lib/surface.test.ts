import type { WebglAddon } from "@xterm/addon-webgl";
import chip from "@xterm/addon-webgl/lib/addon-webgl.mjs?raw";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import css from "../styles/app.css?raw";
import { keepSurface } from "./surface";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.runAllTimers();
  vi.useRealTimers();
});

/** The renderer of the addon, as far as it matters here. */
function renderer(width: number, height: number, dpr = 2) {
  const canvas = document.createElement("canvas");
  document.body.replaceChildren(canvas);
  const made: string[] = [];
  const size = { width, height };
  for (const side of ["width", "height"] as const)
    Object.defineProperty(canvas, side, {
      configurable: true,
      get: () => size[side],
      set: (v: number) => {
        size[side] = v;
        made.push(`${side} ${v}`);
      },
    });
  const seen = vi.fn();
  const gl = { canvas, viewport: seen };
  const r = {
    _canvas: canvas,
    _gl: gl,
    _devicePixelRatio: dpr,
    renderRows: vi.fn(),
    handleResize(w: number, h: number) {
      canvas.width = w;
      canvas.height = h;
      canvas.style.width = `${Math.round(w / dpr)}px`;
      canvas.style.height = `${Math.round(h / dpr)}px`;
      gl.viewport(0, 0, gl.canvas.width, gl.canvas.height);
    },
  };
  return { r, canvas, made, seen, size, addon: { _renderer: r } as unknown as WebglAddon };
}

it("keeps the surface when a terminal gets smaller, and draws into its upper left corner", () => {
  const { r, canvas, made, seen, size, addon } = renderer(1000, 600);
  keepSurface(addon);
  r.handleResize(500, 400);
  expect(made, "no new surface").toEqual([]);
  expect(size).toEqual({ width: 1000, height: 600 });
  expect([canvas.width, canvas.height], "xterm.js counts with the new size").toEqual([500, 400]);
  // WebGL counts from the bottom.
  expect(seen).toHaveBeenLastCalledWith(0, 200, 500, 400);
  // Not squeezed: as large on the page as it really is. The page cuts off the rest.
  expect([canvas.style.width, canvas.style.height]).toEqual(["500px", "300px"]);
});

it("uses it again when the terminal grows back, and makes a larger one only when it must", () => {
  const { r, canvas, made, seen, addon } = renderer(1000, 600);
  keepSurface(addon);
  r.handleResize(500, 600);
  r.handleResize(1000, 600);
  expect(made).toEqual([]);
  expect(seen).toHaveBeenLastCalledWith(0, 0, 1000, 600);
  r.handleResize(1200, 600);
  expect(made).toEqual(["width 1200"]);
  expect([canvas.style.width, canvas.style.height]).toEqual(["600px", "300px"]);
  expect(seen).toHaveBeenLastCalledWith(0, 0, 1200, 600);
});

it("shows one pixel as one pixel where the screen is scaled by a fraction", () => {
  const { r, canvas, addon } = renderer(2010, 1000, 1.25);
  keepSurface(addon);
  r.handleResize(1002, 1000);
  // From the rounded 802 px it would be 1608.78 px: 2011 pixels for 2010, and blurred letters.
  expect(canvas.style.width).toBe("1608px");
});

it("gives a much too large surface back once the terminal has rested, and draws at once", () => {
  const { r, made, seen, size, addon } = renderer(1000, 600);
  keepSurface(addon);
  r.handleResize(800, 600);
  vi.runAllTimers();
  expect(made, "a little too large is kept").toEqual([]);
  r.handleResize(500, 600);
  vi.advanceTimersByTime(1000);
  r.handleResize(400, 300);
  vi.advanceTimersByTime(1500);
  expect(made, "not while it is still changing").toEqual([]);
  vi.runAllTimers();
  expect(size).toEqual({ width: 400, height: 300 });
  expect(seen).toHaveBeenLastCalledWith(0, 0, 400, 300);
  // A new surface is empty. Drawn a frame later, the terminal would flash.
  expect(r.renderRows).toHaveBeenCalledTimes(1);
});

it("does nothing more once the terminal is closed", () => {
  const { r, canvas, made, addon } = renderer(1000, 600);
  keepSurface(addon);
  r.handleResize(100, 100);
  canvas.remove();
  vi.runAllTimers();
  expect(made).toEqual([]);
});

it("is cut off by the page where it is larger than the terminal", () => {
  expect(css).toMatch(/\.xterm \.xterm-screen \{[^}]*overflow: clip;/);
});

it("leaves a renderer alone that looks different, or is told its pixels by the browser", () => {
  expect(() => keepSurface({} as WebglAddon)).not.toThrow();
  const { r, made, addon } = renderer(1000, 600);
  vi.stubGlobal(
    "ResizeObserverEntry",
    class {
      get devicePixelContentBoxSize() {
        return [];
      }
    },
  );
  keepSurface(addon);
  vi.unstubAllGlobals();
  r.handleResize(500, 400);
  expect(made).toEqual(["width 500", "height 400"]);
});

it("finds the names it needs in the xterm.js we ship", () => {
  for (const name of "_renderer _canvas _gl _devicePixelRatio handleResize renderRows".split(" "))
    expect(chip).toMatch(new RegExp(`\\b${name}\\b`));
});
