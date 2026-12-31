/** Seconds to wait before each automatic attempt; after the last one the user decides. */
const DELAYS = [1, 2, 4, 8, 15, 30, 30, 30, 30, 30];

export interface ReconnectState {
  attempt: number;
  /** Epoch ms of the next try, or null while one is running. */
  at: number | null;
}

/** The state for the next attempt, or null when it's time to stop. */
export function nextReconnect(attempt: number, now: number = Date.now()): ReconnectState | null {
  const delay = DELAYS[attempt - 1];
  return delay === undefined ? null : { attempt, at: now + delay * 1000 };
}

/**
 * Written to the terminal before the new session's output. The old program may have died
 * in the alternate screen or with mouse reporting on, so put the terminal back to normal
 * while keeping the scrollback. Leaving the alternate screen also restores a saved cursor
 * position, so only do it when it is showing: otherwise the new session would write over the old.
 */
export function reconnectReset(inAlternateScreen: boolean): string {
  return (
    (inAlternateScreen ? "\x1b[?1049l" : "") +
    "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b>\x1b[?25h\x1b[0m" +
    "\r\n\x1b[2m── reconnected ──\x1b[0m\r\n"
  );
}
