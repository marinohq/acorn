// R22: the form keeps what it doesn't change, above all the whole way to a server.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { HostSummary } from "./types";

beforeEach(() => localStorage.clear());

const host = (id: string, extra: Partial<HostSummary> = {}): HostSummary => ({
  id,
  revision: 1,
  label: id,
  hostname: `${id}.lan`,
  port: 22,
  username: "me",
  groupId: null,
  tags: [],
  environment: "none",
  credentialId: null,
  notes: null,
  ...extra,
});

const imported: Partial<HostSummary> = {
  otherAddresses: ["100.64.0.9"],
  uplink: "a-deleted-switch",
  uplinkPort: "Gi1/0/3",
  jumpHosts: ["one", "gone", "two"],
  port: 2222,
  groupId: "a-group-this-computer-does-not-know",
  tags: ["b", "a"],
  environment: "prod",
  credentialId: "deleted-credential",
  osc52Clipboard: true,
  confirmMultilinePaste: null,
  tmuxAutoAttach: "main",
  startupCommand: "cd /srv",
  proxy: "socks5://127.0.0.1:1080",
  env: { LANG: "C", EMPTY: "" },
  preferMosh: true,
  preferredTerminal: "a-terminal-not-here",
  icon: "icon-of-a-newer-version",
};

async function edit() {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  backend.hosts = [host("one"), host("two"), host("three"), host("db", imported)];
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Hosts" }));
  await user.click(await screen.findByRole("button", { name: "Edit db" }));
  const save = async () => {
    await user.click(screen.getByRole("button", { name: "Save host" }));
    await waitFor(() => expect(backend.hosts.find((h) => h.id === "db")?.revision).toBe(2));
    return backend.hosts.find((h) => h.id === "db") as HostSummary;
  };
  return { user, save };
}

it("changing only the note keeps every jump host and every other field", async () => {
  const { user, save } = await edit();
  await user.type(await screen.findByLabelText("Notes"), "new note");
  expect(await save()).toEqual({ ...host("db", imported), notes: "new note", revision: 2 });
});

it("an image of this computer doesn't delete the icon the other computers show", async () => {
  const image = "data:image/png;base64,iVBORw0KGgo=";
  localStorage.setItem(
    "acorn.ui.v1",
    JSON.stringify({
      icons: [{ id: "mine", name: "mine", url: image }],
      hostIcons: { db: "mine" },
    }),
  );
  const { save } = await edit();
  expect((await save()).icon).toBe("icon-of-a-newer-version");
});

it("jump hosts are added, moved and removed, with the keyboard too", async () => {
  const { user, save } = await edit();
  const way = await screen.findByRole("list", { name: "Jump hosts, in order" });
  const names = () =>
    within(way)
      .getAllByRole("listitem")
      .map((li) => li.dataset.hop);
  expect(names()).toEqual(["one", "gone", "two"]);
  expect(within(way).getByText("Deleted host")).toBeInTheDocument();

  await user.click(within(way).getByRole("button", { name: "Remove Deleted host" }));
  within(way).getByRole("button", { name: "Move two up" }).focus();
  await user.keyboard("{Enter}");
  expect(names()).toEqual(["two", "one"]);
  // It is first now and can only go down: the keyboard stays with it.
  expect(within(way).getByRole("button", { name: "Move two down" })).toHaveFocus();
  await user.keyboard("{Enter}{Enter}");
  expect(names()).toEqual(["two", "one"]);

  await user.click(screen.getByRole("combobox", { name: /Add a jump host/ }));
  // Neither itself nor the ones that are already on the way.
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["threethree.lan"]);
  await user.click(screen.getByRole("option", { name: /three/ }));
  expect((await save()).jumpHosts).toEqual(["two", "one", "three"]);
});
