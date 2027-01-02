import { afterEach, expect, it, vi } from "vitest";
import css from "../styles/app.css?raw";
import { isJump, trailBeam } from "./cursorTrail";
import {
  FAR,
  HERE,
  landTile,
  leave,
  movePanels,
  msUntilRest,
  noteSoon,
  openTheme,
  panelFrames,
  QUICK,
  slideSidebar,
  takeTile,
  whenSettled,
} from "./motion";

const rect = (x: number, y: number, w: number, h: number) => ({ x, y, w, h });

afterEach(() => {
  document.body.innerHTML = "";
  document.documentElement.removeAttribute("data-motion");
  delete (Element.prototype as Partial<Element>).animate;
  vi.unstubAllGlobals();
});

it("slides or fades a panel, and never stretches its text", () => {
  expect(panelFrames(rect(0, 0, 50, 100), rect(50, 0, 50, 100))?.[0]).toEqual({
    transform: "translate(-50px, 0px)",
  });
  // The panel on its right went away.
  expect(panelFrames(rect(0, 0, 50, 100), rect(0, 0, 100, 100))?.[0]).toEqual({ opacity: 0.6 });
  expect(panelFrames(undefined, rect(0, 0, 50, 100))?.[0]).toHaveProperty("opacity", 0);
  expect(panelFrames(rect(0, 0, 100, 100), rect(0, 0, 50, 100))).toBeNull();
  expect(panelFrames(rect(0, 0, 50, 50), rect(0, 0, 50, 50))).toBeNull();
});

it("moves panels only when motion is on", () => {
  const animate = vi.fn();
  Element.prototype.animate = animate;
  document.body.innerHTML = '<main><div data-slot="a"></div><div data-slot="b"></div></main>';
  const stage = document.querySelector("main");
  const before = new Map([["a", rect(0, 0, 0, 0)]]);
  expect([...movePanels(stage, before).keys()]).toEqual(["a", "b"]);
  expect(animate).not.toHaveBeenCalled();
  document.documentElement.setAttribute("data-motion", "full");
  movePanels(stage, new Map());
  expect(animate).not.toHaveBeenCalled();
  expect(msUntilRest(), "at rest").toBe(0);
  movePanels(stage, before);
  expect(msUntilRest(), "terminals wait with redrawing").toBeGreaterThan(100);
  // "a" grew no picture to uncover here, "b" is a new panel.
  expect(animate).toHaveBeenCalledTimes(1);
  movePanels(stage, new Map([...before, ["c", rect(0, 0, 9, 9)]]));
  expect(animate, "a tab switch is instant").toHaveBeenCalledTimes(1);
});

it("keeps heavy work out of a moving panel's way", () => {
  vi.useFakeTimers();
  const work = vi.fn();
  whenSettled(work);
  expect(work, "nothing moves").toHaveBeenCalledTimes(1);
  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate = vi.fn();
  whenSettled(work);
  vi.advanceTimersByTime(FAR - 20);
  expect(work, "still moving").toHaveBeenCalledTimes(1);
  vi.advanceTimersByTime(100);
  expect(work).toHaveBeenCalledTimes(2);
  whenSettled(work)();
  vi.runAllTimers();
  expect(work, "called off").toHaveBeenCalledTimes(2);
  vi.useRealTimers();
});

it("lets a dialog leave as a picture without typed text or roles", async () => {
  document.documentElement.setAttribute("data-motion", "full");
  let finish = () => {};
  Element.prototype.animate = vi.fn(
    () => ({ finished: new Promise<void>((r) => (finish = r)) }) as unknown as Animation,
  );
  const dialog = document.createElement("div");
  dialog.innerHTML = '<section class="modal" role="dialog"><input value="secret"></section>';
  leave(dialog);
  const picture = document.querySelector(".is-leaving");
  expect(picture).toHaveAttribute("aria-hidden", "true");
  expect(picture?.outerHTML).not.toMatch(/secret|role=/);
  finish();
  await vi.waitFor(() => expect(document.querySelector(".is-leaving")).toBeNull());
});

it("leaves a beam from the old place of the cursor to the new one", () => {
  // Along a line it is as high as the text, down a column as wide as a letter.
  expect(trailBeam(rect(0, 0, 10, 20), rect(100, 0, 10, 20))).toEqual({
    x: 105,
    y: 10,
    length: 100,
    thickness: 20,
    angle: Math.PI,
  });
  const down = trailBeam(rect(0, 0, 10, 20), rect(0, 200, 10, 20));
  expect(down.length).toBe(200);
  expect(down.thickness).toBeCloseTo(10);
  expect(down.angle).toBeCloseTo(-Math.PI / 2);
});

