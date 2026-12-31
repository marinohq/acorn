import type { Terminal } from "@xterm/xterm";
import { afterEach, expect, it } from "vitest";
import { rememberCells, sizeFor } from "./cells";

afterEach(() => {
  document.body.innerHTML = "";
});

function place(width: number, height: number) {
  const el = document.createElement("div");
  el.style.cssText = `width:${width}px;height:${height}px`;
  document.body.append(el);
  return el;
}

function opened(host: HTMLElement, width: number, height: number) {
  const element = document.createElement("div");
  element.style.padding = "8px";
  host.append(element);
  return {
    element,
    _core: { _renderService: { dimensions: { css: { cell: { width, height } } } } },
  } as unknown as Terminal;
}

it("knows the size of a new terminal from the one before, as the fit addon works it out", () => {
  const first = place(1000, 600);
  expect(sizeFor(first, "a"), "nothing known yet").toBeUndefined();
  rememberCells(opened(first, 8, 17), "a");
  // 500 - 16 padding - 14 scrollbar = 470; 300 - 16 = 284.
  expect(sizeFor(place(500, 300), "a")).toEqual({ cols: 58, rows: 16 });
});

it("doesn't guess for another font, a place without a size, or a terminal not measured yet", () => {
  rememberCells(opened(place(1000, 600), 8, 17), "a");
  expect(sizeFor(place(500, 300), "b")).toBeUndefined();
  expect(sizeFor(place(0, 0), "a")).toBeUndefined();
  rememberCells(opened(place(1000, 600), 0, 0), "b");
  expect(sizeFor(place(500, 300), "b")).toBeUndefined();
  rememberCells({} as Terminal, "c");
  expect(sizeFor(place(500, 300), "c")).toBeUndefined();
});
