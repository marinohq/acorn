import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { portEnd } from "./components/NetworkMap";
import { devicesFor, networkOf } from "./lib/network";
import { MockBackend } from "./test/mockBackend";
import type { HostSummary } from "./types";

const host = (id: string, uplink: string | null = null, uplinkPort: string | null = null) =>
  ({
    id,
    revision: 1,
    label: id,
    hostname: `${id}.lan`,
    port: 22,
    username: null,
    groupId: null,
    tags: [],
    environment: "none",
    credentialId: null,
    notes: null,
    uplink,
    uplinkPort,
  }) as HostSummary;

const NET = [
  host("web", "switch", "Gi1/0/10"),
  host("db", "switch", "Gi1/0/2"),
  host("switch", "router"),
  host("router"),
  host("laptop"),
  host("lost", "deleted-device"),
];
const drawn = (net: ReturnType<typeof networkOf>) =>
  net.rows.map((r) => `${"  ".repeat(r.depth)}${r.host.id}`);

it("draws what is plugged into what, in the order of the ports", () => {
  const net = networkOf(NET, NET);
  expect(drawn(net)).toEqual(["router", "  switch", "    db", "    web"]);
  expect(net.rows.map((r) => r.behind)).toEqual([3, 2, 0, 0]);
  expect(net.rows.at(-1)?.lines).toEqual([false, false]);
  expect(net.loose.map((h) => h.id)).toEqual(["laptop", "lost"]);
});

it("keeps the devices above a result, and counts what is folded away", () => {
  const db = NET.filter((h) => h.id === "db");
  expect(drawn(networkOf(db, NET))).toEqual(["router", "  switch", "    db"]);
  const folded = networkOf(NET, NET, (id) => id === "switch");
  expect(drawn(folded)).toEqual(["router", "  switch"]);
  expect(folded.rows[1]).toMatchObject({ behind: 2, open: false });
});

it("draws every device once, also when two computers made a circle", () => {
  const circle = [host("a", "c"), host("b", "a"), host("c", "b"), host("d", "b"), host("e", "e")];
  const net = networkOf(circle, circle);
  const ids = [...net.rows.map((r) => r.host.id), ...net.loose.map((h) => h.id)];
  expect(ids.sort()).toEqual(["a", "b", "c", "d", "e"]);
});

it("never offers a device what hangs on it, and network gear first", () => {
  expect(devicesFor("switch", NET).map((h) => h.id)).toEqual(["router", "laptop", "lost"]);
  expect(devicesFor("laptop", NET).map((h) => h.id)[0]).toBe("router");
});

it("is quick with a thousand devices", () => {
  const many = Array.from({ length: 1000 }, (_, i) =>
    host(`h${i}`, i ? `h${Math.floor((i - 1) / 24)}` : null, `${i}`),
  );
  const start = performance.now();
  expect(networkOf(many, many).rows).toHaveLength(1000);
  expect(performance.now() - start).toBeLessThan(500);
});

async function toHosts(user: ReturnType<typeof userEvent.setup>) {
  const nav = await screen.findByRole("navigation", { name: "Main" });
  await user.click(within(nav).getByRole("button", { name: "Hosts" }));
}

async function open(hosts: HostSummary[]) {
  localStorage.clear();
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  backend.hosts = [...hosts];
  const user = userEvent.setup();
  const view = render(<App client={backend} />);
  await toHosts(user);
  await user.click(await screen.findByRole("radio", { name: "Network" }));
  return { backend, user, region: await screen.findByRole("region", { name: "Network" }), view };
}

it("places a device, folds, and works with the arrow keys", async () => {
  const { backend, user, region } = await open(NET);
  expect((await axe.run(region)).violations).toEqual([]);
  expect(within(region).getByText(/plugged into switch, port Gi1\/0\/2/)).toBeInTheDocument();

  within(region).getByRole("button", { name: "Connect to router" }).focus();
  await user.keyboard("{ArrowDown}{ArrowDown}");
  expect(within(region).getByRole("button", { name: "Connect to db" })).toHaveFocus();
  await user.keyboard("{ArrowLeft}{ArrowLeft}");
  expect(within(region).queryByRole("button", { name: "Connect to db" })).toBeNull();
  expect(within(region).getByRole("button", { name: "Connect to switch" })).toHaveFocus();
  await user.keyboard("{ArrowRight}");

  await user.click(within(region).getByRole("button", { name: "Say where laptop is plugged in" }));
  const dialog = screen.getByRole("dialog", { name: /laptop/ });
  await user.click(within(dialog).getByRole("combobox", { name: "Plugged into" }));
  await user.click(screen.getByRole("option", { name: /switch/ }));
  await user.type(within(dialog).getByLabelText("Port there"), "Gi1/0/7");
  await user.click(within(dialog).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.hosts.find((h) => h.id === "laptop")).toMatchObject({
    uplink: "switch",
    uplinkPort: "Gi1/0/7",
  });
  expect(within(region).getByText(/plugged into switch, port Gi1\/0\/7/)).toBeInTheDocument();
});

it("asks a connected server, and saves only what the user says yes to", async () => {
  const { backend, user, region } = await open(NET);
  const neighbours = vi.fn(async () => [
    {
      name: "switch",
      addresses: ["192.0.2.1"],
      port: "Gi1/0/7",
      interface: "eno1",
      forwards: true,
      hostId: "switch",
    },
    {
      name: "printer",
      addresses: ["192.0.2.9"],
      port: null,
      interface: "eno2",
      forwards: false,
      hostId: null,
    },
  ]);
  Object.assign(backend, { neighbours });
  expect(within(region).queryByRole("button", { name: /Ask a connected/ })).toBeNull();
  await user.click(within(region).getByRole("button", { name: "Connect to laptop" }));
  await toHosts(user);
  await user.click(await screen.findByRole("button", { name: "Ask a connected server" }));
  await user.click(screen.getByRole("button", { name: "Ask" }));
  await user.click(await screen.findByRole("button", { name: "Turn around: switch into laptop" }));
  expect(screen.getByRole("button", { name: "Plug switch into laptop" })).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Turn around: laptop into switch" }));
  expect(backend.hosts.find((h) => h.id === "laptop")?.uplink).toBeNull();
  await user.click(screen.getByRole("button", { name: "Plug laptop into switch" }));
  expect(
    await screen.findByRole("button", { name: "laptop is plugged into switch" }),
  ).toBeDisabled();
  expect(backend.hosts.find((h) => h.id === "laptop")?.uplink).toBe("switch");
  expect(screen.getByRole("button", { name: "Add printer" })).toBeInTheDocument();
});

it("a long port name keeps its end", () => {
  expect(portEnd("Gi1/0/10")).toBe("Gi1/0/10");
  expect(portEnd("GigabitEthernet1/0/12")).toBe("…et1/0/12");
});
