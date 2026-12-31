import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Recorder } from "./recorder";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const bytes = (s: string) => new TextEncoder().encode(s);
function setup(append?: (t: string) => Promise<void>) {
  const got: string[] = [];
  const close = vi.fn();
  const fail = vi.fn();
  const file = {
    path: "/x.cast",
    append: append ?? (async (t: string) => void got.push(t)),
    close,
  };
  return { got, close, fail, rec: new Recorder(file, { cols: 100, rows: 30 }, "web", fail) };
}

it("writes a playable recording, with the size it started with and later changes", async () => {
  const { got, rec, close } = setup();
  await vi.advanceTimersByTimeAsync(1500);
  // "é" arrives in two pieces, as it can from a network.
  const e = bytes("é");
  rec.output(e.slice(0, 1));
  rec.output(e.slice(1));
  rec.resize(120, 40);
  await vi.advanceTimersByTimeAsync(600);
  expect(got).toHaveLength(2);
  rec.output(bytes("bye"));
  await rec.stop();
  const lines = got
    .join("")
    .trimEnd()
    .split("\n")
    .map((l) => JSON.parse(l));
  expect(lines[0]).toMatchObject({ version: 2, width: 100, height: 30, title: "web" });
  expect(lines.slice(1)).toEqual([
    [1.5, "o", "é"],
    [1.5, "r", "120x40"],
    [2.1, "o", "bye"],
  ]);
  expect(close).toHaveBeenCalledOnce();
});

it("keeps little in memory during a flood", async () => {
  const { got, rec } = setup();
  for (let i = 0; i < 10; i++) rec.output(bytes("x".repeat(70_000)));
  await vi.advanceTimersByTimeAsync(0);
  expect(got).toHaveLength(11);
});

it("stops and says so once when the disk is full", async () => {
  const { rec, fail, close } = setup(async () => {
    throw new Error("No space left on device");
  });
  rec.output(bytes("a"));
  await vi.advanceTimersByTimeAsync(600);
  rec.output(bytes("b"));
  await vi.advanceTimersByTimeAsync(600);
  expect(fail).toHaveBeenCalledOnce();
  expect(close).toHaveBeenCalledOnce();
});
