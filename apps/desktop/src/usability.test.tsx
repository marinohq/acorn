import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Terminal } from "@xterm/xterm";
import axe from "axe-core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { toXtermTheme } from "./components/TerminalTab";
import { SETTINGS_STORAGE_KEY } from "./lib/settings";
import { matchShortcut } from "./lib/shortcuts";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult, SnippetSummary } from "./types";

async function unlockedBackend(): Promise<MockBackend> {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  return backend;
}

function pasteInto(el: Element, text: string) {
  const ev = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(ev, "clipboardData", {
    value: { getData: (type: string) => (type === "text/plain" || type === "text" ? text : "") },
  });
  el.dispatchEvent(ev);
  return ev;
}

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("Keyboard shortcuts never steal shell keys", () => {
  it("does not swallow Ctrl+D (EOF) or Ctrl+K (kill-line)", async () => {
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });

    const ctrlD = new KeyboardEvent("keydown", { key: "d", ctrlKey: true, cancelable: true });
    window.dispatchEvent(ctrlD);
    expect(ctrlD.defaultPrevented).toBe(false);

    // Ctrl+K typed inside a terminal must reach the shell.
    const fakeTerm = document.createElement("div");
    fakeTerm.className = "xterm";
    const inner = document.createElement("textarea");
    fakeTerm.appendChild(inner);
    document.body.appendChild(fakeTerm);
    const ctrlK = new KeyboardEvent("keydown", {
      key: "k",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    inner.dispatchEvent(ctrlK);
    expect(ctrlK.defaultPrevented).toBe(false);
    expect(screen.queryByRole("dialog", { name: "Command palette" })).not.toBeInTheDocument();
    fakeTerm.remove();

    // Ctrl+2 (NUL / set-mark) and Ctrl+3 (ESC) are real keys inside a terminal.
    for (const key of ["2", "3"]) {
      const inside = new KeyboardEvent("keydown", { key, ctrlKey: true, cancelable: true });
      expect(matchShortcut(inside, false)).not.toBeNull();
      Object.defineProperty(inside, "target", { value: inner });
      expect(matchShortcut(inside, false)).toBeNull();
    }
  });

  it("opens the command palette with Ctrl+Shift+P and navigates with arrow keys", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    backend.hosts.push({
      id: "h-2",
      revision: 1,
      label: "lab-box",
      hostname: "10.0.0.2",
      port: 22,
      username: "me",
      groupId: null,
      tags: [],
      environment: "dev",
      credentialId: null,
      notes: null,
    });
    render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });
    // Shortcuts attach in an effect after the list renders; let it run first.
    await act(async () => {});

    act(() => {
      window.dispatchEvent(
        new KeyboardEvent("keydown", { key: "P", ctrlKey: true, shiftKey: true, cancelable: true }),
      );
    });
    const dialog = await screen.findByRole("dialog", { name: "Command palette" });
    const input = within(dialog).getByRole("combobox");
    await user.type(input, "box");
    await user.keyboard("{Enter}");
    await screen.findByRole("tab", { name: /lab-box/ });
  });
});

describe("Settings", () => {
  it("persists appearance settings across restarts without storing secrets", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    const { unmount } = render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });

    await user.click(screen.getByRole("button", { name: "Appearance" }));
    await user.click(await screen.findByRole("tab", { name: "Terminal" }));
    const size = await screen.findByLabelText(/Font size/);
    fireEvent.change(size, { target: { value: "17" } });

    const stored = JSON.parse(localStorage.getItem(SETTINGS_STORAGE_KEY) ?? "{}");
    expect(stored.fontSize).toBe(17);
    expect(JSON.stringify(stored)).not.toMatch(/supersecretpass/);
    unmount();

    render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });
    await user.click(screen.getByRole("button", { name: "Appearance" }));
    await user.click(await screen.findByRole("tab", { name: "Terminal" }));
    expect(await screen.findByLabelText(/Font size/)).toHaveValue("17");
  });
});

