import type { WebglAddon } from "@xterm/addon-webgl";

type Glyphs = { _atlas?: unknown; setAtlas(atlas: unknown): void };
type Renderer = {
  _glyphRenderer?: { value?: Glyphs };
  handleResize?(cols: number, rows: number): void;
};

/**
 * At every new size xterm.js sends all letters it has drawn to the chip again, though they are the
 * same: 4 to 7 ms. Now only when they are others, as after a change of font.
 */
export function keepAtlas(webgl: WebglAddon) {
  const renderer = (webgl as unknown as { _renderer?: Renderer })._renderer;
  if (!renderer) return;
  keepIn(renderer._glyphRenderer?.value);
  const resize = renderer.handleResize?.bind(renderer);
  if (!resize) return;
  // A chip that was lost and came back has a new one.
  renderer.handleResize = (cols, rows) => {
    keepIn(renderer._glyphRenderer?.value);
    resize(cols, rows);
  };
}

const kept = new WeakSet<Glyphs>();

function keepIn(glyphs?: Glyphs) {
  if (!glyphs?.setAtlas || kept.has(glyphs)) return;
  kept.add(glyphs);
  const send = glyphs.setAtlas.bind(glyphs);
  glyphs.setAtlas = (atlas) => {
    if (glyphs._atlas !== atlas) send(atlas);
  };
}
