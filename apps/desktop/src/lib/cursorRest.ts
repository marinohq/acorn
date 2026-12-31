import type { Terminal } from "@xterm/xterm";

/** As long as other terminals blink. */
const REST_AFTER_MS = 20_000;

/**
 * Stops the cursor from blinking when nothing has happened for a while. Blinking was half of what
 * an open, idle terminal costs, all day long.
 */
export class CursorRest {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private resting = false;

  constructor(
    private readonly term: Terminal,
    private blink: boolean,
  ) {
    this.stir();
  }

  /** Something was typed or printed. */
  stir() {
    if (!this.blink) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.resting = true;
      this.term.options.cursorBlink = false;
    }, REST_AFTER_MS);
    if (!this.resting) return;
    this.resting = false;
    this.term.options.cursorBlink = true;
  }

  /** The user's setting changed. */
  set(blink: boolean) {
    this.blink = blink;
    this.resting = false;
    this.term.options.cursorBlink = blink;
    clearTimeout(this.timer);
    this.stir();
  }

  dispose() {
    clearTimeout(this.timer);
  }
}
