import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { ConnectTimeline } from "./components/ConnectTimeline";
import { worthAnotherAddress } from "./lib/connectAdvice";
import { MockBackend } from "./test/mockBackend";
import type { HostSummary } from "./types";

beforeEach(() => localStorage.clear());

async function start(labels: string[], change: Partial<HostSummary> = {}) {
  const backend = new MockBackend();
  await backend.createVault("Home", "supersecretpass");
  for (const label of labels)
    await backend.saveHost({
      label,
      hostname: `${label}.lan`,
      port: 22,
      username: "root",
      tags: [],
      ...change,
    } as never);
  const connect = vi.spyOn(backend, "connectHost");
  render(<App client={backend} />);
  const user = userEvent.setup();
  const nav = await screen.findByRole("navigation", { name: "Main" });
  await user.click(within(nav).getByRole("button", { name: "Hosts" }));
  return { backend, connect, user, nav };
}

it("has a menu for a server on a right click, and on Shift+F10", async () => {
  const { connect, user } = await start(["web"]);
  const row = (await screen.findAllByRole("button", { name: "Connect to web" }))[0] as HTMLElement;
  row.focus();
  fireEvent.contextMenu(row, { button: 2, clientX: 10, clientY: 10 });
  const menu = await screen.findByRole("menu", { name: "web" });
  expect((await axe.run(menu)).violations).toEqual([]);
  expect(within(menu).getByRole("menuitem", { name: "Connect" })).toHaveFocus();
  await user.keyboard("{ArrowDown}{ArrowDown}");
  expect(within(menu).getByRole("menuitem", { name: "Edit" })).toHaveFocus();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(row).toHaveFocus();

  fireEvent.contextMenu(row, { button: 0 });
  await user.click(await screen.findByRole("menuitem", { name: "Connect" }));
  expect(connect).toHaveBeenCalledTimes(1);
});

it("marks the best of several results first, and connects on the second Enter", async () => {
  const { connect, user } = await start(["prod-a", "prod-b"]);
  const box = await screen.findByRole("searchbox", { name: /search/i });
  await user.type(box, "prod{Enter}");
  expect(connect).not.toHaveBeenCalled();
  expect(await screen.findByText(/Press Enter again to connect/)).toBeInTheDocument();
  await user.keyboard("{Enter}");
  expect(connect).toHaveBeenCalledTimes(1);
});

it("offers the other addresses only when nobody answered", async () => {
  expect(worthAnotherAddress("connection timed out")).toBe(true);
  expect(worthAnotherAddress("authentication failed")).toBe(false);
  expect(worthAnotherAddress("the host key has changed")).toBe(false);
  const host = {
    id: "h",
    label: "nas",
    hostname: "nas.lan",
    tags: [],
    otherAddresses: ["100.64.0.7"],
  } as unknown as HostSummary;
  const attempt = {
    tabId: "t",
    id: "h",
    title: "nas",
    address: "nas.lan:22",
    host,
    via: [],
    startedAt: 0,
    state: "failed" as const,
  };
  const onOther = vi.fn();
  const view = (error: string) => (
    <ConnectTimeline
      attempt={{ ...attempt, error }}
      onRetry={() => {}}
      onOther={onOther}
      onDismiss={() => {}}
    />
  );
  const { rerender } = render(view("connection timed out"));
  fireEvent.click(screen.getByRole("button", { name: "Try 100.64.0.7" }));
  expect(onOther).toHaveBeenCalledWith(host, "100.64.0.7");
  rerender(view("authentication failed"));
  expect(screen.queryByRole("button", { name: "Try 100.64.0.7" })).toBeNull();
});

it("says what locking closed, and opens it again", async () => {
  const { connect, user } = await start(["web"]);
  await user.click((await screen.findAllByRole("button", { name: "Connect to web" }))[0] as never);
  await waitFor(() => expect(connect).toHaveBeenCalledTimes(1));
  const lock = await screen.findByRole("button", { name: "Lock vault" });
  await waitFor(() => expect(lock.title).toContain("close 1 session"));
  await user.click(lock);
  await user.type(await screen.findByLabelText(/master password/i), "supersecretpass{Enter}");
  expect(await screen.findByText("Locking closed 1 session.")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Open again" }));
  await waitFor(() => expect(connect).toHaveBeenCalledTimes(2));
  await act(async () => {});
});

it("opens a whole group at once, and asks first in production", async () => {
  const shop = { groupId: "g-1" };
  const { backend, connect, user, nav } = await start(["a", "b", "c"], shop);
  const show = async () => {
    await backend.saveGroup({ label: "Shop", jumpHosts: [] } as never);
    await user.click(within(nav).getByRole("button", { name: "Hosts" }));
    await user.click(await screen.findByRole("radio", { name: "List" }));
  };
  await show();
  // The page reads the groups again when it is unlocked again.
  await user.click(screen.getByRole("button", { name: "Lock vault" }));
  await user.type(await screen.findByLabelText(/master password/i), "supersecretpass{Enter}");
  await user.click(await screen.findByRole("button", { name: "Open all" }));
  await waitFor(() => expect(connect).toHaveBeenCalledTimes(3));
  expect(await screen.findByText("All 3 are open")).toBeInTheDocument();
});

it("asks before it opens several production servers", async () => {
  const { backend, connect, user } = await start(["a", "b"], {
    groupId: "g-1",
    environment: "prod" as never,
  });
  await backend.saveGroup({ label: "Shop", jumpHosts: [] } as never);
  await user.click(await screen.findByRole("radio", { name: "List" }));
  await user.click(screen.getByRole("button", { name: "Lock vault" }));
  await user.type(await screen.findByLabelText(/master password/i), "supersecretpass{Enter}");
  await user.click(await screen.findByRole("button", { name: "Open all" }));
  const dialog = await screen.findByRole("alertdialog", { name: /Open 2 servers, also in prod/ });
  expect(connect).not.toHaveBeenCalled();
  await user.click(within(dialog).getByRole("button", { name: "Open 2" }));
  await waitFor(() => expect(connect).toHaveBeenCalledTimes(2));
});
