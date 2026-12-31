import { Terminal } from "@xterm/xterm";
import { expect, it, vi } from "vitest";
import { ShellFolder } from "./shellFolder";

function setup() {
  const term = new Terminal({ allowProposedApi: true });
  const seen = vi.fn();
  new ShellFolder(term, seen);
  const write = (s: string) => new Promise<void>((r) => term.write(s, r));
  return {
    seen,
    osc7: (url: string) => write(`\x1b]7;${url}\x07`),
    title: (t: string) => write(`\x1b]0;${t}\x07`),
  };
}

it("reads the folder a shell reports", async () => {
  const t = setup();
  await t.osc7("file://web/srv/my%20app");
  expect(t.seen).toHaveBeenLastCalledWith("/srv/my app");
  await t.osc7("file://web/srv/my%20app");
  expect(t.seen).toHaveBeenCalledTimes(1);
  await t.osc7("file:///etc");
  expect(t.seen).toHaveBeenLastCalledWith("/etc");
});

it("reads it from a title like Debian's as well, until the shell says it properly", async () => {
  const t = setup();
  await t.title("ada@web: ~/site");
  expect(t.seen).toHaveBeenLastCalledWith("./site");
  await t.title("ada@web:~");
  expect(t.seen).toHaveBeenLastCalledWith(".");
  await t.title("ada@web: /var/log");
  expect(t.seen).toHaveBeenLastCalledWith("/var/log");
  await t.osc7("file://web/srv");
  await t.title("ada@web: /elsewhere");
  expect(t.seen).toHaveBeenLastCalledWith("/srv");
});

it("does not follow into another server, whose folders are not here", async () => {
  const t = setup();
  await t.osc7("file://web/srv");
  await t.osc7("file://db.internal/var/lib");
  expect(t.seen).toHaveBeenCalledTimes(1);
  await t.osc7("file://web/tmp");
  expect(t.seen).toHaveBeenLastCalledWith("/tmp");

  const titles = setup();
  await titles.title("ada@web: /srv");
  await titles.title("root@db: /var/lib");
  expect(titles.seen).toHaveBeenCalledTimes(1);
});

it("ignores what is no folder", async () => {
  const t = setup();
  for (const bad of ["", "nonsense", "https://web/srv", "file://web/%zz", "file://web/a%0Ab"])
    await t.osc7(bad);
  for (const bad of ["vim notes.txt", "ada@web", "ada@web: make all", "ada@web: ~root/x"])
    await t.title(bad);
  await t.osc7(`file://web/${"a".repeat(5000)}`);
  expect(t.seen).not.toHaveBeenCalled();
});
