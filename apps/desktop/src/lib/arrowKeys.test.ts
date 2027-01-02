import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { installArrowKeys } from "./arrowKeys";

let remove = () => {};
beforeEach(() => {
  document.body.innerHTML = `
    <div class="view-main">
      <input type="search" id="q">
      <ul>
        <li><button class="pick-row" id="a"></button></li>
        <li><button class="pick-row" id="b"></button><button id="b-edit"></button></li>
      </ul>
      <textarea id="text"></textarea>
    </div>
    <div role="radiogroup">
      <button role="radio" id="r1" aria-checked="true"></button>
      <button role="radio" id="r2" aria-checked="false"></button>
    </div>
    <div role="tablist" class="tabs-line">
      <button role="tab" id="t1"></button>
      <button role="tab" id="t2"></button>
    </div>`;
  remove = installArrowKeys();
});
afterEach(() => remove());

const at = (id: string) => document.getElementById(id) as HTMLElement;
function press(id: string, key: string, more: KeyboardEventInit = {}) {
  at(id).focus();
  const e = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...more });
  at(id).dispatchEvent(e);
  return document.activeElement?.id;
}

it("walks from the search into the list and back", () => {
  expect(press("q", "ArrowDown")).toBe("a");
  expect(press("a", "ArrowDown")).toBe("b");
  expect(press("b", "ArrowDown"), "stops at the end").toBe("b");
  expect(press("b-edit", "ArrowUp"), "a row's own buttons belong to the row").toBe("a");
  expect(press("a", "ArrowUp")).toBe("q");
});

it("walks through files, without the search below them", () => {
  const files = ["f1", "f2"].map(
    (id) => `<li><input type="checkbox"><button class="file-name" id="${id}"></button></li>`,
  );
  const page = document.createElement("div");
  page.innerHTML = `<div class="file-list"><ul>${files.join("")}</ul></div>`;
  document.querySelector(".view-main")?.append(page);
  expect(press("f1", "ArrowDown")).toBe("f2");
  expect(press("f2", "ArrowDown")).toBe("f2");
  expect(press("f1", "ArrowUp")).toBe("f1");
});

it("leaves other fields and shortcuts alone", () => {
  expect(press("text", "ArrowDown")).toBe("text");
  expect(press("a", "ArrowDown", { altKey: true })).toBe("a");
});

it("moves the choice of a radio group, around the end", () => {
  const picked = vi.fn();
  at("r2").addEventListener("click", picked);
  expect(press("r1", "ArrowRight")).toBe("r2");
  expect(picked).toHaveBeenCalledOnce();
  expect(press("r2", "ArrowDown")).toBe("r1");
});

it("moves between the tabs of a page, sideways only", () => {
  const picked = vi.fn();
  at("t2").addEventListener("click", picked);
  expect(press("t1", "ArrowDown")).toBe("t1");
  expect(press("t1", "ArrowRight")).toBe("t2");
  expect(picked).toHaveBeenCalledOnce();
});
