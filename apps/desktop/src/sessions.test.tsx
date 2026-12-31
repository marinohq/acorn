import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Terminal } from "@xterm/xterm";
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { reconnectReset } from "./lib/reconnect";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult, RemoteEntry, TerminalEvent, TransferJob } from "./types";

// The real first wait is one second, which a busy machine can use up before a test clicks.
const wait = vi.hoisted(() => ({ ms: 60_000 }));
vi.mock("./lib/reconnect", async (original) => ({
  ...(await original<typeof import("./lib/reconnect")>()),
  nextReconnect: (attempt: number) => ({ attempt, at: Date.now() + wait.ms }),
}));

const file = (path: string, is_dir = false): RemoteEntry => ({
  name: path.split("/").pop() ?? path,
  path,
  is_dir,
  size: 10,
  permissions: 0o644,
});

class Backend extends MockBackend {
  events: Array<(ev: TerminalEvent) => void> = [];
  results: ConnectResult[] = [];
  closed: string[] = [];
  transfers: string[][] = [];
  outcome: TransferJob["state"] = { state: "completed" };
  override async connectHost(
    ...args: Parameters<MockBackend["connectHost"]>
  ): Promise<ConnectResult> {
    this.events.push(args[3]);
    return this.results.shift() ?? super.connectHost(...args);
  }
  override async disconnectSession(id?: string): Promise<void> {
    if (id) this.closed.push(id);
  }
  async sftpListDir(): Promise<[string, RemoteEntry[]]> {
    return ["/srv", [file("/srv/app.conf"), file("/srv/logs", true)]];
  }
  async localListDir(): Promise<[string, string | null, RemoteEntry[]]> {
    return ["/home/me", "/home", [file("/home/me/app.conf"), file("/home/me/new.txt")]];
  }
  async sftpTransfers(): Promise<TransferJob[]> {
    return this.transfers.map(([direction, local_path = "", remote_path = ""], i) => ({
      id: `t${i}`,
      direction: direction as "upload",
      local_path,
      remote_path,
      bytes_transferred: 10,
      total_bytes: 10,
      state: this.outcome,
    }));
  }
  async sftpTransfer(
    _s: string,
    direction: "upload" | "download",
    local: string,
    remote: string,
  ): Promise<TransferJob> {
    this.transfers.push([direction, local, remote]);
    return (await this.sftpTransfers()).at(-1) as TransferJob;
  }
}

async function connected() {
  const user = userEvent.setup();
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await screen.findByRole("tab", { name: /prod-web/ });
  return { user, backend };
}
const lose = (backend: Backend, lost: boolean) =>
  act(() => backend.events[0]?.({ type: "closed", reason: "connection lost", lost }));

beforeEach(() => {
  localStorage.clear();
  wait.ms = 60_000;
});
afterEach(() => vi.restoreAllMocks());