it("leaves no trail for typing", () => {
  expect(isJump({ x: 4, y: 1 }, { x: 5, y: 1 })).toBe(false);
  expect(isJump({ x: 40, y: 1 }, { x: 2, y: 1 })).toBe(true);
  expect(isJump({ x: 4, y: 1 }, { x: 4, y: 2 })).toBe(true);
});

it("flies the clicked tile to its new place, once and only when motion is on", () => {
  const animate = vi.fn();
  Element.prototype.animate = animate;
  document.body.innerHTML =
    '<ul><li><i data-tile="h"></i></li><li><i data-tile="h" id="b"></i><button>go</button></li></ul><b></b>';
  const at = (x: number, w: number) => () => new DOMRect(x, 0, w, w);
  for (const [i, el] of [...document.querySelectorAll<HTMLElement>("i")].entries()) {
    el.getBoundingClientRect = at(i * 100, 20);
    el.getClientRects = () => [1] as unknown as DOMRectList;
  }
  const target = document.querySelector("b") as HTMLElement;
  target.getBoundingClientRect = at(500, 40);
  document.querySelector("button")?.focus();
  takeTile("h");
  landTile(target, "h");
  expect(animate, "motion is off").not.toHaveBeenCalled();
  document.documentElement.setAttribute("data-motion", "full");
  takeTile("h");
  landTile(target, "h");
  landTile(target, "h");
  expect(animate).toHaveBeenCalledTimes(1);
  expect(animate.mock.calls[0]?.[0][0].transform).toBe("translate(-400px, 0px) scale(0.5)");
});

it("a tile lands only where one from that place is expected", () => {
  const animate = vi.fn();
  Element.prototype.animate = animate;
  document.documentElement.setAttribute("data-motion", "full");
  document.body.innerHTML = '<i data-tile="h"></i><p class="way"><i data-tile="h"></i></p><b></b>';
  for (const el of document.querySelectorAll<HTMLElement>("i")) {
    el.getBoundingClientRect = () => new DOMRect(el.closest(".way") ? 300 : 0, 0, 20, 20);
    el.getClientRects = () => [1] as unknown as DOMRectList;
  }
  const target = document.querySelector("b") as HTMLElement;
  target.getBoundingClientRect = () => new DOMRect(0, 0, 20, 20);
  takeTile("h", ".way");
  landTile(target, "h");
  expect(animate).not.toHaveBeenCalled();
  landTile(target, "h", ".way");
  expect(animate.mock.calls[0]?.[0][0].transform).toBe("translate(300px, 0px) scale(1)");
});

it("scripts and styles move at the same speeds", () => {
  for (const [name, ms] of [
    ["quick", QUICK],
    ["dur", HERE],
    ["far", FAR],
  ])
    expect(css).toContain(`--${name}: calc(${ms}ms * var(--speed, 1));`);
});

it("shows small news at once, but together and once when panels have come to rest", () => {
  vi.useFakeTimers();
  vi.advanceTimersByTime(60_000); // Past what the tests before have moved.
  const done: string[] = [];
  const title = () => done.push("title");
  noteSoon(title);
  expect(done, "nothing moves").toEqual(["title"]);

  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate = vi.fn(() => ({ finished: new Promise(() => {}) })) as never;
  document.body.innerHTML = `<div id="shell"><div class="sidebar"></div></div>`;
  slideSidebar(document.getElementById("shell"), () => {});
  noteSoon(title);
  noteSoon(title);
  noteSoon(() => done.push("light"));
  vi.advanceTimersByTime(FAR - 10);
  expect(done, "still moving").toEqual(["title"]);
  vi.runAllTimers();
  expect(done).toEqual(["title", "title", "light"]);
  vi.useRealTimers();
});

/** Every animation that was begun, each ended by hand. */
function byHand() {
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => setTimeout(() => f(0)));
  const runs: { el: HTMLElement; frames: Keyframe[]; end: () => void; cancel: () => void }[] = [];
  Element.prototype.animate = vi.fn(function (this: HTMLElement, frames: Keyframe[]) {
    let end = () => {};
    const finished = new Promise<void>((ok) => {
      end = ok;
    });
    const run = { el: this, frames, end, cancel: vi.fn(), finished };
    runs.push(run);
    return run;
  }) as unknown as Element["animate"];
  return runs;
}
const sheets = () => document.querySelectorAll(".theme-sheet, .theme-glow").length;
/** After the frames that were asked for, and what they ask for. */
const settled = () => new Promise((r) => setTimeout(r, 30));

