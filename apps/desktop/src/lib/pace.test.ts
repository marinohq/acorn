import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { canMove, forgetPace, watchPace } from "./pace";

let frames: Array<() => void> = [];
beforeEach(() => {
  forgetPace();
  frames = [];
  vi.useFakeTimers();
  vi.stubGlobal("requestAnimationFrame", (f: () => void) => frames.push(f));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A movement of about 140 ms that gets a frame every `gap` ms. */
async function move(gap: number) {
  let end = () => {};
  watchPace({ finished: new Promise<void>((r) => (end = r)) } as unknown as Animation);
  for (let t = 0; t < 140; t += gap) {
    vi.advanceTimersByTime(gap);
    for (const f of frames.splice(0)) f();
  }
  end();
  await vi.advanceTimersByTimeAsync(0);
}

it("goes on moving on a computer that keeps up, also after a single bad moment", async () => {
  for (const gap of [17, 70, 70, 17, 70, 70, 33]) await move(gap);
  expect(canMove()).toBe(true);
});

it("stops moving after three times that were no movement, and tries again later", async () => {
  for (const gap of [70, 70, 70]) await move(gap);
  const tries = Array.from({ length: 20 }, canMove);
  expect(tries.filter(Boolean)).toHaveLength(1);
  expect(tries[19]).toBe(true);
  // Still slow: one look is enough. Fast by now: it moves again.
  await move(70);
  expect(canMove()).toBe(false);
  while (!canMove());
  await move(17);
  expect([canMove(), canMove()]).toEqual([true, true]);
});

it("doesn't judge by a window nobody sees, which gets hardly any frames", async () => {
  vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  for (const gap of [140, 140, 140]) await move(gap);
  expect(canMove()).toBe(true);
});
