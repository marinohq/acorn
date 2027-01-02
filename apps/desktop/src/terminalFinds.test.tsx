import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { looksLikeQuickConnect } from "./components/CommandPalette";
import { FilePane, sortEntries } from "./components/FilePane";
import { SftpView } from "./components/SftpView";
import { TerminalTab } from "./components/TerminalTab";
import { highlightWords, removeHighlight } from "./lib/highlight";
import { DEFAULT_SETTINGS } from "./lib/settings";
import { matchShortcut } from "./lib/shortcuts";
import { MockBackend } from "./test/mockBackend";
import type { RemoteEntry, TerminalEvent } from "./types";

let emit: (ev: TerminalEvent) => void;
const print = (text: string) =>
  act(async () => {
    emit({ type: "data", bytes: new TextEncoder().encode(text) } as TerminalEvent);
    await new Promise((r) => setTimeout(r, 30));
  });

function terminal() {
  const none = () => {};
  const subscribe = (_: string, listener: (ev: TerminalEvent) => void) => {
    emit = listener;
    return none;
  };
  render(
    <TerminalTab
      tab={{
        id: "t",
        sessionId: "s",
        title: "web",
        isProd: false,
        disconnectedReason: null,
        hostFingerprint: "",
      }}
      visible
      focused
      activity="connected"
      settings={DEFAULT_SETTINGS}
      findSignal={1}
      subscribe={subscribe}
      onWrite={async () => {}}
      onResize={none}
      onReconnect={none}
      onClose={none}
      onFocus={none}
      onBell={none}
      onTitle={none}
    />,
  );
}

beforeEach(() => {
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  vi.restoreAllMocks();
  for (const w of highlightWords()) removeHighlight(w.text);
});

it("says how many matches there are and which one is shown", async () => {
  // jsdom draws nothing, and a terminal that isn't drawn has no selection. The journey
  // `words_are_found_and_coloured` does the same in the real app.
  let selected: { start: { x: number; y: number }; end: { x: number; y: number } } | undefined;
  vi.spyOn(Terminal.prototype, "select").mockImplementation((x, y, length) => {
    selected = { start: { x, y }, end: { x: x + length, y } };
  });
  vi.spyOn(Terminal.prototype, "getSelectionPosition").mockImplementation(() => selected);
  vi.spyOn(Terminal.prototype, "clearSelection").mockImplementation(() => {
    selected = undefined;
  });
  const user = userEvent.setup();
  terminal();
  await print("disk ok\r\ndisk full\r\nDisk gone\r\n");
  const field = await screen.findByRole("textbox", { name: "Find query" });
  await user.type(field, "disk");
  expect(await screen.findByText("1 of 3")).toBeInTheDocument();
  await user.keyboard("{Enter}");
  expect(await screen.findByText("2 of 3")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Match case" }));
  expect(await screen.findByText(/^\d of 2$/)).toBeInTheDocument();
  await user.type(field, "x");
  expect(await screen.findByText("No match")).toBeInTheDocument();
});

it("keeps a word coloured until it is taken off the list", async () => {
  const user = userEvent.setup();
  terminal();
  const add = await screen.findByRole("button", { name: "Always colour this word" });
  expect(add).toBeDisabled();
  await user.type(screen.getByRole("textbox", { name: "Find query" }), "oom");
  await user.click(add);
  expect(highlightWords()).toEqual([{ text: "oom", color: "amber" }]);
  await user.click(screen.getByRole("button", { name: "Another colour for oom, now amber" }));
  await user.click(screen.getByRole("button", { name: "Stop colouring oom" }));
  expect(highlightWords()).toEqual([]);
});

it("has a key that clears the scrollback, and leaves Ctrl+K to the shell", () => {
  const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);
  const shift = { shiftKey: true };
  expect(matchShortcut(key({ key: "K", ctrlKey: true, ...shift }), false)?.action).toBe("clear");
  expect(matchShortcut(key({ key: "k", metaKey: true, ...shift }), true)?.action).toBe("clear");
  expect(matchShortcut(key({ key: "k", metaKey: true }), true)?.action).toBe("palette");
});

const file = (name: string, size: number, modified_at: number | null, is_dir = false) =>
  ({ name, path: `/${name}`, size, modified_at, is_dir, permissions: null }) as RemoteEntry;
const files = [
  file("log10", 5, 300),
  file("log9", 90, 100),
  file("etc", 4096, 900, true),
  file("log1", 5, null),
];
const names = (l: RemoteEntry[]) => l.map((e) => e.name).join(" ");

