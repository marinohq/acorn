import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult, HostKeyIssue, TerminalEvent } from "./types";

/** Connections wait until `open` is called. */
class Backend extends MockBackend {
  closed: string[] = [];
  sent: string[][] = [];
  trusted: string[] = [];
  declined: string[] = [];
  gate: Promise<void> | null = null;
  open = () => {};
  /** Sent before the answer to `connectHost`. */
  early: TerminalEvent[] = [];
  answers: Record<string, ConnectResult> = {};
  connects: string[] = [];
  snippet = "echo hi";
  hold() {
    this.gate = new Promise((done) => {
      this.open = done;
    });
  }
  override async connectHost(...a: Parameters<MockBackend["connectHost"]>): Promise<ConnectResult> {
    this.connects.push(a[0]);
    const result = this.answers[a[0]] ?? (await super.connectHost(...a));
    await this.gate;
    for (const e of this.early) a[3](e);
    return result;
  }
  override async disconnectSession(id?: string) {
    if (id) this.closed.push(id);
  }
  override async terminalWrite(id: string, data: Uint8Array) {
    this.sent.push([id, new TextDecoder().decode(data)]);
  }
  override async trustHostKey(hostname?: string) {
    this.trusted.push(hostname ?? "");
    this.answers = {};
  }
  override async respondAuthPrompt(id: string, answers: string[] | null) {
    if (!answers) this.declined.push(id);
  }
  async listSnippets() {
    return [
      {
        id: "s1",
        revision: 1,
        label: "Restart",
        command: this.snippet,
        description: null,
        tags: [],
        autoExecute: true,
        placeholders: [],
      },
    ];
  }
}

async function start(change?: (b: Backend) => void) {
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  change?.(backend);
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("button", { name: "Connect to prod-web" });
  return { backend, user };
}
const connect = (name = "prod-web") => screen.getByRole("button", { name: `Connect to ${name}` });
const tabs = () => screen.queryAllByRole("tab", { name: /prod-web/ });
const page = (name: string) =>
  within(screen.getByRole("navigation", { name: "Main" })).getByRole("button", { name });
beforeEach(() => localStorage.clear());

