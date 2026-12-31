import type { ILink, ILinkProvider, Terminal } from "@xterm/xterm";
import type { BackendClient } from "../api/client";

/** Something a server printed that Acorn can act on. */
export type Entity =
  | { kind: "path"; path: string }
  /** A web page that only the server itself can reach. */
  | { kind: "port"; port: number; url: string };

/** `/etc/nginx/nginx.conf:12` or `~/app/log`. One part alone, such as `/etc`, is too common. */
const PATH = /(^|[^\w./~:@-])(~?(?:\/[\w.@%+,=~-]+){2,}\/?)/g;

export function findPaths(line: string): Array<{ start: number; path: string }> {
  return [...line.matchAll(PATH)].map(({ index, 1: before = "", 2: path = "" }) => ({
    start: index + before.length,
    path: path.replace(/[.,]+$/, ""),
  }));
}

/** The port, when an address means the server itself. */
export function loopbackPort(url: string): number | null {
  if (!URL.canParse(url)) return null;
  const u = new URL(url);
  if (!/^https?:$/.test(u.protocol)) return null;
  if (!/^(?:localhost|127(?:\.\d+){3}|0\.0\.0\.0|\[::1?\])$/.test(u.hostname)) return null;
  return Number(u.port) || (u.protocol === "https:" ? 443 : 80);
}

/** Longer lines are dumps, not something with a path to click. */
const MAX_ROWS = 40;

/** Underlines paths under the pointer. */
export function pathLinks(
  term: Terminal,
  on: {
    open: (e: MouseEvent, path: string) => void;
    hover: (path: string) => void;
    leave: () => void;
  },
): ILinkProvider {
  return {
    provideLinks(y, done) {
      const buffer = term.buffer.active;
      // A long path goes on in the next row of a narrow panel.
      let top = y - 1;
      while (top > 0 && buffer.getLine(top)?.isWrapped) top--;
      const cells: Array<{ x: number; y: number }> = [];
      let text = "";
      for (let row = top; row === top || buffer.getLine(row)?.isWrapped; row++) {
        const line = buffer.getLine(row);
        if (!line || row - top > MAX_ROWS) break;
        // Wide characters take two cells, so a place in the text is not a column.
        for (let x = 0; x < line.length; x++) {
          const cell = line.getCell(x);
          if (!cell || cell.getWidth() === 0) continue;
          const chars = cell.getChars() || " ";
          for (let i = 0; i < chars.length; i++) cells.push({ x: x + 1, y: row + 1 });
          text += chars;
        }
      }
      const links: ILink[] = [];
      for (const { start, path } of findPaths(text)) {
        const from = cells[start];
        const to = cells[start + path.length - 1];
        if (!from || !to || from.y > y || to.y < y) continue;
        links.push({
          range: { start: from, end: to },
          text: path,
          activate: (e) => on.open(e, path),
          hover: () => on.hover(path),
          leave: on.leave,
        });
      }
      done(links);
    },
  };
}

/** Free ports to try here. Below 1024 only the administrator may listen. */
const localPorts = (port: number) =>
  (port < 1024 ? [port + 8000, port + 18000] : [port, port + 10000, port + 20000]).filter(
    (p) => p <= 65535,
  );

/** Makes a page on the server reachable here, and returns its address on this computer. */
export async function reachPort(
  client: BackendClient,
  tab: { hostId?: string; sessionId: string; title: string },
  port: number,
  url: string,
): Promise<string> {
  const { hostId, sessionId } = tab;
  if (!hostId || !client.saveTunnel || !client.startTunnel)
    throw new Error("Save this server as a host first. Its tunnels are kept with it.");
  const here = (bound: string | null, fallback: number) => {
    const u = new URL(url);
    u.hostname = u.protocol === "https:" ? "localhost" : "127.0.0.1";
    u.port = String(Number(bound?.split(":").at(-1)) || fallback);
    return u.href;
  };
  const target = `-> localhost:${port}`;
  const known = ((await client.listTunnels?.()) ?? []).filter(
    (t) => t.hostId === hostId && t.summary.startsWith("-L") && t.summary.endsWith(target),
  );
  const running = (await client.activeTunnels?.()) ?? [];
  for (const t of known) {
    const active = running.find((r) => r.tunnelId === t.id);
    if (active) return here(active.boundAddr, port);
  }
  let before = known[0];
  let last: unknown;
  for (const bindPort of localPorts(port)) {
    const saved = await client.saveTunnel({
      id: before?.id,
      revision: before?.revision,
      label: known[0]?.label ?? `${tab.title}, port ${port}`,
      hostId,
      mode: "local",
      bindHost: "127.0.0.1",
      bindPort,
      targetHost: "localhost",
      targetPort: port,
      autoStart: known[0]?.autoStart ?? false,
    });
    before = saved;
    try {
      return here((await client.startTunnel(saved.id, sessionId)).boundAddr, bindPort);
    } catch (err) {
      last = err;
    }
  }
  if (before && known.length === 0) await client.deleteTunnel?.(before.id).catch(() => {});
  throw last;
}
