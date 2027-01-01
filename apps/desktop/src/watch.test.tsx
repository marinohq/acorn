// The layout Watch: sessions sorted by what needs you, and the way above a terminal.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { WayLine } from "./components/WayLine";
import { PRESETS } from "./lib/layout";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult, TerminalEvent } from "./types";

class Backend extends MockBackend {
  /** One for each connection, in order. */
  sends: ((text: string) => void)[] = [];
  close: () => void = () => {};
  override async connectHost(...a: Parameters<MockBackend["connectHost"]>): Promise<ConnectResult> {
    const on = a[3];
    this.sends.push((text) =>
      on({ type: "data", bytes: new TextEncoder().encode(text) } as TerminalEvent),
    );
    this.close = () => on({ type: "closed", reason: "reset", lost: true });
    return super.connectHost(...a);
  }
}
const START = "\x1b]133;A\x07$ \x1b]133;C\x07";
const FAILS = `${START}\x1b]133;D;3\x07`;
/** Nothing shows that something didn't happen. Too short a wait can't make this fail. */
const aWhile = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));

let inFront = true;
beforeEach(() => {
  localStorage.clear();
  inFront = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => inFront);
});
afterEach(() => vi.restoreAllMocks());

async function watch(more: object = {}) {
  const layout = { ...PRESETS.find((p) => p.id === "watch")?.is, ...more };
  localStorage.setItem("acorn.ui.v1", JSON.stringify({ layout }));
  const backend = new Backend();
  await backend.createVault("Lab", "my-passphrase-123");
  for (const label of ["web", "nas"])
    await backend.saveHost({
      label,
      hostname: `${label}.example`,
      port: 22,
      username: "me",
      environment: label === "web" ? "prod" : "none",
      tags: [],
      groupId: null,
      credentialId: null,
      notes: null,
    });
  const user = userEvent.setup();
  const view = render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: /^Connect to web/ }));
  await part("Quiet");
  const send = (text: string, at = 0) => act(async () => backend.sends[at]?.(text));
  const toStart = () => user.click(screen.getByRole("button", { name: "Start" }));
  return { user, backend, send, toStart, ...view };
}
const part = (name: string) => screen.findByRole("tablist", { name });
const noPart = (name: string) =>
  waitFor(() => expect(screen.queryByRole("tablist", { name })).toBeNull());