describe("Hosts", () => {
  it("asks for confirmation before deleting a host", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });

    await user.click(screen.getByRole("button", { name: "Edit prod-web" }));
    await user.click(await screen.findByRole("button", { name: "Delete host" }));
    const confirm = await screen.findByRole("alertdialog", { name: /Delete prod-web/ });
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(backend.hosts).toHaveLength(1);

    await user.click(screen.getByRole("button", { name: "Delete host" }));
    const again = await screen.findByRole("alertdialog", { name: /Delete prod-web/ });
    await user.click(within(again).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(backend.hosts).toHaveLength(0));
  });

  it("shows a connecting state and ignores double clicks", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => {
      release = r;
    });
    const original = backend.connectHost.bind(backend);
    const spy = vi.fn(async (...args: Parameters<BackendClient["connectHost"]>) => {
      await gate;
      return original(...args);
    });
    backend.connectHost = spy;
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    // Connecting shows the timeline right away, with live progress.
    const card = await screen.findByRole("region", { name: "Connecting to prod-web" });
    expect(card).toHaveAttribute("aria-busy", "true");
    expect(within(card).getByText("Reaching the server")).toBeInTheDocument();
    // Going back to the list and clicking again does not start a second connection.
    await user.click(screen.getByRole("button", { name: "Hosts" }));
    const btn = await screen.findByRole("button", { name: "Connect to prod-web" });
    expect(btn).toHaveAttribute("aria-busy", "true");
    await user.click(btn);
    release();
    await screen.findByRole("tab", { name: /prod-web/ });
    expect(spy).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("region", { name: "Connecting to prod-web" })).toBeNull();
    // A short receipt says how long sign-in took.
    expect(await screen.findByText(/Signed in/)).toBeInTheDocument();
  });

  it("does not steal focus from an open palette when a connection finishes", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => {
      release = r;
    });
    const original = backend.connectHost.bind(backend);
    backend.connectHost = async (...args: Parameters<BackendClient["connectHost"]>) => {
      await gate;
      return original(...args);
    };
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await screen.findByRole("region", { name: "Connecting to prod-web" });
    await user.keyboard("{Control>}{Shift>}P{/Shift}{/Control}");
    const input = await screen.findByRole("combobox", { name: "Search hosts and commands" });
    expect(input).toHaveFocus();
    // jsdom can't move focus into xterm, so watch for the attempt itself.
    const focusSpy = vi.spyOn(Terminal.prototype, "focus");
    release();
    await screen.findByRole("tab", { name: /prod-web/ });
    await new Promise((r) => setTimeout(r, 50));
    expect(focusSpy).not.toHaveBeenCalled();
    expect(input).toHaveFocus();
  });

  it("keeps a failed connection on screen with the reason and a retry", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    const spy = vi.fn(async () => ({ status: "error" as const, message: "Connection refused" }));
    backend.connectHost = spy;
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    const card = await screen.findByRole("region", { name: "Connecting to prod-web" });
    await within(card).findByText("Connection refused");
    expect(card).toHaveAttribute("aria-busy", "false");
    await user.click(within(card).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(spy).toHaveBeenCalledTimes(2));
    await user.click(
      within(await screen.findByRole("region", { name: "Connecting to prod-web" })).getByRole(
        "button",
        { name: "Close" },
      ),
    );
    expect(screen.queryByRole("region", { name: "Connecting to prod-web" })).toBeNull();
  });
});

