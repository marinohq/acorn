import type { IDisposable, IMarker, Terminal } from "@xterm/xterm";
import { followTyping } from "./suggest";

/** Below this nobody notices the wait, and drawing twice would only flicker. */
const SLOW_MS = 30;
const FAST_MS = 20;
/** On a fast connection, an answer this late is drawn anyway. */
const LATE_MS = 40;
/** From here on the status bar says that the connection is slow. */
const WORTH_SAYING_MS = 100;
const MAX_PROMPTS = 20;
/** Lines sent ahead of the server's answers: so long nobody can say what the next one is for. */
const UNSURE_MS = 5000;
/** So long without a key, and all before it is answered. At least this, or 2 usual answers. */
const QUIET_MS = 150;
// biome-ignore lint/suspicious/noControlCharactersInRegex: Enter, Ctrl+C and Ctrl+D
const ENDS_LINE = /[\r\n\x03\x04]/;

/** One cell each, so a letter can't end up in the wrong place. */
const ONE_CELL = /^[\x20-\x7e]*$/;
const PRINTABLE = /^[\x20-\x7e]+$/;
/** How shells and database prompts end. */
const PROMPT = /\S.*[$#%>❯➜»]\s*$/;
const SECRET = /pass|secret|pin\b|code|token|key/i;

const slowTabs = new Map<string, number>();
const listeners = new Set<() => void>();

/** Time from a key to the server's answer in ms, or null when it isn't worth a word. */
export const latencyOf = (tab: string): number | null => slowTabs.get(tab) ?? null;
export function onLatency(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function tell(tab: string, ms: number | null) {
  // In steps, or the number would dance.
  const next = ms === null || ms < WORTH_SAYING_MS ? null : Math.round(ms / 10) * 10;
  if (latencyOf(tab) === next) return;
  if (next === null) slowTabs.delete(tab);
  else slowTabs.set(tab, next);
  for (const l of listeners) l();
}

/**
 * Shows typing at once on a slow connection, the idea of Mosh. The letters lie over the terminal
 * and never go into it, so the server's answer is always what stays.
 *
 * A password must not appear. So nothing is drawn before the server has printed back something of
 * this very line, or of an earlier line behind exactly the same prompt. And a line typed before
 * the last one was answered is left alone: the prompt on screen is still the old one, and the
 * next may ask for a password.
 *
 * After Tab or an arrow key only the server knows the line. Once that must have been answered, the
 * letters that follow count as a new piece, which again needs something printed back first.
 */
export class QuickEcho implements IDisposable {
  enabled = true;
  private line: string | null = "";
  /** Where the line began: the text before it, its row and its column. */
  private start: { before: string; y: number; x: number } | null = null;
  /** What the line was after each key the server hasn't answered yet. The first is confirmed. */
  private versions: Array<{ text: string; at: number }> = [];
  private echoes = false;
  private slow = false;
  private ms: number | null = null;
  /** What this computer itself needs for a key: to the program behind the page, and back. */
  private own: number | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private ghost: HTMLElement | null = null;
  /** Where the last line was sent off. While the cursor is there, nothing has been answered. */
  private sent: IMarker | undefined;
  private unsureUntil = 0;
  /** This line was typed ahead of the last answer: hands off until the next. */
  private unsure = false;
  /** The line is only a piece, after something else that is already there. */
  private piece = false;
  private lastKey = 0;
  private readonly prompts = new Set<string>();
  private readonly sub: IDisposable;

  constructor(
    private readonly term: Terminal,
    private readonly tab: string,
  ) {
    this.sub = term.onRender(() => this.look());
  }

  /** Call with the sending of what was typed. */
  sending(done: Promise<unknown>) {
    const at = performance.now();
    void done.then(
      () => {
        const ms = performance.now() - at;
        this.own = this.own === null ? ms : this.own * 0.7 + ms * 0.3;
      },
      () => {},
    );
  }

  private cursor() {
    const { active } = this.term.buffer;
    const y = active.baseY + active.cursorY;
    return {
      before: active.getLine(y)?.translateToString(false, 0, active.cursorX) ?? "",
      y,
      x: active.cursorX,
    };
  }

  typed(data: string) {
    const { active } = this.term.buffer;
    const at = performance.now();
    const quiet = at - this.lastKey > Math.max(QUIET_MS, (this.ms ?? 0) * 2 + (this.own ?? 0));
    this.lastKey = at;
    if (this.piece && this.start && this.known() < 0) this.line = null;
    if (this.line === null && quiet && !this.unsure && PRINTABLE.test(data) && this.atEnd()) {
      this.forget();
      this.line = "";
      this.piece = true;
    }
    const was = this.line;
    this.line = active.type === "normal" ? followTyping(was, data) : null;
    if (this.line !== null && !ONE_CELL.test(this.line)) this.line = null;
    if (ENDS_LINE.test(data)) return this.sendOff();
    if (this.line === null || data === "\x15" || (!this.line && !was)) return this.forget();
    if (this.line === was) return; // An answer of the terminal itself, not a key.
    if (!this.start) {
      if (this.unanswered() || at < this.unsureUntil) {
        this.line = null;
        this.unsure = true;
        this.unsureUntil = at + UNSURE_MS;
        return;
      }
      this.start = this.cursor();
      this.versions = [{ text: "", at }];
      this.echoes = this.prompts.has(this.start.before);
    }
    this.versions.push({ text: this.line, at });
    this.look();
  }

  private unanswered(): boolean {
    return this.sent !== undefined && this.sent.line === this.cursor().y;
  }

  private sendOff() {
    if (this.unanswered()) this.unsureUntil = performance.now() + UNSURE_MS;
    this.sent?.dispose();
    this.sent = this.term.registerMarker(0);
    this.unsure = false;
    this.piece = false;
    this.forget();
  }

  private forget() {
    this.start = null;
    this.versions = [];
    this.echoes = false;
    this.show(null);
  }

  private atEnd(): boolean {
    const { active } = this.term.buffer;
    const row = active.getLine(active.baseY + active.cursorY);
    return !row?.translateToString(true, active.cursorX).trim();
  }

  /** Which version of the line the server has printed, or -1. */
  private known(): number {
    const { start } = this;
    const now = this.cursor();
    if (now.y !== start?.y) return -1;
    return this.versions.findIndex((v) => start.before + v.text === now.before);
  }

  private look() {
    const { start } = this;
    if (!start || this.line === null) return;
    const { active } = this.term.buffer;
    const known = this.known();
    // In the middle of being redrawn, or something else was printed there.
    if (known < 0 || active.type !== "normal" || active.viewportY !== active.baseY)
      return this.show(null);
    if (known > 0) {
      this.answered(performance.now() - (this.versions[known]?.at ?? 0));
      if (this.versions[known]?.text) this.learn(start.before);
      this.versions.splice(0, known);
    }
    const said = this.versions[0]?.text ?? "";
    if (said === this.line || !this.enabled || !this.echoes) return this.show(null);
    if (start.x + this.line.length >= this.term.cols) return this.show(null);
    if (this.slow || this.ghost) return this.show(said);
    this.timer ??= setTimeout(() => {
      this.timer = undefined;
      const late = this.versions[1];
      if (late && performance.now() - late.at >= LATE_MS + (this.own ?? 0)) this.slow = true;
      this.look();
    }, LATE_MS);
  }

  private learn(prompt: string) {
    this.echoes = true;
    if (this.piece || !PROMPT.test(prompt) || SECRET.test(prompt)) return;
    this.prompts.add(prompt);
    const [oldest] = this.prompts;
    if (this.prompts.size > MAX_PROMPTS && oldest !== undefined) this.prompts.delete(oldest);
  }

  /** An old computer is slow by itself. Neither is that the connection, nor does more drawing help. */
  private answered(all: number) {
    const ms = Math.max(0, all - (this.own ?? 0));
    this.ms = this.ms === null ? ms : this.ms * 0.7 + ms * 0.3;
    if (this.ms > SLOW_MS) this.slow = true;
    else if (this.ms < FAST_MS) this.slow = false;
    tell(this.tab, this.ms);
  }

  /** Draw what is different from `said`, which the server has printed. */
  private show(said: string | null) {
    if (said === null) {
      clearTimeout(this.timer);
      this.timer = undefined;
      this.ghost?.remove();
      this.ghost = null;
      return;
    }
    const screen = this.term.element?.querySelector<HTMLElement>(".xterm-screen");
    if (!screen || !this.start || this.line === null) return;
    const { line, start, term } = this;
    let same = 0;
    while (same < said.length && said[same] === line[same]) same++;
    const cells = Math.max(line.length, said.length) + 1 - same;
    const text = line.slice(same);
    const w = screen.clientWidth / term.cols;
    const h = screen.clientHeight / term.rows;
    const { options } = term;
    this.ghost ??= document.createElement("div");
    const el = this.ghost;
    el.className = "quick-echo";
    el.setAttribute("aria-hidden", "true");
    el.replaceChildren(
      ...Array.from(text.padEnd(cells), (char, i) => {
        const cell = document.createElement("span");
        cell.textContent = char;
        cell.style.width = `${w}px`;
        if (i === text.length) cell.className = `is-cursor is-${options.cursorStyle ?? "block"}`;
        return cell;
      }),
    );
    el.style.setProperty("--cursor", options.theme?.cursor ?? "currentColor");
    Object.assign(el.style, {
      transform: `translate(${(start.x + same) * w}px, ${term.buffer.active.cursorY * h}px)`,
      height: `${h}px`,
      font: `${options.fontWeight ?? 400} ${options.fontSize}px / ${h}px ${options.fontFamily}`,
      color: options.theme?.foreground ?? "currentColor",
      background: options.theme?.background ?? "transparent",
    });
    if (!el.isConnected) screen.append(el);
  }

  dispose() {
    this.sub.dispose();
    this.sent?.dispose();
    this.show(null);
    tell(this.tab, null);
  }
}
