// Groups: made, changed and deleted here, and used by the hosts in them.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

async function start() {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  const web = await backend.saveHost({
    label: "web-1",
    hostname: "10.0.0.1",
    port: 22,
    username: null,
    groupId: null,
    tags: [],
    environment: "none",
    credentialId: null,
    notes: null,
  });
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Hosts" }));
  return { backend, user, web };
}

it("makes a group in the form of a host, and shows what the group gives", async () => {
  const { backend, user, web } = await start();
  await user.click(await screen.findByRole("button", { name: "Edit web-1" }));
  let form = await screen.findByRole("dialog", { name: "Edit host" });
  await user.click(within(form).getByRole("combobox", { name: /Group/ }));
  await user.click(await screen.findByRole("option", { name: "New group…" }));
  await user.type(within(form).getByLabelText("Name of the new group"), "Production{Enter}");
  await waitFor(() => expect(backend.groups).toHaveLength(1));
  await waitFor(() =>
    expect(within(form).getByRole("combobox", { name: /Group/ })).toHaveTextContent("Production"),
  );
  await user.click(within(form).getByRole("button", { name: "Save host" }));

  await user.click(await screen.findByRole("button", { name: "Edit group Production" }));
  const panel = await screen.findByRole("dialog", { name: "Edit group" });
  await user.type(within(panel).getByLabelText("Username"), "deploy");
  await user.click(within(panel).getByRole("button", { name: "Save group" }));
  await waitFor(() => expect(backend.groups[0]?.username).toBe("deploy"));
  expect((await screen.findAllByText("deploy@10.0.0.1")).length).toBeGreaterThan(0);

  // Shown in the form, but never saved into the host: it would stay when the group changes.
  await user.click(await screen.findByRole("button", { name: "Edit web-1" }));
  form = await screen.findByRole("dialog", { name: "Edit host" });
  const name = within(form).getByLabelText<HTMLInputElement>("Username");
  expect([name.value, name.placeholder]).toEqual(["", "deploy, from Production"]);
  await user.click(within(form).getByRole("button", { name: "Save host" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.hosts.find((h) => h.id === web.id)).toMatchObject({
    username: null,
    groupId: backend.groups[0]?.id,
  });
});

it("shows a group without hosts, and deletes it", async () => {
  const { backend, user } = await start();
  await backend.saveGroup({ label: "Empty", username: null, credentialId: null, jumpHosts: [] });
  await user.click(screen.getByRole("button", { name: "Edit web-1" }));
  await user.click(await screen.findByRole("button", { name: "Save host" }));
  await user.click(await screen.findByRole("button", { name: "Edit group Empty" }));
  await user.click(await screen.findByRole("button", { name: "Delete group" }));
  const sure = await screen.findByRole("alertdialog");
  expect(sure).toHaveTextContent("No host is in it.");
  await user.click(within(sure).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(backend.groups).toHaveLength(0));
  expect(backend.hosts).toHaveLength(1);
});
