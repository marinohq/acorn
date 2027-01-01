import type { IDisposable, IMarker, Terminal } from "@xterm/xterm";
import type { CommandDone } from "./commandDone";

/** Markers cost a little each, and nobody jumps back this far. */
const MAX_COMMANDS = 500;

interface CommandMark {
  prompt: IMarker;
  output?: IMarker;
  end?: IMarker;
  exitCode?: number;
  /** When its output began, by the clock that never jumps. */
  began?: number;
}

/**
 * Follows the marks a shell prints around prompts and output (OSC 133): `A` prompt, `C` output
 * starts, `D;<code>` command ended. Fish sends them by itself; bash and zsh need a few lines
 * of configuration on the server. Without marks this does nothing.
 */
export class ShellMarks implements IDisposable {
  private commands: CommandMark[] = [];
  private readonly sub: IDisposable;

  constructor(
    private readonly term: Terminal,
    private readonly onChange: (exitCode: number | undefined) => void = () => {},
    private readonly onDone: (done: CommandDone) => void = () => {},
    private readonly onStart: () => void = () => {},
    /** A prompt came although the command before it never said that it ended. */
    private readonly onLeft: () => void = () => {},
  ) {
    this.sub = term.parser.registerOscHandler(133, (data) => {
      this.mark(data);
      return true;
    });
  }

  get any(): boolean {
    return this.commands.length > 0;
  }

  private mark(data: string) {
    if (this.term.buffer.active.type === "alternate") return;
    const [kind, code] = data.split(";");
    const last = this.commands.at(-1);
    if (kind === "A") {
      // A shell redraws its prompt, for example after a resize.
      if (last && !last.output) {
        last.prompt.dispose();
        this.commands.pop();
      }
      // A prompt without an end before it: the shell was left, or the mark was lost.
      if (last?.output && !last.end) this.onLeft();
      this.commands.push({ prompt: this.term.registerMarker(0) });
      while (this.commands.length > MAX_COMMANDS) {
        const old = this.commands.shift();
        old?.prompt.dispose();
        old?.output?.dispose();
        old?.end?.dispose();
      }
      if (this.commands.length === 1) this.onChange(undefined);
    } else if (kind === "C" && last && !last.output) {
      last.output = this.term.registerMarker(0);
      last.began = performance.now();
      this.onStart();
    } else if (kind === "D" && last?.output && !last.end) {
      // Usually at the start of the line below the output; otherwise the output has no newline.
      last.end = this.term.registerMarker(this.term.buffer.active.cursorX > 0 ? 1 : 0);
      last.exitCode = code !== undefined && /^\d+$/.test(code) ? Number(code) : undefined;
      this.onChange(last.exitCode);
      if (last.began !== undefined)
        this.onDone({ ms: performance.now() - last.began, exitCode: last.exitCode });
    }
  }

  /** Scroll to the prompt above or below the top line. False if there is none. */
  jump(direction: "previous" | "next"): boolean {
    const top = this.term.buffer.active.viewportY;
    const lines = this.commands.map((c) => c.prompt.line).filter((l) => l >= 0);
    const line =
      direction === "previous" ? lines.findLast((l) => l < top) : lines.find((l) => l > top);
    if (line === undefined) return false;
    this.term.scrollToLine(line);
    return true;
  }

  /** Text printed by the last finished command, or null if there is none. */
  lastOutput(): string | null {
    const done = this.commands.findLast((c) => c.end && c.output);
    const from = done?.output?.line ?? -1;
    const to = done?.end?.line ?? -1;
    if (from < 0 || to < from) return null; // scrolled out of the history
    let text = "";
    for (let y = from; y < to; y++) {
      const line = this.term.buffer.normal.getLine(y);
      if (!line) break;
      const wraps = this.term.buffer.normal.getLine(y + 1)?.isWrapped === true && y + 1 < to;
      text += line.translateToString(!wraps) + (wraps ? "" : "\n");
    }
    return text;
  }

  dispose() {
    this.sub.dispose();
    this.commands = [];
  }
}