describe("Tabs", () => {
  async function twoTabs(user: ReturnType<typeof userEvent.setup>) {
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await screen.findByRole("tab", { name: /prod-web/ });
    await user.click(screen.getByRole("button", { name: "Hosts" }));
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await waitFor(() => expect(screen.getAllByRole("tab")).toHaveLength(2));
    return backend;
  }

  it("renames a tab with a double click, and Escape cancels", async () => {
    const user = userEvent.setup();
    await twoTabs(user);
    const [first] = screen.getAllByRole("tab");
    await user.dblClick(first);
    const box = await screen.findByRole("textbox", { name: "Tab name" });
    await user.clear(box);
    await user.type(box, "deploy watch{Enter}");
    expect(screen.getAllByRole("tab")[0]).toHaveTextContent("deploy watch");

    await user.dblClick(screen.getAllByRole("tab")[0]);
    await user.type(screen.getByRole("textbox", { name: "Tab name" }), " nope{Escape}");
    expect(screen.getAllByRole("tab")[0]).toHaveTextContent("deploy watch");
    expect(screen.queryByRole("textbox", { name: "Tab name" })).toBeNull();
  });

  it("keeps the name box when the terminal gets ready a moment later", async () => {
    const user = userEvent.setup();
    await twoTabs(user);
    const late: FrameRequestCallback[] = [];
    const frame = vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => late.push(f));
    try {
      await user.dblClick(screen.getAllByRole("tab")[0]);
      act(() => {
        for (const f of late.splice(0)) f(0);
      });
      expect(screen.getByRole("textbox", { name: "Tab name" })).toHaveFocus();
    } finally {
      frame.mockRestore();
    }
  });

  it("moves a tab with Alt+Shift+Arrow, the keyboard twin of dragging", async () => {
    tabsOnTop();
    const user = userEvent.setup();
    await twoTabs(user);
    const [first] = screen.getAllByRole("tab");
    await user.dblClick(first);
    await user.type(screen.getByRole("textbox", { name: "Tab name" }), " A{Enter}");
    const a = screen.getAllByRole("tab")[0];
    a.focus();
    await user.keyboard("{Alt>}{Shift>}{ArrowRight}{/Shift}{/Alt}");
    const order = screen.getAllByRole("tab").map((t) => t.textContent);
    expect(order[1]).toContain("prod-web A");
    expect(document.activeElement).toBe(screen.getAllByRole("tab")[1]);
  });
});

/** Open sessions as a strip of tabs instead of under their server. */
function tabsOnTop() {
  localStorage.setItem("acorn.ui.v1", JSON.stringify({ layout: { sessions: "tabs" } }));
}

describe("Living host rows", () => {
  it("shows when a host was last connected", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    const row = (await screen.findByRole("button", { name: "Connect to prod-web" })).closest("li");
    expect(row).toHaveTextContent("Never connected");
    await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
    await screen.findByRole("tab", { name: /prod-web/ });
    await user.click(screen.getByRole("button", { name: "Hosts" }));
    const again = (await screen.findByRole("button", { name: "Connect to prod-web" })).closest(
      "li",
    );
    // An open session says so; the time shows once it is closed.
    expect(again).toHaveTextContent("Open");
  });

  it("colours a host's row and tab with a colour picked in the editor", async () => {
    tabsOnTop();
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Edit prod-web" }));
    const colours = screen.getByRole("radiogroup", { name: "Colour" });
    await user.click(within(colours).getByRole("radio", { name: "Blue" }));
    await user.click(screen.getByRole("button", { name: "Save host" }));
    const row = (await screen.findByRole("button", { name: "Connect to prod-web" })).closest("li");
    await waitFor(() => expect(row).toHaveAttribute("data-color", "blue"));
    await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
    const tab = await screen.findByRole("tab", { name: /prod-web/ });
    expect(tab.closest(".tab")).toHaveAttribute("data-color", "blue");
  });
});

describe("Honest settings", () => {
  it("saves the Mosh switch, and says when a session uses SSH after all", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Edit prod-web" }));
    await user.click(screen.getByRole("checkbox", { name: /Use Mosh/ }));
    await user.click(screen.getByRole("button", { name: /^Save/ }));
    await waitFor(() => expect(backend.hosts[0]?.preferMosh).toBe(true));

    const connect = backend.connectHost.bind(backend);
    backend.connectHost = async (...args) => ({
      ...((await connect(...args)) as Extract<ConnectResult, { status: "connected" }>),
      mosh: false,
      notice: "mosh-server isn't installed on this server, so this session uses SSH.",
    });
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    expect(await screen.findByText(/this session uses SSH/)).toBeInTheDocument();
  });
});

