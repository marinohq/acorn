import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { ActiveTunnel, ConnectResult } from "./types";

beforeEach(() => localStorage.clear());

class Backend extends MockBackend {
  sent: string[][] = [];
  n = 0;
  active: ActiveTunnel[] = [];
  placeholders: string[] = [];
  override async connectHost(...a: Parameters<MockBackend["connectHost"]>): Promise<ConnectResult> {
    const r = await super.connectHost(...a);
    return r.status === "connected" ? { ...r, sessionId: `sess-${++this.n}` } : r;
  }
  override async terminalWrite(id: string, data: Uint8Array) {
    this.sent.push([id, new TextDecoder().decode(data)]);
  }
  async listSnippets() {
    return [
      {
        id: "s1",
        revision: 1,
        label: "Restart",
        command: "systemctl restart web",
        description: null,
        tags: ["web"],
        autoExecute: true,
        placeholders: this.placeholders,
      },
    ];
  }
  async listTunnels() {
    return [
      {
        id: "t1",
        revision: 1,
        label: "remote",
        hostId: "h-imp-1",
        summary: "-R 127.0.0.1:1 -> 127.0.0.1:2",
        autoStart: false,
      },
    ];
  }
  async activeTunnels() {
    return this.active;
  }
  async startTunnel(tunnelId: string) {
    await new Promise((d) => setTimeout(d, 80));
    this.active = [{ tunnelId, boundAddr: null } as unknown as ActiveTunnel];
    return this.active[0] as ActiveTunnel;
  }
}

/** Adds a second host, so that a command can end up on the wrong one. */
function addOther(b: Backend) {
  b.hosts.push({
    ...(b.hosts[0] as (typeof b.hosts)[0]),
    id: "h-2",
    label: "other",
    hostname: "10.0.0.2",
    environment: "none",
  });
}

async function start(two = true) {
  const b = new Backend();
  await b.createVault("Work", "supersecretpass");
  await b.importOpenSshDefaults();
  if (two) addOther(b);
  const user = userEvent.setup();
  render(<App client={b} />);
  await screen.findByRole("button", { name: "Connect to prod-web" });
  return { b, user };
}
const page = (name: string) =>
  within(screen.getByRole("navigation", { name: "Main" })).getByRole("button", { name });
const tabs = () => screen.queryAllByRole("tab", { name: /prod-web/ });
const run = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(page("Hosts"));
  const pane = await screen.findByRole("region", { name: "Details of prod-web" });
  await user.click(await within(pane).findByRole("button", { name: /Restart/ }));
};

it("does not run a snippet again when Snippets is opened again", async () => {
  const { b, user } = await start();
  await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
  b.sent = [];
  await run(user);
  await waitFor(() => expect(b.sent).toHaveLength(1));
  await user.click(page("Hosts"));
  await user.click(page("Snippets"));
  await screen.findByRole("button", { name: /^Run/ });
  await new Promise((d) => setTimeout(d, 200));
  expect(b.sent).toHaveLength(1);
});

it("sends a host's snippet to the session in use, not the first one", async () => {
  const { b, user } = await start();
  await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
  await waitFor(() => expect(tabs()).toHaveLength(1));
  await user.click(screen.getAllByRole("button", { name: /split right/i })[0] as HTMLElement);
  await waitFor(() => expect(tabs()).toHaveLength(2));
  b.sent = [];
  await run(user);
  await waitFor(() => expect(b.sent).toHaveLength(1));
  expect(b.sent[0]?.[0]).toBe("sess-2");
});

it("shows a tunnel as running although connecting replaced the page", async () => {
  const { b, user } = await start(false);
  await user.click(page("Hosts"));
  const pane = () => screen.findByRole("region", { name: "Details of prod-web" });
  await user.click(
    await within(await pane()).findByRole("button", { name: "Connect and start remote" }),
  );
  await waitFor(() => expect(b.active).toHaveLength(1));
  await new Promise((d) => setTimeout(d, 2600));
  expect(within(await pane()).queryByRole("button", { name: "Stop remote" })).not.toBeNull();
});

it("never repeats a snippet on another server", async () => {
  const { b, user } = await start();
  await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
  await waitFor(() => expect(tabs().length).toBeGreaterThan(0));
  b.sent = [];
  await run(user);
  await waitFor(() => expect(b.sent).toHaveLength(1));
  await user.click(page("Hosts"));
  await user.click(screen.getByRole("button", { name: "Connect to other" }));
  await waitFor(() =>
    expect(screen.queryAllByRole("tab", { name: /other/ }).length).toBeGreaterThan(0),
  );
  await user.click(page("Snippets"));
  await screen.findByRole("button", { name: /^Run/ });
  await new Promise((d) => setTimeout(d, 200));
  expect(b.sent).toHaveLength(1);
});
