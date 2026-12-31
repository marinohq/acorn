import { expect, it } from "vitest";
import { addSample, formatLeft, rateOf, type Sample } from "./transferRate";

const after = (steps: Array<[number, number]>) =>
  steps.reduce<Sample[]>((s, [at, bytes]) => addSample(s, { at, bytes }), []);

it("measures the last seconds, not the whole copy", () => {
  expect(rateOf([])).toBeNull();
  expect(
    rateOf(
      after([
        [0, 0],
        [400, 1000],
      ]),
    ),
  ).toBeNull();
  expect(
    rateOf(
      after([
        [0, 0],
        [1000, 5000],
      ]),
    ),
  ).toBe(5000);
  // Fast at first, then stalled.
  const stalled = after([
    [0, 0],
    [1000, 9e6],
    [2000, 9e6],
    [6500, 9e6],
  ]);
  expect(rateOf(stalled)).toBe(0);
});

it("begins again when a copy does", () => {
  expect(
    after([
      [0, 0],
      [1000, 5000],
      [2000, 100],
    ]),
  ).toEqual([{ at: 2000, bytes: 100 }]);
});

it("says how long in few words", () => {
  expect([0.2, 9, 61, 3600, 7800].map(formatLeft)).toEqual([
    "1 s",
    "9 s",
    "2 min",
    "1 h",
    "2 h 10 min",
  ]);
});
