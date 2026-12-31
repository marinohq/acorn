import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { inTurn } from "./turns";

let frames: FrameRequestCallback[] = [];
const frame = () => {
  const now = frames;
  frames = [];
  for (const f of now) f(0);
};
beforeEach(() => {
  vi.useFakeTimers();
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
});
afterEach(() => {
  vi.runAllTimers(); // Nothing waits when the next test starts.
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("does one piece of work, then lets a frame go by to draw it", () => {
  const done: string[] = [];
  inTurn(() => done.push("a"));
  inTurn(() => done.push("b"));
  frame();
  expect(done).toEqual(["a"]);
  frame();
  expect(done).toEqual(["a"]);
  frame();
  expect(done).toEqual(["a", "b"]);
  frame();
  frame();
  expect(frames).toEqual([]);
});

it("skips what was called off, and goes on after a mistake", () => {
  const done: string[] = [];
  inTurn(() => {
    throw new Error("no");
  });
  inTurn(() => done.push("b"))();
  inTurn(() => done.push("c"));
  expect(frame).toThrow("no");
  frame();
  frame();
  expect(done).toEqual(["c"]);
});

it("goes on in a minimised window, which gets no frames", () => {
  const done: string[] = [];
  inTurn(() => done.push("a"));
  inTurn(() => done.push("b"));
  vi.advanceTimersByTime(1000);
  expect(done).toEqual(["a", "b"]);
  // The frames that come once it is back don't do anything twice.
  frame();
  frame();
  expect(done).toEqual(["a", "b"]);
});

it("lets work nobody waits for go last, but not forever", () => {
  const done: string[] = [];
  const later = () => {
    done.push("idle");
    if (done.length < 12) inTurn(later, "idle");
  };
  inTurn(later, "idle");
  for (const n of "abcde") inTurn(() => done.push(n));
  vi.runAllTimers();
  expect(done.slice(0, 7)).toEqual(["a", "b", "c", "idle", "d", "e", "idle"]);
});
