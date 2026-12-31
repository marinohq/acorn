import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { installTooltips } from "./tooltip";

let remove = () => {};
beforeEach(() => {
  vi.useFakeTimers();
  document.body.innerHTML =
    '<button id="a" title="Split right">x</button><button id="b" title="Zoom">y</button><p title="same">same</p>';
  remove = installTooltips();
});
afterEach(() => {
  remove();
  vi.useRealTimers();
});

const over = (id: string) =>
  document
    .querySelector(id)
    ?.dispatchEvent(new MouseEvent("pointerover", { bubbles: true, cancelable: true }));
const shown = () => document.querySelector(".tooltip")?.textContent;
const title = (id: string) => document.querySelector(id)?.getAttribute("title");

it("waits, shows, and gives the title back", () => {
  over("#a");
  expect(shown()).toBeUndefined();
  vi.advanceTimersByTime(500);
  expect(shown()).toBe("Split right");
  expect(title("#a"), "the system must not show it too").toBeNull();
  over("body");
  expect(shown()).toBeUndefined();
  expect(title("#a")).toBe("Split right");
});

it("follows along a toolbar without waiting again", () => {
  over("#a");
  vi.advanceTimersByTime(500);
  over("#b");
  vi.advanceTimersByTime(1);
  expect(shown()).toBe("Zoom");
  expect(document.querySelectorAll(".tooltip")).toHaveLength(1);
});

it("goes away on a click or key, and says nothing twice", () => {
  over("#a");
  vi.advanceTimersByTime(500);
  document.querySelector("#a")?.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
  expect(shown()).toBeUndefined();
  over("p");
  vi.advanceTimersByTime(1000);
  expect(shown()).toBeUndefined();
});