it("opens a new theme from what was clicked, and leaves nothing behind", async () => {
  const runs = byHand();
  const root = document.documentElement;
  root.setAttribute("data-motion", "full");
  root.style.setProperty("--bg-canvas", "#211916");
  document.body.innerHTML = "<button>Light</button>";
  const button = document.querySelector("button") as HTMLButtonElement;
  button.getBoundingClientRect = () => new DOMRect(100, 50, 40, 20);
  button.focus();
  openTheme(() => root.style.setProperty("--bg-canvas", "#ffffff"));
  const sheet = document.querySelector<HTMLElement>(".theme-sheet");
  expect(sheet?.style.background, "the old colour").toMatch(/#211916|rgb\(33, 25, 22\)/);
  expect(root.classList, "no element fades by itself").toContain("is-restyling");
  await settled();
  expect(runs.map((r) => r.el.className)).toEqual(["theme-sheet", "theme-glow"]);
  expect(String(runs[0]?.frames[0]?.clipPath)).toContain("M 119 60 a 1 1");
  // The next one while it opens: no second sheet.
  const next = vi.fn();
  openTheme(next);
  expect(next).toHaveBeenCalledTimes(1);
  expect(sheets()).toBe(2);
  for (const run of runs) run.end();
  await settled();
  expect(sheets()).toBe(0);
  expect(root.classList).not.toContain("is-restyling");
  for (const run of runs) expect(run.cancel, "WebKitGTK keeps it otherwise").toHaveBeenCalled();
  // With the mouse from under it. WebKit on macOS gives no focus to a button that was clicked.
  button.blur();
  button.addEventListener("click", () => openTheme(() => {}));
  button.dispatchEvent(new MouseEvent("click", { detail: 1, clientX: 7, clientY: 9 }));
  expect(sheets(), "and again").toBe(2);
  await settled();
  expect(String(runs[2]?.frames[0]?.clipPath)).toContain("M 6 9 a 1 1");
  for (const run of runs) run.end();
  await settled();
  root.removeAttribute("style");
});

it("changes the theme without a circle for those who want less motion", async () => {
  const runs = byHand();
  const root = document.documentElement;
  const change = vi.fn();
  root.setAttribute("data-motion", "reduced");
  openTheme(change);
  await settled();
  expect(runs).toHaveLength(1);
  expect(runs[0]?.frames, "a short fade").toEqual([{ opacity: 1 }, { opacity: 0 }]);
  runs[0]?.end();
  await settled();
  // Nor where the processor would have to draw it.
  root.setAttribute("data-motion", "full");
  root.setAttribute("data-drawing", "plain");
  openTheme(change);
  await settled();
  root.removeAttribute("data-drawing");
  expect(runs).toHaveLength(2);
  expect(runs[1]?.frames).toEqual([{ opacity: 1 }, { opacity: 0 }]);
  runs[1]?.end();
  await settled();
  root.setAttribute("data-motion", "off");
  openTheme(change);
  vi.stubGlobal("matchMedia", () => ({ matches: true }));
  for (const level of ["full", "reduced"]) {
    root.setAttribute("data-motion", level);
    openTheme(change);
  }
  await settled();
  expect(runs).toHaveLength(2);
  expect(sheets()).toBe(0);
  expect(change).toHaveBeenCalledTimes(5);
});

it("takes the sheet away when a theme can't be applied", () => {
  byHand();
  document.documentElement.setAttribute("data-motion", "full");
  const broken = () => {
    throw new Error("no");
  };
  expect(() => openTheme(broken)).toThrow("no");
  expect(sheets()).toBe(0);
  expect(document.documentElement.classList).not.toContain("is-restyling");
});

it("changes everything at once where nothing can move, not one part after the other", async () => {
  byHand();
  const root = document.documentElement;
  root.setAttribute("data-motion", "off");
  const during: boolean[] = [];
  openTheme(() => during.push(root.classList.contains("is-restyling")));
  expect(during).toEqual([true]);
  await settled();
  expect(root.classList).not.toContain("is-restyling");
});