describe("Reconnecting", () => {
  it("comes back in the same tab after a dropped connection", async () => {
    const { user, backend } = await connected();
    lose(backend, true);
    await user.click(await screen.findByRole("button", { name: "Try now" }));
    await waitFor(() => expect(screen.queryByText(/Connection lost|Reconnecting/)).toBeNull());
    expect(backend.events).toHaveLength(2);
    expect(screen.getAllByRole("tab", { name: /prod-web/ })).toHaveLength(1);
  });

  it("comes back without a click when the wait is over", async () => {
    const { backend } = await connected();
    wait.ms = 20;
    lose(backend, true);
    await waitFor(() => expect(backend.events).toHaveLength(2));
    await waitFor(() => expect(screen.queryByText(/Connection lost|Reconnecting/)).toBeNull());
  });

  it("stays closed after a normal logout", async () => {
    const { backend } = await connected();
    lose(backend, false);
    expect(await screen.findByRole("button", { name: "Reconnect" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop trying" })).toBeNull();
  });

  it("stops at a changed host key and asks", async () => {
    const { user, backend } = await connected();
    backend.connectBehavior = "mismatch";
    lose(backend, true);
    await user.click(await screen.findByRole("button", { name: "Try now" }));
    expect(await screen.findByText(/SHA256:NEWFINGERPRINT/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop trying" })).toBeNull();
    expect(backend.events).toHaveLength(2);
  });

  it("doesn't repeat a refused sign-in by itself, but does repeat a silent network", async () => {
    const { user, backend } = await connected();
    const connect = vi.spyOn(backend, "connectHost");
    const error = { status: "error", message: "no", needsUser: false } as const;
    connect.mockResolvedValueOnce(error).mockResolvedValue({ ...error, needsUser: true });
    lose(backend, true);
    await user.click(await screen.findByRole("button", { name: "Try now" }));
    // The network: it goes on trying.
    await user.click(await screen.findByRole("button", { name: "Try now" }));
    await waitFor(() => expect(connect).toHaveBeenCalledTimes(2));
    expect(await screen.findByRole("button", { name: "Reconnect" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop trying" })).toBeNull();
  });

  it("stops when told to", async () => {
    const { user, backend } = await connected();
    lose(backend, true);
    await user.click(await screen.findByRole("button", { name: "Stop trying" }));
    act(() => void window.dispatchEvent(new Event("online")));
    expect(await screen.findByRole("button", { name: "Reconnect" })).toBeInTheDocument();
    expect(backend.events).toHaveLength(1);
  });

  it("opens one connection when two things ask for it at once", async () => {
    const { backend } = await connected();
    lose(backend, true);
    await screen.findByRole("button", { name: "Try now" });
    await act(async () => {
      window.dispatchEvent(new Event("online"));
      window.dispatchEvent(new Event("online"));
    });
    await waitFor(() => expect(screen.queryByText(/Connection lost|Reconnecting/)).toBeNull());
    expect(backend.events).toHaveLength(2);
  });

  it("can be stopped while it is connecting", async () => {
    const { user, backend } = await connected();
    let finish = () => {};
    const connect = backend.connectHost.bind(backend);
    vi.spyOn(backend, "connectHost").mockImplementation(async (...args) => {
      await new Promise<void>((done) => {
        finish = done;
      });
      return connect(...args);
    });
    lose(backend, true);
    await user.click(await screen.findByRole("button", { name: "Try now" }));
    await user.click(await screen.findByRole("button", { name: "Stop trying" }));
    const closedBefore = backend.closed.length;
    await act(async () => finish());
    await waitFor(() => expect(backend.closed).toHaveLength(closedBefore + 1));
    expect(screen.getByRole("button", { name: "Reconnect" })).toBeInTheDocument();
  });
});

it("shows early output when React mounts the terminal twice, as in development", async () => {
  const write = vi.spyOn(Terminal.prototype, "write");
  const backend = new Backend();
  const connect = backend.connectHost.bind(backend);
  vi.spyOn(backend, "connectHost").mockImplementation(async (...args) => {
    args[3]({ type: "data", bytes: new TextEncoder().encode("welcome") });
    return connect(...args);
  });
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(
    <StrictMode>
      <App client={backend} />
    </StrictMode>,
  );
  await userEvent.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await waitFor(() => expect(write).toHaveBeenCalled());
  const terminals = new Set(write.mock.contexts);
  expect(terminals.size).toBe(2);
});

describe("The screen after a reconnect", () => {
  const lines = async (before: string, alternate: boolean) => {
    const term = new Terminal({ cols: 40, rows: 10, allowProposedApi: true });
    await new Promise<void>((done) => term.write(before, done));
    expect(term.buffer.active.type).toBe(alternate ? "alternate" : "normal");
    await new Promise<void>((done) => term.write(`${reconnectReset(alternate)}new`, done));
    const { active } = term.buffer;
    return Array.from({ length: active.cursorY + 1 }, (_, i) =>
      active.getLine(i)?.translateToString(true),
    );
  };

  it("continues below the old text instead of writing over it", async () => {
    expect(await lines("first line\r\nsecond line", false)).toEqual([
      "first line",
      "second line",
      "── reconnected ──",
      "new",
    ]);
  });

  it("leaves a full-screen program that died", async () => {
    expect(await lines("shell\x1b[?1049hvim", true)).toEqual(["shell", "── reconnected ──", "new"]);
  });
});

describe("The status light", () => {
  it("goes back to connected once the output stops", async () => {
    const { backend } = await connected();
    act(() => backend.events[0]?.({ type: "data", bytes: new TextEncoder().encode("hi") }));
    await screen.findByTitle(/output streaming.*rename/);
    await screen.findByTitle(/\(connected\).*rename/, undefined, { timeout: 4000 });
  });
});

describe("Workspaces", () => {
  it("saves the open sessions and opens them again", async () => {
    const { user, backend } = await connected();
    fireEvent.keyDown(window, { key: "P", ctrlKey: true, shiftKey: true });
    await user.type(await screen.findByRole("combobox"), "workspace");
    await user.keyboard("{Enter}");
    await user.type(await screen.findByLabelText("Name"), "Morning");
    await user.click(screen.getByRole("button", { name: "Save workspace" }));
    await user.click(screen.getByRole("button", { name: "Hosts" }));
    await user.click(await screen.findByRole("button", { name: "Open workspace Morning" }));
    await waitFor(() => expect(backend.events).toHaveLength(2));
  });
});

describe("Files", () => {
  async function files() {
    const ctx = await connected();
    const main = screen.getByRole("navigation", { name: "Main" });
    await ctx.user.click(within(main).getByRole("button", { name: "Files" }));
    const here = await screen.findByRole("region", { name: "This computer" });
    const there = await screen.findByRole("region", { name: "Server" });
    await within(here).findByText("new.txt");
    await within(there).findByText("logs");
    return { ...ctx, here, there };
  }

  it("uploads what is selected and shows the finished transfer", async () => {
    const { user, backend, here } = await files();
    await user.click(within(here).getByLabelText("Select new.txt"));
    await user.click(within(here).getByRole("button", { name: "Upload 1" }));
    expect(await screen.findByText("Uploaded new.txt")).toBeInTheDocument();
    expect(backend.transfers).toEqual([["upload", "/home/me/new.txt", "/srv/new.txt"]]);
    expect(await screen.findByText(/completed/)).toBeInTheDocument();
  });

  it("asks before replacing a file", async () => {
    const { user, backend, there } = await files();
    await user.click(within(there).getByLabelText("Select app.conf"));
    await user.click(within(there).getByRole("button", { name: "Download 1" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Replace “app.conf”?" });
    expect(backend.transfers).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Replace" }));
    await waitFor(() =>
      expect(backend.transfers).toEqual([["download", "/home/me/app.conf", "/srv/app.conf"]]),
    );
  });

  it("reports a failed transfer as failed", async () => {
    const { user, backend, here } = await files();
    backend.outcome = { state: "failed", message: "Permission denied" };
    await user.click(within(here).getByLabelText("Select new.txt"));
    await user.click(within(here).getByRole("button", { name: "Upload 1" }));
    expect(await screen.findByText("new.txt: Permission denied")).toBeInTheDocument();
    expect(screen.queryByText(/^Uploaded/)).toBeNull();
  });
});

describe("Custom environments", () => {
  it("can be created in the host editor and shown on the host", async () => {
    const user = userEvent.setup();
    const backend = new Backend();
    await backend.createVault("Work", "supersecretpass");
    await backend.importOpenSshDefaults();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Edit prod-web" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "New environment" }));
    await user.type(within(dialog).getByLabelText("Environment name"), "Homelab");
    await user.click(within(dialog).getByRole("button", { name: "Add environment" }));
    expect(within(dialog).getByRole("radio", { name: "Homelab" })).toBeChecked();
    await user.click(within(dialog).getByRole("button", { name: /^Save/ }));
    await waitFor(() => expect(backend.hosts[0]?.environment).toMatchObject({ name: "Homelab" }));
    expect((await screen.findAllByText("Homelab")).length).toBeGreaterThan(0);
  });
});
