// The empty Hosts page, and what the details of a host offer.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { parseAddress } from "./lib/findHost";
import { MockBackend } from "./test/mockBackend";
import type { ActiveTunnel, TunnelSummary } from "./types";

beforeEach(() => localStorage.clear());

async function start(withHost: boolean) {
  let active: ActiveTunnel[] = [];
  const tunnel = (id: string, hostId: string): TunnelSummary => ({
    id,
    revision: 1,
    label: id,
    hostId,
    summary: "-L 127.0.0.1:5432 -> 127.0.0.1:5432",
    autoStart: false,
  });
  const backend = Object.assign(new MockBackend(), {
    listTunnels: async () => [tunnel("database", "h-imp-1"), tunnel("elsewhere", "other")],
    activeTunnels: async () => active,
    startTunnel: vi.fn(async (tunnelId: string) => {
      active = [{ tunnelId, boundAddr: "127.0.0.1:5432" } as ActiveTunnel];
      return active[0] as ActiveTunnel;
    }),
    quickConnect: vi.fn(async () => ({ status: "error" as const, message: "no route to host" })),
  });
  await backend.createVault("Work", "supersecretpass");
  if (withHost) await backend.importOpenSshDefaults();
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("navigation", { name: "Main" });
  return { backend, user };
}

it("connects from the empty page, or saves the address as a host", async () => {
  const { backend, user } = await start(false);
  const address = screen.getByLabelText("Address of your server");
  expect(address).toHaveFocus();
  expect(screen.getByRole("button", { name: "Connect" })).toBeDisabled();
  await user.type(address, "me@db.lan:2222");
  await user.click(screen.getByRole("button", { name: "Save as host" }));
  expect(await screen.findByLabelText("Hostname")).toHaveValue("db.lan");
  expect(screen.getByLabelText("Port")).toHaveValue(2222);
  expect(screen.getByLabelText("Username")).toHaveValue("me");
  await user.click(screen.getByRole("button", { name: "Cancel" }));

  await user.click(screen.getByRole("button", { name: /^New host/ }));
  expect(await screen.findByLabelText("Hostname")).toHaveValue("");
  await user.click(screen.getByRole("button", { name: "Cancel" }));

  await user.type(address, "{Enter}");
  await waitFor(() => expect(backend.quickConnect).toHaveBeenCalled());
});

it("starts a host's tunnel from its details, and comes back there", async () => {
  const { backend, user } = await start(true);
  await user.click(screen.getByRole("button", { name: "Hosts" }));
  const pane = () => screen.findByRole("region", { name: "Details of prod-web" });
  expect(within(await pane()).getByRole("list", { name: /not connected/ })).toBeInTheDocument();
  expect(within(await pane()).queryByText("elsewhere")).toBeNull();
  await user.click(
    await within(await pane()).findByRole("button", { name: "Connect and start database" }),
  );
  await waitFor(() => expect(backend.startTunnel).toHaveBeenCalled());
  expect(within(await pane()).getByRole("list", { name: /, connected/ })).toBeInTheDocument();
  expect(
    await within(await pane()).findByRole("button", { name: "Stop database" }),
  ).toBeInTheDocument();
  // The open session is one click away.
  await user.click(within(await pane()).getByRole("button", { name: /Session 1/ }));
  expect(screen.queryByRole("region", { name: "Details of prod-web" })).toBeNull();
});

it("reads addresses the way ssh does", () => {
  expect(parseAddress("me@db.lan:2222")).toEqual({
    username: "me",
    hostname: "db.lan",
    port: 2222,
  });
  expect(parseAddress(" nas ")).toEqual({ username: null, hostname: "nas", port: 22 });
  expect(parseAddress("ssh://me@[fe80::1]:22")).toMatchObject({ hostname: "fe80::1", port: 22 });
  // The user name of a Windows domain has an @ of its own.
  expect(parseAddress("ann@corp.lan@files")).toMatchObject({
    username: "ann@corp.lan",
    hostname: "files",
  });
  expect(parseAddress("fe80::1")).toMatchObject({ hostname: "fe80::1", port: 22 });
  for (const bad of ["", "a b", "me@", "host:99999", "-oProxyCommand=x y"])
    expect(parseAddress(bad), bad).toBeNull();
});