describe("Watch", () => {
  it("lists sessions by what they want, and every server below", async () => {
    const { user, container } = await watch();
    const quiet = await part("Quiet");
    const tab = within(quiet).getByRole("tab", { name: "web prod Connected" });
    expect(tab).toHaveAttribute("aria-selected", "true");
    expect(tab.title).toMatch(/^web \(prod\): Connected\./);
    expect(screen.queryByRole("tablist", { name: "Sessions on web" })).toBeNull();
    expect(screen.getByRole("button", { name: "Open nas" })).toBeInTheDocument();
    expect((await axe.run(container)).violations).toEqual([]);
    tab.focus();
    await user.keyboard("{Delete}");
    await noPart("Quiet");
    expect(document.body).not.toHaveFocus();
  });

  it("gives the keyboard back when the session in front is chosen again", async () => {
    const { user, container } = await watch();
    const row = within(await part("Quiet")).getByRole("tab");
    await waitFor(() =>
      expect(container.querySelector("textarea.xterm-helper-textarea")).not.toBeNull(),
    );
    await user.click(row);
    await waitFor(() => expect(row).not.toHaveFocus());
  });

  it("calls for a command that failed out of sight, until somebody looks", async () => {
    const { user, container, send, toStart } = await watch();
    await send(FAILS);
    await aWhile(400);
    expect(screen.queryByRole("tablist", { name: "Needs you" }), "it was seen").toBeNull();
    await toStart();
    await send(FAILS);
    const needs = await part("Needs you");
    expect(screen.getAllByText("1 session needs you").length).toBeGreaterThan(1);
    const card = screen.getByRole("button", { name: /^web, prod, Needs you, .*exit code 3/ });
    expect(card).toBeInTheDocument();
    await user.click(within(needs).getByRole("tab"));
    // The row stays under the pointer until that has left.
    fireEvent.pointerLeave(container.querySelector(".tree-list") as Element);
    await part("Quiet");
    await noPart("Needs you");
  });

  it("doesn't call for a bell in a panel that is on screen, focused or not", async () => {
    const { user, backend, send } = await watch();
    await user.click(screen.getByRole("button", { name: "Split right" }));
    await waitFor(() => expect(backend.sends).toHaveLength(2));
    await waitFor(async () =>
      expect(within(await part("Quiet")).getAllByRole("tab")).toHaveLength(2),
    );
    await send("\x07", 0);
    await send("\x07", 1);
    await aWhile(300);
    expect(screen.queryByRole("tablist", { name: "Needs you" })).toBeNull();
    // In the background, a bell counts, also that of the focused panel. It is over for every panel
    // once the window is back.
    for (const at of [0, 1]) {
      inFront = false;
      await send("\x07", at);
      await part("Needs you");
      inFront = true;
      fireEvent.focus(window);
      await noPart("Needs you");
    }
  });

  it("knows that nothing runs any more when the connection is lost, and after it is back", async () => {
    const { user, backend, send } = await watch();
    await send(START);
    await part("Running");
    await act(async () => backend.close());
    // Read only after the end, as when both arrive together.
    await send(START);
    await noPart("Running");
    await part("Needs you");
    await user.click(await screen.findByRole("button", { name: /^(Reconnect|Try now)$/ }));
    await part("Quiet");
    await aWhile(2_500);
    expect(screen.queryByRole("tablist", { name: "Running" })).toBeNull();
  });

  it.each([
    ["the sidebar", ".tree-list"],
    ["the start page", ".home-list"],
  ])("moves no row while the pointer is over %s", async (_, where) => {
    const { backend, user, send, toStart, container } = await watch();
    await user.click(screen.getByRole("button", { name: "Open nas" }));
    await user.click(await screen.findByRole("button", { name: /^Connect/ }));
    await waitFor(() => expect(backend.sends).toHaveLength(2));
    await toStart();
    const list = container.querySelector(where) as HTMLElement;
    const rows = () =>
      [...list.querySelectorAll("[data-tab-id]")].map((r) => r.textContent?.slice(0, 3));
    const before = rows();
    expect(before).toHaveLength(2);
    const last = before[1] === "nas" ? 1 : 0;
    fireEvent.pointerMove(list);
    await send(FAILS, last);
    await waitFor(() => expect(list).toHaveTextContent("exit code 3"));
    expect(rows()).toEqual(before);
    // Places wait, words don't.
    const said = screen.getAllByText("1 session needs you");
    expect(said.some((e) => e.getAttribute("role") === "status")).toBe(true);
    fireEvent.pointerLeave(list);
    await waitFor(() => expect(rows()).toEqual([...before].reverse()));
  });

  it("finds sessions, and folds their parts", async () => {
    const { user } = await watch();
    await part("Quiet");
    const find = screen.getByRole("searchbox", { name: "Filter servers" });
    await user.type(find, "nas");
    await noPart("Quiet");
    await user.clear(find);
    await user.type(find, "web");
    await part("Quiet");
    await user.clear(find);
    await user.click(screen.getByRole("button", { name: /^Quiet/ }));
    await noPart("Quiet");
  });
});

describe("the way above a terminal", () => {
  const stops = [{ label: "gate" }, { label: "db" }];
  const legs = () =>
    [...document.querySelectorAll("[data-leg]")].map((l) => l.getAttribute("data-leg"));

  it("says in words and signs where it broke, and that an ended session is over", () => {
    const { rerender } = render(<WayLine stops={stops} ended={false} address="me@db" />);
    expect(screen.getByRole("list", { name: "The way here, connected" })).toHaveAttribute(
      "title",
      "This computer → gate → db (me@db)",
    );
    expect(legs()).toEqual(["done", "done"]);
    rerender(<WayLine stops={stops} ended />);
    screen.getByRole("list", { name: "The way here, session ended" });
    expect(legs()).toEqual(["unsure", "unsure"]);
    rerender(<WayLine stops={stops} ended broken={{ at: 1, answered: 1 }} />);
    expect(screen.getByRole("list")).toHaveAccessibleName(/gate answered\. It stopped at db/);
    expect(screen.getAllByRole("listitem")[2]).toHaveTextContent("db (stopped here)");
  });

  it("isn't drawn on Details, which has the address", async () => {
    const { user } = await watch({ way: true });
    await screen.findByRole("list", { name: "The way here, connected" });
    await user.click(screen.getByRole("button", { name: "Details" }));
    await waitFor(() => expect(screen.queryByRole("list", { name: /^The way here/ })).toBeNull());
  });
});