it("sorts files by name, size and change, folders first", () => {
  expect(names(sortEntries(files, { by: "name", down: false }))).toBe("etc log1 log9 log10");
  expect(names(sortEntries(files, { by: "name", down: true }))).toBe("etc log10 log9 log1");
  expect(names(sortEntries(files, { by: "size", down: true }))).toBe("etc log9 log1 log10");
  expect(names(sortEntries(files, { by: "changed", down: true }))).toBe("etc log10 log9 log1");
});

it("puts the newest file first at a click, and stays that way in the next folder", async () => {
  const user = userEvent.setup();
  const list = async () => ({ path: "/", parent: null, entries: files });
  const none = () => {};
  const pane = () => (
    <FilePane
      side="remote"
      title="web"
      list={list}
      refresh={0}
      onListing={none}
      onCopy={none}
      onDropFromOther={none}
      onDragEntries={none}
    />
  );
  const shown = () => screen.getAllByRole("checkbox").map((c) => c.getAttribute("aria-label"));
  const first = render(pane());
  await user.click(await screen.findByRole("button", { name: "Changed" }));
  expect(shown().slice(0, 2)).toEqual(["Select etc", "Select log10"]);
  first.unmount();
  render(pane());
  await screen.findByRole("checkbox", { name: "Select etc" });
  expect(shown()[1]).toBe("Select log10");
  await user.click(screen.getByRole("button", { name: /^Changed/ }));
  expect(shown()[1]).toBe("Select log1");
  await user.click(screen.getByRole("button", { name: "Name" }));
});

it("shows how fast a copy goes and how long it still takes", async () => {
  const client = new MockBackend();
  let bytes = 0;
  let finish = () => {};
  const job = (state: string) => ({
    id: "j",
    direction: "upload",
    local_path: "/big",
    remote_path: "/srv/big",
    bytes_transferred: bytes,
    total_bytes: 100 * 1024 * 1024,
    state: { state },
  });
  Object.assign(client, {
    localListDir: async () => ["/", null, [file("big", 1, 1)]],
    sftpListDir: async () => ["/srv", []],
    sftpTransfers: async () => {
      bytes += 1024 * 1024;
      return [job("running")];
    },
    sftpTransfer: () =>
      new Promise((done) => {
        finish = () => done(job("completed"));
      }),
  });
  const none = () => {};
  render(
    <SftpView
      client={client}
      sessions={[{ sessionId: "s", title: "web" }]}
      sessionId="s"
      onSessionChange={none}
      hosts={[]}
      onConnect={none}
      onGoHosts={none}
      onAddHost={none}
      notify={none}
    />,
  );
  fireEvent.doubleClick(await screen.findByTitle(/^big: .* to upload$/));
  await waitFor(() => expect(screen.getByText(/ of 100 MB, .* MB\/s, .* left$/)).toBeVisible(), {
    timeout: 5000,
  });
  await act(async () => finish());
});

it("names the file that arrived, not the first one that was asked for", async () => {
  const client = new MockBackend();
  const notify = vi.fn();
  Object.assign(client, {
    localListDir: async () => ["/", null, [file("bad", 1, 1), file("good", 1, 1)]],
    sftpListDir: async () => ["/srv", []],
    sftpTransfer: async (...asked: unknown[]) => ({
      id: "j",
      direction: "upload",
      local_path: "/x",
      remote_path: "/x",
      bytes_transferred: 1,
      total_bytes: 1,
      state: JSON.stringify(asked).includes("bad")
        ? { state: "failed", message: "disk full" }
        : { state: "completed" },
    }),
  });
  const none = () => {};
  render(
    <SftpView
      client={client}
      sessions={[{ sessionId: "s", title: "web" }]}
      sessionId="s"
      onSessionChange={none}
      hosts={[]}
      onConnect={none}
      onGoHosts={none}
      onAddHost={none}
      notify={notify}
    />,
  );
  fireEvent.click(await screen.findByLabelText("Select bad"));
  fireEvent.click(screen.getByLabelText("Select good"));
  fireEvent.click(screen.getByRole("button", { name: "Upload 2" }));
  await waitFor(() => expect(notify).toHaveBeenCalledWith("Uploaded good", "success"));
  expect(notify).toHaveBeenCalledWith("bad: disk full", "error");
});

it("offers to connect to a name that has an @ of its own", () => {
  expect(looksLikeQuickConnect("ann@corp.lan@files:2222")).toBe(true);
  expect(looksLikeQuickConnect("me@db.lan")).toBe(true);
  for (const no of ["ann@", "a b@c", "restart nginx", "@@"])
    expect(looksLikeQuickConnect(no), no).toBe(false);
});
