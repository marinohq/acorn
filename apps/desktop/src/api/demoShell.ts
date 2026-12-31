/** A pretend shell for the browser preview, so typing in it feels like a terminal. */
export class DemoShell {
  private line = "";
  private at = 0;
  private readonly past: string[] = [];
  private pick = 0;
  private escape = "";

  constructor(
    private readonly who: { user: string; host: string },
    private readonly prompt: string,
    private readonly exit: () => void,
  ) {}

  /** What the terminal shows in answer to typed or pasted text. */
  feed(text: string): string {
    let out = "";
    for (const c of text) out += this.key(c);
    return out;
  }

  private key(c: string): string {
    if (this.escape) {
      this.escape += c;
      // ESC [ (or ESC O) and then one letter or ~ ends an arrow, Home, Delete and so on.
      if (this.escape.length < 3 && (c === "[" || c === "O")) return "";
      if (this.escape.length > 2 && !/[A-Za-z~]/.test(c)) return "";
      const sequence = this.escape.slice(1).replace("O", "[");
      this.escape = "";
      return this.special(sequence);
    }
    switch (c) {
      case "\x1b":
        this.escape = c;
        return "";
      case "\r":
      case "\n":
        return this.enter();
      case "\x7f":
      case "\b":
        if (this.at === 0) return "";
        if (this.at === this.line.length) {
          this.line = this.line.slice(0, -1);
          this.at -= 1;
          return "\b \b";
        }
        return this.edit(this.line.slice(0, this.at - 1) + this.line.slice(this.at), this.at - 1);
      case "\x01":
        return this.edit(this.line, 0);
      case "\x05":
        return this.edit(this.line, this.line.length);
      case "\x15":
        return this.edit(this.line.slice(this.at), 0);
      case "\x17": {
        const kept = this.line.slice(0, this.at).replace(/\S*\s*$/, "");
        return this.edit(kept + this.line.slice(this.at), kept.length);
      }
      case "\x03":
        this.reset();
        return `^C\r\n${this.prompt}`;
      case "\x04":
        if (this.line) return "";
        this.exit();
        return "logout\r\n";
      case "\x0c":
        return `\x1b[2J\x1b[H${this.edit(this.line, this.at)}`;
    }
    if (c < " ") return "";
    if (this.at === this.line.length) {
      // Typing at the end needs no redraw, so a long line wraps by itself.
      this.line += c;
      this.at += 1;
      return c;
    }
    return this.edit(this.line.slice(0, this.at) + c + this.line.slice(this.at), this.at + 1);
  }

  private special(sequence: string): string {
    switch (sequence) {
      case "[A":
      case "[B": {
        this.pick = Math.max(
          0,
          Math.min(this.past.length, this.pick + (sequence === "[A" ? -1 : 1)),
        );
        const line = this.past[this.pick] ?? "";
        return this.edit(line, line.length);
      }
      case "[C":
        return this.edit(this.line, Math.min(this.line.length, this.at + 1));
      case "[D":
        return this.edit(this.line, Math.max(0, this.at - 1));
      case "[H":
        return this.edit(this.line, 0);
      case "[F":
        return this.edit(this.line, this.line.length);
      case "[3~":
        return this.edit(this.line.slice(0, this.at) + this.line.slice(this.at + 1), this.at);
      default:
        return "";
    }
  }

  /** Draw the line again with the cursor where it belongs. */
  private edit(line: string, at: number): string {
    this.line = line;
    this.at = at;
    const back = line.length - at;
    return `\r\x1b[K${this.prompt}${line}${back ? `\x1b[${back}D` : ""}`;
  }

  private reset() {
    this.line = "";
    this.at = 0;
    this.pick = this.past.length;
  }

  private enter(): string {
    const command = this.line.trim();
    if (command) this.past.push(command);
    this.reset();
    if (command === "clear") return `\x1b[2J\x1b[H${this.prompt}`;
    if (command === "exit" || command === "logout") {
      this.exit();
      return "\r\nlogout\r\n";
    }
    const answer = this.run(command);
    return `\r\n${answer ? `${answer.replaceAll("\n", "\r\n")}\r\n` : ""}${this.prompt}`;
  }

  private run(command: string): string {
    const [name = "", ...args] = command.split(/\s+/);
    switch (name) {
      case "":
        return "";
      case "help":
        return "This is a preview with made-up servers. Try: ls, pwd, whoami, hostname, uptime, df, echo, date, history, clear, exit";
      case "ls":
        return "\x1b[1;34mconfig\x1b[0m  \x1b[1;34mreleases\x1b[0m  acorn-api.toml  metrics-2026-12.log  systemd.service";
      case "pwd":
        return "/srv/acorn-api";
      case "whoami":
        return this.who.user;
      case "hostname":
        return this.who.host;
      case "uptime":
        return " 04:12:08 up 212 days,  3:41,  1 user,  load average: 0.18, 0.22, 0.19";
      case "df":
        return "Filesystem      Size  Used Avail Use% Mounted on\n/dev/sda1        80G   31G   46G  41% /";
      case "date":
        return new Date().toUTCString();
      case "echo":
        return args.join(" ");
      case "history":
        return this.past.map((c, i) => `${String(i + 1).padStart(5)}  ${c}`).join("\n");
      default:
        return `${name}: not in this preview. Type help to see what is.`;
    }
  }
}
