import { type ILink, Terminal } from "@xterm/xterm";
import { expect, it, vi } from "vitest";
import type { BackendClient } from "../api/client";
import type { TunnelInput } from "../types";
import { findPaths, loopbackPort, pathLinks, reachPort } from "./entities";

const paths = (line: string) => findPaths(line).map((p) => p.path);

it("finds paths, and not things that only look like one", () => {
  expect(paths("nginx: error in /etc/nginx/nginx.conf:12")).toEqual(["/etc/nginx/nginx.conf"]);
  expect(paths("see ~/app/logs/, /var/log/syslog.")).toEqual(["~/app/logs/", "/var/log/syslog"]);
  expect(paths("PATH=/usr/bin:/usr/local/bin")).toEqual(["/usr/bin"]);
  expect(paths("'/srv/my app/x'")).toEqual(["/srv/my"]);
  expect(paths("https://example.com/a/b and/or 1/2/3 /etc")).toEqual([]);
  expect(findPaths("ls /srv/www")[0]?.start).toBe(3);
});

it("joins a path that a narrow terminal cut in two, and counts wide characters", async () => {
  const term = new Terminal({ cols: 12, rows: 6 });
  await new Promise<void>((done) => term.write("x\r\n日 /etc/ssh/sshd_config\r\nls", done));
  const provider = pathLinks(term, { open: vi.fn(), hover: vi.fn(), leave: vi.fn() });
  const at = (y: number) => {
    let found: ILink[] | undefined;
    provider.provideLinks(y, (l) => {
      found = l;
    });
    return found?.map((l) => [l.text, l.range]);
  };
  const link = ["/etc/ssh/sshd_config", { start: { x: 4, y: 2 }, end: { x: 11, y: 3 } }];
  expect(at(2)).toEqual([link]);
  expect(at(3)).toEqual([link]);
  expect(at(1)).toEqual([]);
  expect(at(4)).toEqual([]);
});

it("knows which addresses mean the server itself", () => {
  expect(loopbackPort("http://localhost:3000/x")).toBe(3000);
  expect(loopbackPort("http://0.0.0.0:8080")).toBe(8080);
  expect(loopbackPort("https://127.0.0.1/")).toBe(443);
  expect(loopbackPort("http://[::1]:5173/")).toBe(5173);
  for (const url of [
    "http://localhost.evil.com:3000",
    "https://example.com:3000",
    "http://10.0.0.1:80",
    "ftp://localhost:21",
    "nonsense",
  ])
    expect(loopbackPort(url), url).toBeNull();
});

const tab = { hostId: "h", sessionId: "s", title: "web" };

it("tries another port when the first is taken, and keeps one tunnel", async () => {
  const saved: TunnelInput[] = [];
  const client = {
    saveTunnel: async (t: TunnelInput) => {
      saved.push(t);
      return { id: "t1", label: t.label, hostId: "h", summary: "", autoStart: false };
    },
    startTunnel: vi
      .fn()
      .mockRejectedValueOnce("in use")
      .mockResolvedValueOnce({ boundAddr: "127.0.0.1:13000" }),
  } as unknown as BackendClient;
  expect(await reachPort(client, tab, 3000, "http://0.0.0.0:3000/a?b=1")).toBe(
    "http://127.0.0.1:13000/a?b=1",
  );
  expect(saved.map((t) => [t.id, t.bindPort, t.bindHost])).toEqual([
    [undefined, 3000, "127.0.0.1"],
    ["t1", 13000, "127.0.0.1"],
  ]);
});

it("changes a saved tunnel by the revision it was read with, then by the one it got", async () => {
  const revisions: unknown[] = [];
  const client = {
    listTunnels: async () => [
      {
        id: "a",
        revision: 4,
        label: "a",
        hostId: "h",
        summary: "-L 127.0.0.1:9 -> localhost:3000",
      },
    ],
    saveTunnel: async (t: TunnelInput) => {
      revisions.push(t.revision);
      return { id: "a", revision: Number(t.revision) + 1 };
    },
    startTunnel: vi
      .fn()
      .mockRejectedValueOnce("in use")
      .mockResolvedValueOnce({ boundAddr: "127.0.0.1:13000" }),
  } as unknown as BackendClient;
  await reachPort(client, tab, 3000, "http://localhost:3000");
  expect(revisions).toEqual([4, 5]);
});

it("uses a tunnel that already runs, and leaves nothing behind when all fail", async () => {
  const deleteTunnel = vi.fn(async () => {});
  const base = {
    saveTunnel: vi.fn(async () => ({ id: "new" })),
    startTunnel: vi.fn().mockRejectedValue(new Error("refused")),
    deleteTunnel,
  };
  const running = {
    ...base,
    listTunnels: async () => [
      { id: "a", hostId: "h", summary: "-L 127.0.0.1:9000 -> localhost:3000" },
    ],
    activeTunnels: async () => [{ tunnelId: "a", boundAddr: "127.0.0.1:9000" }],
  } as unknown as BackendClient;
  expect(await reachPort(running, tab, 3000, "http://localhost:3000")).toBe(
    "http://127.0.0.1:9000/",
  );
  expect(base.saveTunnel).not.toHaveBeenCalled();
  await expect(
    reachPort(base as unknown as BackendClient, tab, 3000, "http://localhost:3000"),
  ).rejects.toThrow("refused");
  expect(deleteTunnel).toHaveBeenCalledWith("new");
});
