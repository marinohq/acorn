import { inTurn } from "./turns";

/** A quarter of a frame, in every second one: letters are drawn ahead without anybody noticing. */
const PART_MS = 4;

/**
 * WebKit has no `requestIdleCallback`. xterm.js then works in blocks of 16 ms, which is a whole
 * frame: it draws all letters ahead that way when a terminal gets a new font, size or colour. Must
 * be called before xterm.js is loaded, as that looks for it once.
 */
export function giveIdleTime(page: Window & typeof globalThis = window) {
  if ("requestIdleCallback" in page) return;
  const waiting = new Map<number, () => void>();
  let last = 0;
  Object.assign(page, {
    requestIdleCallback(work: IdleRequestCallback) {
      const id = ++last;
      const callOff = inTurn(() => {
        waiting.delete(id);
        const end = performance.now() + PART_MS;
        work({ didTimeout: false, timeRemaining: () => Math.max(0, end - performance.now()) });
      }, "idle");
      waiting.set(id, callOff);
      return id;
    },
    cancelIdleCallback(id: number) {
      waiting.get(id)?.();
      waiting.delete(id);
    },
  });
}
