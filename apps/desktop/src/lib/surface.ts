import type { WebglAddon } from "@xterm/addon-webgl";
import { inTurn } from "./turns";

type Renderer = {
  _canvas: HTMLCanvasElement;
  _gl: WebGL2RenderingContext;
  _devicePixelRatio: number;
  handleResize(cols: number, rows: number): void;
  renderRows(start: number, end: number): void;
};

/** A larger surface costs memory: 8 MB for a full HD window. So it goes when the terminal rests… */
const REST_MS = 2000;
/** …and is this many times too large. */
const TOO_LARGE = 1.5;

/**
 * Keep the surface a terminal draws on when the terminal gets smaller, as it does in a split. The
 * chip needs a frame or two for a new one, and the picture stops for them. The terminal gets the
 * upper left corner, and the page cuts off the rest (`.xterm-screen` in app.css).
 */
export function keepSurface(webgl: WebglAddon) {
  const renderer = (webgl as unknown as { _renderer?: Renderer })._renderer;
  const { _canvas: canvas, _gl: gl } = renderer ?? {};
  if (!renderer || !canvas || !gl?.viewport || !renderer.handleResize) return;
  // Where the browser tells the canvas its size in pixels, xterm.js sets it by that.
  if (
    typeof ResizeObserverEntry !== "undefined" &&
    "devicePixelContentBoxSize" in ResizeObserverEntry.prototype
  )
    return;

  /** What there really is, and what xterm.js was told. */
  const real = { width: canvas.width, height: canvas.height };
  const told = { ...real };
  let giveBack = false;
  for (const side of ["width", "height"] as const) {
    const own =
      Object.getOwnPropertyDescriptor(canvas, side) ??
      Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, side);
    Object.defineProperty(canvas, side, {
      configurable: true,
      get: () => told[side],
      set(v: number) {
        told[side] = v;
        if (giveBack ? v === real[side] : v <= real[side]) return;
        real[side] = v;
        own?.set?.call(canvas, v);
      },
    });
  }

  const viewport = gl.viewport.bind(gl);
  gl.viewport = (x, y, w, h) => viewport(x, y + real.height - told.height, w, h);

  const resize = renderer.handleResize.bind(renderer);
  let rest: ReturnType<typeof setTimeout> | undefined;
  renderer.handleResize = (cols, rows) => {
    resize(cols, rows);
    for (const side of ["width", "height"] as const) {
      // One pixel is one pixel. xterm.js rounds its own size, and that must not be multiplied.
      if (real[side] !== told[side])
        canvas.style[side] = `${real[side] / (renderer._devicePixelRatio || 1)}px`;
    }
    clearTimeout(rest);
    if (real.width * real.height <= told.width * told.height * TOO_LARGE) return;
    rest = setTimeout(
      () =>
        inTurn(() => {
          if (!canvas.isConnected) return;
          giveBack = true;
          try {
            renderer.handleResize(cols, rows);
          } finally {
            giveBack = false;
          }
          // The new one is empty, and would be seen like that for a frame.
          renderer.renderRows(0, rows - 1);
        }, "idle"),
      REST_MS,
    );
  };
}
