/** Where a recording goes. `append` calls are made one after the other. */
export interface RecordingFile {
  path: string;
  append: (text: string) => Promise<void>;
  close: () => void;
}

const FLUSH_MS = 500;
const FLUSH_CHARS = 64 * 1024;

/** Turns terminal output into asciicast v2 lines, and passes them on in small batches. */
export class Recorder {
  private readonly decoder = new TextDecoder();
  private readonly startedAt = Date.now();
  private pending: string;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private queue: Promise<void> = Promise.resolve();
  private done = false;

  constructor(
    readonly file: RecordingFile,
    size: { cols: number; rows: number },
    title: string,
    /** The file can't be written any more. The recording has ended. */
    private readonly onFail: (err: unknown) => void,
  ) {
    const timestamp = Math.floor(this.startedAt / 1000);
    const header = { version: 2, width: size.cols, height: size.rows, timestamp, title };
    this.pending = `${JSON.stringify(header)}\n`;
    this.flush();
  }

  output(bytes: Uint8Array) {
    const text = this.decoder.decode(bytes, { stream: true });
    if (text) this.add("o", text);
  }

  resize(cols: number, rows: number) {
    this.add("r", `${cols}x${rows}`);
  }

  /** Resolves when everything is in the file. */
  async stop(): Promise<void> {
    if (this.done) return;
    this.flush();
    this.done = true;
    await this.queue;
    this.file.close();
  }

  private add(kind: "o" | "r", data: string) {
    if (this.done) return;
    const at = Number(((Date.now() - this.startedAt) / 1000).toFixed(3));
    this.pending += `${JSON.stringify([at, kind, data])}\n`;
    if (this.pending.length >= FLUSH_CHARS) this.flush();
    else this.timer ??= setTimeout(() => this.flush(), FLUSH_MS);
  }

  private flush() {
    clearTimeout(this.timer);
    this.timer = undefined;
    const text = this.pending;
    this.pending = "";
    if (!text) return;
    this.queue = this.queue
      .then(() => this.file.append(text))
      .catch((err) => {
        if (this.done) return;
        this.done = true;
        this.file.close();
        this.onFail(err);
      });
  }
}
