// The map of the ways to all servers, and the line that shows where a connection broke.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { UI_PREFS_STORAGE_KEY } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult, HostSummary, TerminalEvent } from "./types";

class Backend extends MockBackend {
  answer: ConnectResult | null = null;
  before: TerminalEvent[] = [];
  gate: Promise<void> | null = null;
  send: (e: TerminalEvent) => void = () => {};
  override async connectHost(...a: Parameters<MockBackend["connectHost"]>): Promise<ConnectResult> {
    this.send = a[3];
    for (const e of this.before) a[3](e);
    await this.gate;
    return this.answer ?? super.connectHost(...a);
  }
}

beforeEach(() => localStorage.clear());

async function start(change: (hosts: HostSummary[], like: HostSummary) => void) {
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  const like = { ...(backend.hosts[0] as HostSummary), groupId: null, jumpHosts: [], tags: [] };
  backend.hosts.length = 0;
  change(backend.hosts, like);
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("navigation", { name: "Main" });
  await user.click(
    within(screen.getByRole("navigation", { name: "Main" })).getByRole("button", { name: "Hosts" }),
  );
  await screen.findByRole("region", { name: "Map" });
  return { backend, user };
}

const small = (hosts: HostSummary[], like: HostSummary) => {
  hosts.push(
    { ...like, id: "gate", label: "gate", hostname: "gate.lan" },
    { ...like, id: "db", label: "db", hostname: "db.lan", jumpHosts: ["gate"] },
  );
};
const prompt = (hostname: string, isJumpHost: boolean): TerminalEvent => ({
  type: "auth_prompt",
  prompt: {
    promptId: `p-${hostname}`,
    hostname,
    port: 22,
    username: "u",
    isJumpHost,
    kind: "password",
    title: "",
    instructions: "",
    fields: [{ label: "Password", echo: false }],
    canSave: false,
    attempt: 1,
  },
});
const map = () => screen.getByRole("region", { name: "Map" });
const connect = (name: string) => within(map()).getByRole("button", { name: `Connect to ${name}` });
const stop = (name: RegExp) => within(map()).getByRole("button", { name });
const faults = async () =>
  (
    await axe.run(document.body, { rules: { "color-contrast": { enabled: false } } })
  ).violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join()}`);

it("starts with the map, says every way in words and has no faults for a screen reader", async () => {
  await start(small);
  expect(screen.getByRole("radio", { name: "Map" })).toBeChecked();
  expect(stop(/^gate, through this server, 1 server$/)).toHaveAttribute("aria-expanded", "true");
  expect(
    within(screen.getByRole("list", { name: "Servers: gate" })).getAllByRole("button")[0],
  ).toBe(connect("db"));
  expect(connect("db")).toHaveAccessibleDescription(/through gate, never connected$/);
  for (const svg of map().querySelectorAll(".map-trunks, .map-fan"))
    expect(svg).toHaveAttribute("aria-hidden", "true");
  expect(await faults()).toEqual([]);
});

it("keeps the layout somebody had", async () => {
  localStorage.setItem(UI_PREFS_STORAGE_KEY, JSON.stringify({ recentHostIds: ["x"] }));
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(<App client={backend} />);
  await screen.findByRole("button", { name: "Connect to prod-web" });
  expect(screen.queryByRole("region", { name: "Map" })).toBeNull();
});

it("arrow keys walk the map and fold it", async () => {
  const { user } = await start(small);
  const gate = stop(/^gate, /);
  gate.focus();
  await user.keyboard("{ArrowDown}");
  expect(connect("db")).toHaveFocus();
  await user.keyboard("{ArrowDown}");
  expect(stop(/^Direct/)).toHaveFocus();
  await user.keyboard("{Home}");
  expect(gate).toHaveFocus();
  await user.keyboard("{ArrowRight}{ArrowLeft}");
  expect(gate, "from a server back to its stop").toHaveFocus();
  await user.keyboard("{ArrowLeft}");
  expect(gate).toHaveAttribute("aria-expanded", "false");
  expect(within(map()).queryByRole("button", { name: "Connect to db" })).toBeNull();
  await user.keyboard("{ArrowRight}");
  expect(connect("db")).toBeInTheDocument();
});

it("300 servers: folded ways, a few at a time, and the search finds any", async () => {
  const { user } = await start((hosts, like) => {
    for (let i = 0; i < 10; i++)
      hosts.push({ ...like, id: `g${i}`, label: `gate-${i}`, hostname: `g${i}.lan` });
    for (let i = 0; i < 290; i++)
      hosts.push({
        ...like,
        id: `s${i}`,
        label: `server-${i}`,
        hostname: `s${i}.lan`,
        jumpHosts: [`g${i % 10}`],
      });
  });
  const drawn = () => map().querySelectorAll(".host").length;
  expect(drawn()).toBe(0);
  await user.click(stop(/^gate-3, .*29 servers$/));
  expect(drawn()).toBe(8);
  expect(await faults()).toEqual([]);
  await user.click(within(map()).getByRole("button", { name: "Show 21 more" }));
  expect(drawn()).toBe(29);
  expect(map().querySelectorAll(".map-fan path"), "one line, not 29").toHaveLength(0);
  // At once, not letter by letter: every letter draws all of them again.
  fireEvent.change(screen.getByPlaceholderText(/Search hosts/), {
    target: { value: "server-187" },
  });
  await waitFor(() => expect(drawn()).toBe(1));
  expect(connect("server-187")).toBeInTheDocument();
  expect(within(map()).getAllByRole("button", { name: /through this server/ })).toHaveLength(1);
});

it("doesn't claim to know which stop failed", async () => {
  const { backend, user } = await start(small);
  backend.answer = { status: "error", message: "connection timed out" };
  await user.click(connect("db"));
  const why = await screen.findByRole("alert");
  expect(why).toHaveTextContent("Acorn can't tell at which stop");
  expect(document.querySelectorAll(".connect .leg-unsure")).toHaveLength(2);
  expect(document.querySelector(".connect .leg-gap")).toBeNull();
  expect(await faults()).toEqual([]);
});

it("shows how far it got when a stop asked something", async () => {
  const { backend, user } = await start(small);
  let go = () => {};
  backend.gate = new Promise((done) => {
    go = done;
  });
  backend.before = [prompt("gate.lan", true)];
  backend.answer = { status: "error", message: "connection timed out" };
  await user.click(connect("db"));
  await waitFor(() => expect(document.querySelectorAll(".connect .leg-done")).toHaveLength(1));
  await act(async () => go());
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /^gate answered\. It stopped there or/,
  );

  // Only the server itself says that it is no jump host, so everything before it answered.
  backend.before = [prompt("db.lan", false)];
  backend.answer = { status: "error", message: "authentication failed" };
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent("gate answered. It stopped at db."),
  );
  expect(document.querySelectorAll(".connect .leg-gap")).toHaveLength(1);
});

it("a dropped connection shows the way over its terminal, a shell that ended doesn't", async () => {
  const { backend, user } = await start(small);
  await user.click(connect("db"));
  await waitFor(() => expect(screen.getAllByRole("tab", { name: /db/ }).length).toBeGreaterThan(0));
  await act(async () => backend.send({ type: "closed", reason: "ended", lost: false }));
  await screen.findByRole("button", { name: "Reconnect" });
  expect(document.querySelector(".trip")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Reconnect" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Reconnect" })).toBeNull());
  backend.answer = { status: "error", message: "connection timed out", failedStop: 1 };
  await act(async () => backend.send({ type: "closed", reason: "reset", lost: true }));
  await waitFor(() => expect(document.querySelector(".trip")).not.toBeNull());
  expect(document.querySelector(".trip")).toHaveTextContent("The connection was lost.");
  expect(document.querySelector(".trip .leg-gap"), "nobody knows where").toBeNull();
  await user.click(await screen.findByRole("button", { name: "Try now" }));
  await waitFor(() =>
    expect(document.querySelector(".trip")).toHaveTextContent("gate answered. It stopped at db."),
  );
  // The map says it in words too.
  fireEvent.click(
    within(screen.getByRole("navigation", { name: "Main" })).getByRole("button", { name: "Hosts" }),
  );
  await screen.findByRole("region", { name: "Map" });
  expect(connect("db")).toHaveTextContent("Disconnected");
});