it("a connection can be cancelled, and never comes back", async () => {
  const { backend, user } = await start();
  backend.hold();
  backend.early = [
    {
      type: "auth_prompt",
      prompt: {
        promptId: "p1",
        hostname: "h",
        port: 22,
        username: "u",
        isJumpHost: false,
        kind: "password",
        title: "",
        instructions: "",
        fields: [{ label: "Password", echo: false }],
        canSave: false,
        attempt: 1,
      },
    },
  ];
  await user.click(connect());
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(screen.queryByText("Reaching the server")).toBeNull();
  await act(async () => backend.open());
  await waitFor(() => expect(backend.closed).toHaveLength(1));
  expect(backend.declined, "nobody is there to answer").toEqual(["p1"]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(tabs()).toHaveLength(0);

  // And the same host can be tried again.
  backend.early = [];
  await user.click(page("Hosts"));
  await user.click(connect());
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
});

it("a connection that finishes after the vault was locked opens nothing (R7)", async () => {
  const { backend, user } = await start();
  backend.hold();
  await user.click(connect());
  fireEvent.keyDown(window, { key: "L", ctrlKey: true, shiftKey: true });
  const password = await screen.findByLabelText("Master password");
  await act(async () => backend.open());
  await waitFor(() => expect(backend.closed).toHaveLength(1));
  await user.type(password, "supersecretpass{Enter}");
  await screen.findByRole("navigation", { name: "Main" });
  expect(tabs()).toHaveLength(0);
  expect(screen.queryByText("Reaching the server")).toBeNull();
});

it("a shell that ends before its tab is there isn't shown as connected (R9)", async () => {
  const { user } = await start((b) => {
    b.early = [
      { type: "exit", code: 1 },
      { type: "closed", reason: "session ended", lost: false },
    ];
  });
  await user.click(connect());
  expect(await screen.findByRole("button", { name: "Reconnect" })).toBeInTheDocument();
  expect(screen.getByText(/exited with code 1/)).toBeInTheDocument();
});

it("asks about one host key after the other, and trusts each for its own host (R14)", async () => {
  const issue = (hostname: string): HostKeyIssue => ({
    kind: "unknown",
    hostname,
    port: 22,
    algorithm: "ssh-ed25519",
    fingerprint: `SHA256:${hostname}`,
    publicKey: hostname,
  });
  const { backend, user } = await start((b) => {
    const [first] = b.hosts;
    if (!first) throw new Error("no host");
    b.hosts.push({ ...first, id: "h-2", label: "second", hostname: "10.0.0.2" });
    b.answers = {
      [first.id]: { status: "host_key_issue", issue: issue(first.hostname) },
      "h-2": { status: "host_key_issue", issue: issue("10.0.0.2") },
    };
    b.hold();
  });
  await user.click(connect());
  await user.click(page("Hosts"));
  await user.click(connect("second"));
  await act(async () => backend.open());

  expect(await screen.findByText("SHA256:10.0.1.5")).toBeInTheDocument();
  expect(screen.queryByText("SHA256:10.0.0.2")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Trust and connect" }));
  expect(await screen.findByText("SHA256:10.0.0.2")).toBeInTheDocument();
  await waitFor(() => expect(backend.connects).toEqual(["h-imp-1", "h-2", "h-imp-1"]));
  await user.click(screen.getByRole("button", { name: "Trust and connect" }));
  await waitFor(() => expect(backend.connects.at(-1)).toBe("h-2"));
  expect(backend.trusted).toEqual(["10.0.1.5", "10.0.0.2"]);
});

async function openSnippets(user: ReturnType<typeof userEvent.setup>) {
  await user.click(page("Snippets"));
  return screen.findByRole("button", { name: /^Run/ });
}

it("a snippet goes to the terminal the page names, also while broadcasting (R8)", async () => {
  const { backend, user } = await start();
  await user.click(connect());
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
  await user.click(screen.getAllByRole("button", { name: /split right/i })[0] as HTMLElement);
  await waitFor(() => expect(tabs()).toHaveLength(2));
  await user.click(screen.getAllByRole("button", { name: /broadcast/i })[0] as HTMLElement);
  await user.click(await screen.findByRole("button", { name: "Broadcast" }));
  await screen.findByText(/Broadcasting keystrokes/);
  const run = await openSnippets(user);
  backend.sent = [];
  await user.click(run);
  await waitFor(() => expect(backend.sent).toHaveLength(1));
  expect(backend.sent[0]?.[1]).toBe("echo hi\n");
});

it("a dangerous snippet that runs at once asks first on production (R8)", async () => {
  const { backend, user } = await start((b) => {
    b.snippet = "rm -rf /srv/app";
  });
  await user.click(connect());
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
  const run = await openSnippets(user);
  backend.sent = [];
  await user.click(run);
  const ask = await screen.findByRole("alertdialog");
  expect(ask).toHaveTextContent("Deletes a folder with everything in it");
  await user.click(within(ask).getByRole("button", { name: "Cancel" }));
  expect(backend.sent).toHaveLength(0);
  expect(screen.queryByText(/^Sent/)).toBeNull();
  await user.click(run);
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Run it" }),
  );
  await waitFor(() => expect(backend.sent).toHaveLength(1));
});

it("a tab closed while its workspace is still opening leaves no empty panel (R15)", async () => {
  localStorage.setItem(
    "acorn.ui.v1",
    JSON.stringify({
      workspaces: [
        {
          id: "w1",
          name: "Pair",
          tabs: [{ hostId: "h-imp-1" }, { quickTarget: "root@b.lan" }],
          panes: { dir: "row", ratio: 0.5, a: 0, b: 1 },
        },
      ],
    }),
  );
  const { backend, user } = await start();
  let second = () => {};
  const quick = backend.quickConnect.bind(backend);
  backend.quickConnect = async (...a) => {
    await new Promise<void>((done) => {
      second = done;
    });
    return quick(...a);
  };
  await user.click(await screen.findByRole("button", { name: "Open workspace Pair" }));
  const [first] = await screen.findAllByRole("tab", { name: /prod-web/ });
  first?.focus();
  await user.keyboard("{Delete}");
  await waitFor(() => expect(tabs()).toHaveLength(0));
  await act(async () => second());
  expect((await screen.findAllByRole("tab", { name: /b\.lan/ })).length).toBeGreaterThan(0);
  expect(screen.queryByRole("separator", { name: /panels|panes|split/i })).toBeNull();
  expect(document.querySelector(".is-split")).toBeNull();
});

const slots = () => [...document.querySelectorAll<HTMLElement>(".slot:not([hidden])")];
const splitRight = () => screen.getAllByRole("button", { name: /split right/i })[0] as HTMLElement;

it("a split shows its panel at once, not only when the server has answered", async () => {
  const { backend, user } = await start();
  await user.click(connect());
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
  backend.hold();
  await user.click(splitRight());
  expect(slots()).toHaveLength(2);
  expect(screen.getByRole("status", { name: /Opening a session on prod-web/ })).toBeInTheDocument();
  expect(tabs(), "it is no session yet").toHaveLength(1);
  const before = slots().map((s) => [s.dataset.slot, s.getAttribute("style")]);
  await act(async () => backend.open());
  await waitFor(() => expect(tabs()).toHaveLength(2));
  expect(slots().map((s) => [s.dataset.slot, s.getAttribute("style")])).toEqual(before);
  expect(screen.queryByRole("status", { name: /Opening a session/ })).toBeNull();
});

it("a split can be called off while it opens, and one that fails takes its panel along", async () => {
  const { backend, user } = await start();
  await user.click(connect());
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
  backend.hold();
  await user.click(splitRight());
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(slots()).toHaveLength(1);
  await act(async () => backend.open());
  expect(tabs()).toHaveLength(1);
  backend.answers = { [backend.connects[0] as string]: { status: "error", message: "No route" } };
  await user.click(splitRight());
  await screen.findByText(/No route/);
  expect(slots()).toHaveLength(1);
  backend.answers = {};
  backend.hold();
  await user.click(splitRight());
  expect(slots(), "it can be tried again").toHaveLength(2);
  await act(async () => backend.open());
});