describe("Split panes", () => {
  it("puts a session that finishes after a split into the split's second pane", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    for (const label of ["alpha", "beta", "gamma"]) {
      await backend.saveHost({
        label,
        hostname: `${label}.lan`,
        port: 22,
        username: "dev",
        groupId: null,
        tags: [],
        environment: "dev",
        credentialId: null,
        notes: null,
      });
    }
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => {
      release = r;
    });
    const original = backend.connectHost.bind(backend);
    backend.connectHost = async (...args: Parameters<BackendClient["connectHost"]>) => {
      if (backend.hosts.find((h) => h.id === args[0])?.label === "gamma") await gate;
      return original(...args);
    };
    render(<App client={backend} />);
    await screen.findByRole("button", { name: "Connect to alpha" });
    for (const label of ["alpha", "beta"]) {
      await user.click(screen.getByRole("button", { name: "Hosts" }));
      await user.click(await screen.findByRole("button", { name: `Connect to ${label}` }));
      await screen.findByRole("tab", { name: new RegExp(label) });
    }
    await user.click(screen.getByRole("button", { name: "Hosts" }));
    await user.click(await screen.findByRole("button", { name: "Connect to gamma" }));
    await screen.findByRole("region", { name: "Connecting to gamma" });
    await user.click(screen.getByRole("button", { name: "Split right" }));
    release();
    await screen.findByRole("tab", { name: /gamma/ });
    const visible = (name: string) => {
      const pane = document.querySelector(`section[aria-label="Terminal ${name}"]`);
      return !!pane && !pane.closest(".slot")?.hasAttribute("hidden");
    };
    await waitFor(() => expect(visible("gamma")).toBe(true));
    expect(visible("beta")).toBe(true);
    expect(visible("alpha")).toBe(false);
  });
});

describe("Panels", () => {
  async function three() {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    for (const [label, environment] of [
      ["alpha", "dev"],
      ["beta", "dev"],
      ["gamma", "prod"],
    ] as const) {
      await backend.saveHost({
        label,
        hostname: `${label}.lan`,
        port: 22,
        username: "dev",
        groupId: null,
        tags: [],
        environment,
        credentialId: null,
        notes: null,
      });
    }
    render(<App client={backend} />);
    for (const label of ["alpha", "beta", "gamma"]) {
      await user.click(await screen.findByRole("button", { name: "Hosts" }));
      await user.click(await screen.findByRole("button", { name: `Connect to ${label}` }));
      await screen.findByRole("tab", { name: new RegExp(label) });
    }
    const shown = () =>
      ["alpha", "beta", "gamma"].filter((n) => {
        const slot = document
          .querySelector(`section[aria-label="Terminal ${n}"]`)
          ?.closest<HTMLElement>(".slot");
        return !!slot && !slot.hidden;
      });
    await waitFor(() => expect(shown()).toEqual(["gamma"]));
    const panel = async (item: string) => {
      await user.click(screen.getByRole("button", { name: "Panels" }));
      await user.click(screen.getByRole("menuitem", { name: item }));
    };
    return { user, backend, shown, panel };
  }

  it("shows three sessions at once, zooms one, and hides one without closing it", async () => {
    const { user, shown, panel } = await three();
    await user.click(screen.getByRole("button", { name: "Split right" }));
    await user.click(screen.getByRole("button", { name: "Split down" }));
    expect(shown()).toEqual(["alpha", "beta", "gamma"]);
    expect(screen.getAllByRole("separator", { name: "Resize panels" })).toHaveLength(2);

    await panel("Zoom this panel");
    expect(shown()).toEqual(["alpha"]);
    fireEvent.keyDown(window, { key: "}", code: "BracketRight", ctrlKey: true, shiftKey: true });
    expect(shown()).toEqual(["gamma"]);
    fireEvent.keyDown(window, { key: "Enter", ctrlKey: true, shiftKey: true });
    expect(shown()).toHaveLength(3);

    await panel("Hide this panel");
    expect(shown()).toEqual(["alpha", "beta"]);
    expect(screen.getByRole("tab", { name: /gamma/ })).toBeInTheDocument();
  });

  it("stops broadcasting before another session can join", async () => {
    const { user, backend, shown, panel } = await three();
    await user.click(screen.getByRole("button", { name: "Split right" }));
    await user.click(screen.getByRole("button", { name: "Split down" }));
    fireEvent.keyDown(window, { key: "}", code: "BracketRight", ctrlKey: true, shiftKey: true });
    await panel("Hide this panel");
    expect(shown()).toEqual(["alpha", "beta"]);
    await user.click(screen.getByRole("button", { name: "Broadcast input to all panels" }));
    const write = vi.spyOn(backend, "terminalWrite");
    expect(await screen.findByText(/Broadcasting keystrokes to 2 panels/)).toBeInTheDocument();

    // gamma is a production host, and nobody confirmed typing into it.
    await user.click(screen.getByRole("button", { name: "Split right" }));
    expect(shown()).toHaveLength(3);
    expect(screen.queryByText(/Broadcasting keystrokes/)).toBeNull();
    expect(await screen.findByText(/Stopped broadcasting/)).toBeInTheDocument();
    expect(write).not.toHaveBeenCalled();
  });

  it("opens a workspace with its panels where they were", async () => {
    const { user, shown } = await three();
    await user.click(screen.getByRole("button", { name: "Split right" }));
    await user.click(screen.getByRole("button", { name: "Split down" }));
    fireEvent.keyDown(window, { key: "P", ctrlKey: true, shiftKey: true });
    await user.type(await screen.findByRole("combobox"), "as a workspace");
    await user.keyboard("{Enter}");
    await user.type(await screen.findByLabelText("Name"), "Trio");
    await user.click(screen.getByRole("button", { name: "Save workspace" }));
    for (let i = 0; i < 3; i++)
      fireEvent.keyDown(window, { key: "W", ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(screen.queryByRole("tab")).toBeNull());
    await user.click(await screen.findByRole("button", { name: "Hosts" }));
    await user.click(await screen.findByRole("button", { name: "Open workspace Trio" }));
    await waitFor(() => expect(shown()).toEqual(["alpha", "beta", "gamma"]));
    const at = (n: string) =>
      document.querySelector(`section[aria-label="Terminal ${n}"]`)?.closest<HTMLElement>(".slot")
        ?.style.cssText;
    expect(at("gamma")).toContain("height: 100%");
    expect(at("alpha")).toContain("height: 50%");
  });
});

describe("Terminal safety", () => {
  it("guards native multi-line paste into prod terminals, not just the toolbar button", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    const pane = await screen.findByRole("region", { name: "Terminal prod-web" });
    const host = pane.querySelector(".terminal-host");
    expect(host).not.toBeNull();

    const ev = pasteInto(host as Element, "rm -rf /tmp/a\nrm -rf /tmp/b");
    expect(ev.defaultPrevented).toBe(true);
    const guard = await screen.findByRole("alertdialog", { name: /Confirm multi-line paste/ });
    expect(backend.writes.some((w) => w.text.includes("rm -rf"))).toBe(false);

    await user.click(within(guard).getByRole("button", { name: "Paste anyway" }));
    expect(backend.writes.some((w) => w.text.includes("rm -rf /tmp/b"))).toBe(true);
  });
  it("paints the terminal padding with the terminal background (no inset box in light mode)", async () => {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ theme: "light" }));
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    const pane = await screen.findByRole("region", { name: "Terminal prod-web" });
    const host = pane.querySelector<HTMLElement>(".terminal-host");
    expect(host?.style.getPropertyValue("--term-bg")).toBe(toXtermTheme(null, "light").background);
  });
});

