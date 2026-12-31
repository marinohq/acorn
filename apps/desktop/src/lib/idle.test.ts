import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { giveIdleTime } from "./idle";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.runAllTimers();
  vi.useRealTimers();
});

it("gives work a small part of a free frame, as WebKit has no idle time of its own", () => {
  const page = {} as Window & typeof globalThis;
  giveIdleTime(page);
  const left: number[] = [];
  page.requestIdleCallback((d) => {
    left.push(d.timeRemaining());
    vi.advanceTimersByTime(3);
    left.push(d.timeRemaining());
    vi.advanceTimersByTime(3);
    left.push(d.timeRemaining());
    expect(d.didTimeout).toBe(false);
  });
  expect(left, "not at once").toEqual([]);
  vi.runAllTimers();
  expect(left).toEqual([4, 1, 0]);
});

it("can be called off, and leaves a browser that has it alone", () => {
  const page = {} as Window & typeof globalThis;
  giveIdleTime(page);
  const work = vi.fn();
  page.cancelIdleCallback(page.requestIdleCallback(work));
  vi.runAllTimers();
  expect(work).not.toHaveBeenCalled();
  const own = vi.fn();
  const other = { requestIdleCallback: own } as unknown as Window & typeof globalThis;
  giveIdleTime(other);
  expect(other.requestIdleCallback).toBe(own);
});
