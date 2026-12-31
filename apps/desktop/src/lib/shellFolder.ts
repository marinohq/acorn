import type { IDisposable, Terminal } from "@xterm/xterm";

/** The longest path Linux knows. */
const MAX_PATH = 4096;

/** `file://host/path`, as shells report their folder (OSC 7). */
function fromReport(data: string): { host: string; path: string } | null {
  const [, host, encoded] = /^file:\/\/([^/]*)(\/.*)$/.exec(data) ?? [];
  if (host === undefined || encoded === undefined) return null;
  try {
    return { host, path: decodeURIComponent(encoded) };
  } catch {
    return null;
  }
}

/** `user@host: ~/path`, the title Debian and Ubuntu set with every prompt. */
function fromTitle(title: string): { host: string; path: string } | null {
  const [, host, path] = /^[^@\s]+@([^:\s]+):\s?(~|~\/.*|\/.*)$/.exec(title) ?? [];
  if (host === undefined || path === undefined) return null;
  // SFTP starts in the home folder and knows no `~`.
  return { host, path: path.replace(/^~/, ".") };
}

/**
 * Follows the folder the shell is in. The first server that reports one is the server of this
 * session. Another name means an `ssh` further on, whose folders can't be reached from here.
 */
export class ShellFolder implements IDisposable {
  private readonly subs: IDisposable[];
  private host: string | null = null;
  private last: string | null = null;
  /** The shell reports its folder properly, so titles don't count. */
  private reports = false;

  constructor(
    term: Terminal,
    private readonly onChange: (path: string) => void,
  ) {
    this.subs = [
      term.parser.registerOscHandler(7, (data) => {
        const at = fromReport(data);
        if (at) {
          // A title shortens the name of the server, so the two can't be compared.
          if (!this.reports) this.host = null;
          this.reports = true;
          this.moved(at);
        }
        return true;
      }),
      term.onTitleChange((title) => {
        const at = this.reports ? null : fromTitle(title);
        if (at) this.moved(at);
      }),
    ];
  }

  private moved({ host, path }: { host: string; path: string }) {
    // biome-ignore lint/suspicious/noControlCharactersInRegex: no folder one wants to go to has them
    if (path.length > MAX_PATH || /[\x00-\x1f\x7f]/.test(path)) return;
    if (host) this.host ??= host;
    if ((host && host !== this.host) || path === this.last) return;
    this.last = path;
    this.onChange(path);
  }

  dispose() {
    for (const s of this.subs) s.dispose();
  }
}
