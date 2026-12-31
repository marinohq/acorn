import type { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { CursorRest } from "./cursorRest";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const terminal = (cursorBlink = true) => ({ options: { cursorBlink } }) as Terminal;

it("rests after a quiet while and blinks again when something happens", () => {
  const term = terminal();
  const rest = new CursorRest(term, true);
  vi.advanceTimersByTime(19_000);
  rest.stir();
  vi.advanceTimersByTime(19_000);
  expect(term.options.cursorBlink).toBe(true);
  vi.advanceTimersByTime(1_000);
  expect(term.options.cursorBlink).toBe(false);
  rest.stir();
  expect(term.options.cursorBlink).toBe(true);
});

it("never blinks for somebody who turned blinking off", () => {
  const term = terminal();
  const rest = new CursorRest(term, true);
  rest.set(false);
  rest.stir();
  vi.advanceTimersByTime(60_000);
  expect(term.options.cursorBlink).toBe(false);
  rest.set(true);
  expect(term.options.cursorBlink).toBe(true);
  rest.dispose();
  vi.advanceTimersByTime(60_000);
  expect(term.options.cursorBlink).toBe(true);
});
