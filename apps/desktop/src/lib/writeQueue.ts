/**
 * Sends input to one session strictly in order.
 *
 * Every IPC call is its own request, so two keystrokes sent back to back could arrive
 * swapped. Only one call is in flight at a time; what is typed meanwhile goes out
 * together in the next one.
 */
export class WriteQueue {
  private waiting: Uint8Array[] = [];
  private current: Promise<void> | null = null;

  constructor(private readonly send: (data: Uint8Array) => Promise<void>) {}

  /** Resolves when everything queued so far has been sent. */
  push(data: Uint8Array): Promise<void> {
    this.waiting.push(data);
    this.current ??= this.drain().finally(() => {
      this.current = null;
    });
    return this.current;
  }

  private async drain(): Promise<void> {
    while (this.waiting.length > 0) {
      const batch = this.waiting;
      this.waiting = [];
      await this.send(batch.length === 1 ? (batch[0] as Uint8Array) : concat(batch));
    }
  }
}

function concat(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}
