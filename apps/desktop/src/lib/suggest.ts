import type { IDisposable, Terminal } from "@xterm/xterm";

const MAX_REMEMBERED = 200;
/** Shorter than this, almost anything matches. */
const MIN_TYPED = 2;
const LATE_MS = 2000;
/** Commands that carry a secret, or that their author asked shells not to remember. */
const PRIVATE = /^\s|passw|passphrase|secret|token|api_?key|authorization|\s-p\S/i;
/** Answers the terminal gives by itself: focus, device and cursor reports. */
// biome-ignore lint/suspicious/noControlCharactersInRegex: these start with escape
const REPORT = /^\x1b\[(?:[IO]|[?>][\d;]*c|\d+;\d+R)$/;
// biome-ignore lint/suspicious/noControlCharactersInRegex: that is what it looks for
const CONTROL = /[\x00-\x1f\x7f]/;

/** Commands typed since the vault was opened, per server. Only in memory, never saved. */
const remembered = new Map<string, string[]>();

export function rememberCommand(server: string, command: string) {
  const text = command.trimEnd();
  if (text.trim().length < 3 || text.length > 500 || PRIVATE.test(text)) return;
  const list = remembered.get(server) ?? [];
  remembered.set(server, [text, ...list.filter((c) => c !== text)].slice(0, MAX_REMEMBERED));
}

/** Tabs of the same server share what was typed. */
export function rememberedAs(tab: { id: string; hostId?: string | null; quickTarget?: string }) {
  return tab.hostId ?? tab.quickTarget ?? tab.id;
}

/** What was typed on this server, the last first. */
export function pastCommands(server: string): readonly string[] {
  return remembered.get(server) ?? [];
}

/** Locking the vault forgets them. */
export function forgetCommands() {
  remembered.clear();
}

/** The rest of the best match: what was typed here last wins over the saved snippets. */
export function completion(
  typed: string,
  server: string,
  snippets: readonly string[],
): string | null {
  if (typed.trim().length < MIN_TYPED) return null;
  const known = [...(remembered.get(server) ?? []), ...snippets];
  const match = known.find(
    (c) => c.length > typed.length && c.startsWith(typed) && !CONTROL.test(c),
  );
  return match?.slice(typed.length) ?? null;
}

/**
 * Follows what is typed at a prompt, without help from the shell. `null` means it can't tell
 * (history, Tab, moving the cursor), until the next line begins.
 */
export function followTyping(line: string | null, data: string): string | null {
  if (REPORT.test(data)) return line;
  if (data === "\r" || data === "\x03" || data === "\x15") return "";
  if (line === null) return null;
  if (data === "\x7f") return line.slice(0, -1);
  return CONTROL.test(data) ? null : line + data;
}

/** How much of the line the screen shows so far, right before the cursor. */
function echoOf(line: string, before: string): string {
  for (let n = line.length; n > 0; n--)
    if (before.endsWith(line.slice(0, n))) return line.slice(0, n);
  return "";
}

/**
 * Shows how a command probably goes on, in grey behind the cursor. It only ever works with
 * text the server has printed back, so a password being typed is neither learnt nor matched.
 */
export class Suggestions implements IDisposable {
  enabled = true;
  snippets: readonly string[] = [];
  private line: string | null = "";
  /** The last text that was seen on the screen as it was typed. */
  private echoed = "";
  /** Sent before the last letters came back, as happens on a slow connection. */
  private late: { text: string; until: number } | null = null;
  private rest: string | null = null;
  private ghost: HTMLElement | null = null;
  private readonly sub: IDisposable;

  constructor(
    private readonly term: Terminal,
    private readonly server: string,
  ) {
    this.sub = term.onRender(() => this.look());
  }

  /** What would be added, or null when nothing is shown. */
  get shown(): string | null {
    return this.rest;
  }

  /** The line being typed, or null when the shell filled it in and only the screen knows it. */
  get typing(): string | null {
    return this.line;
  }

  /** The line the cursor is in, as the screen shows it, with its prompt. */
  onScreen(): string {
    const { active } = this.term.buffer;
    let y = active.baseY + active.cursorY;
    let text = active.getLine(y)?.translateToString(true) ?? "";
    while (y > 0 && active.getLine(y)?.isWrapped)
      text = (active.getLine(--y)?.translateToString(false) ?? "") + text;
    return text;
  }

  typed(data: string) {
    if (data === "\r" && this.line) {
      if (this.line === this.echoed) rememberCommand(this.server, this.line);
      // Something of it was printed, so this isn't a password. Wait for the rest.
      else if (this.echoed.length >= MIN_TYPED)
        this.late = { text: this.line, until: performance.now() + LATE_MS };
    }
    this.line = this.term.buffer.active.type === "normal" ? followTyping(this.line, data) : null;
    if (!this.line) this.echoed = "";
    // The next picture decides again. Until then the old one would be in the wrong place.
    this.show(null);
  }

  private learnLate() {
    const { late } = this;
    if (!late) return;
    const { active } = this.term.buffer;
    for (let y = active.baseY + active.cursorY; y >= active.baseY; y--) {
      if (!active.getLine(y)?.translateToString(true).endsWith(late.text)) continue;
      rememberCommand(this.server, late.text);
      this.late = null;
      return;
    }
    if (performance.now() > late.until) this.late = null;
  }

  private look() {
    this.learnLate();
    const { active } = this.term.buffer;
    if (!this.line || active.type !== "normal" || active.viewportY !== active.baseY)
      return this.show(null);
    const row = active.getLine(active.baseY + active.cursorY);
    const before = row?.translateToString(false, 0, active.cursorX) ?? "";
    const after = row?.translateToString(true, active.cursorX) ?? "";
    this.echoed = echoOf(this.line, before);
    if (this.echoed !== this.line) return this.show(null);
    // Text behind the cursor: the shell is suggesting something itself, as fish does.
    if (!this.enabled || after.trim()) return this.show(null);
    this.show(completion(this.line, this.server, this.snippets));
  }

  private show(rest: string | null) {
    this.rest = rest;
    const screen = this.term.element?.querySelector<HTMLElement>(".xterm-screen");
    if (rest === null || !screen) {
      this.ghost?.remove();
      this.ghost = null;
      return;
    }
    if (!this.ghost) {
      this.ghost = document.createElement("div");
      this.ghost.className = "suggestion";
      this.ghost.setAttribute("aria-hidden", "true");
      screen.append(this.ghost);
    }
    const { cols, rows, options } = this.term;
    const { cursorX, cursorY } = this.term.buffer.active;
    const h = screen.clientHeight / rows;
    const text = rest.slice(0, Math.max(0, cols - cursorX));
    if (this.ghost.textContent !== text) this.ghost.textContent = text;
    Object.assign(this.ghost.style, {
      transform: `translate(${(cursorX * screen.clientWidth) / cols}px, ${cursorY * h}px)`,
      font: `${options.fontSize}px / ${h}px ${options.fontFamily}`,
      letterSpacing: `${options.letterSpacing ?? 0}px`,
      color: options.theme?.foreground ?? "currentColor",
    });
  }

  dispose() {
    this.sub.dispose();
    this.ghost?.remove();
  }
}