describe("Snippets", () => {
  it("fills {{placeholders}} with an in-app form instead of window.prompt", async () => {
    const user = userEvent.setup();
    const backend = await unlockedBackend();
    const promptSpy = vi.spyOn(window, "prompt");
    const snippets: SnippetSummary[] = [
      {
        id: "s1",
        revision: 1,
        label: "Tail logs",
        command: "journalctl -u {{service}} -f",
        description: null,
        tags: [],
        autoExecute: true,
        placeholders: ["service"],
      },
    ];
    const client: BackendClient = Object.assign(backend, {
      listSnippets: async () => snippets,
      renderSnippet: async (_id: string, values: Record<string, string>) =>
        `journalctl -u ${values.service} -f`,
    });
    const { container } = render(<App client={client} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await screen.findByRole("tab", { name: /prod-web/ });

    await user.click(screen.getByRole("button", { name: "Snippets" }));
    const pane = await screen.findByRole("region", { name: "Tail logs" });
    await user.type(within(pane).getByLabelText("service"), "nginx");
    expect(pane).toHaveTextContent("journalctl -u nginx -f");
    await user.click(within(pane).getByRole("button", { name: "Run in prod-web" }));

    await waitFor(() =>
      expect(backend.writes.some((w) => w.text === "journalctl -u nginx -f\n")).toBe(true),
    );
    expect(promptSpy).not.toHaveBeenCalled();
    expect((await axe.run(container)).violations).toHaveLength(0);
  });
});
