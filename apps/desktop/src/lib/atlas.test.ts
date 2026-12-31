import type { WebglAddon } from "@xterm/addon-webgl";
import chip from "@xterm/addon-webgl/lib/addon-webgl.mjs?raw";
import { expect, it } from "vitest";
import { keepAtlas } from "./atlas";

it("finds the names it needs in the xterm.js we ship", () => {
  for (const name of ["_renderer", "_glyphRenderer", "setAtlas", "_atlas"])
    expect(chip).toMatch(new RegExp(`\\b${name}\\b`));
});

it("sends the drawn letters to the chip again only when they are others", () => {
  const sent: unknown[] = [];
  const glyphs = {
    _atlas: undefined as unknown,
    setAtlas(atlas: unknown) {
      this._atlas = atlas;
      sent.push(atlas);
    },
  };
  keepAtlas({ _renderer: { _glyphRenderer: { value: glyphs } } } as unknown as WebglAddon);
  const [a, b] = [{}, {}];
  for (const atlas of [a, a, b, b, a]) glyphs.setAtlas(atlas);
  expect(sent).toEqual([a, b, a]);
  expect(() => keepAtlas({} as WebglAddon)).not.toThrow();
});

it("goes on after the chip was lost and came back, which makes a new drawer of letters", () => {
  const sent: unknown[] = [];
  const drawer = () => ({
    _atlas: undefined as unknown,
    setAtlas(atlas: unknown) {
      this._atlas = atlas;
      sent.push(atlas);
    },
  });
  const renderer = { _glyphRenderer: { value: drawer() }, handleResize() {} };
  keepAtlas({ _renderer: renderer } as unknown as WebglAddon);
  renderer._glyphRenderer.value = drawer();
  renderer.handleResize();
  renderer.handleResize();
  const a = {};
  renderer._glyphRenderer.value.setAtlas(a);
  renderer._glyphRenderer.value.setAtlas(a);
  expect(sent).toEqual([a]);
});
