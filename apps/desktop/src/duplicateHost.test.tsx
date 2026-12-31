// Duplicating a server: a new one that starts with everything the first one has.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { copyName } from "./components/HostEditorPanel";
import { loadUiPrefs, saveUiPrefs } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

async function start() {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  const web = await backend.saveHost({
    label: "web-1",
    hostname: "10.0.0.1",
    port: 2222,
    username: "deploy",
    groupId: null,
    tags: ["nginx"],
    environment: "prod",
    credentialId: null,
    notes: "rack 4",
    startupCommand: "cd /srv",
    env: { LANG: "C" },
    confirmMultilinePaste: false,
    icon: "router",
  });
  saveUiPrefs({ ...loadUiPrefs(), hostColors: { [web.id]: "blue" } });
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Hosts" }));
  return { backend, user, web };
}

it("opens a new host with everything from the first, and saves nothing by itself", async () => {
  const { backend, user, web } = await start();
  await user.click(await screen.findByRole("button", { name: "Show details of web-1" }));
  await user.click(await screen.findByRole("button", { name: "Duplicate" }));
  const form = await screen.findByRole("dialog", { name: "Add host" });
  const address = within(form).getByLabelText<HTMLInputElement>("Hostname");
  // The address is what differs, so typing replaces it.
  expect(address).toHaveFocus();
  expect([address.selectionStart, address.selectionEnd]).toEqual([0, "10.0.0.1".length]);
  expect(within(form).getByLabelText("Label")).toHaveValue("web-1 copy");
  expect(within(form).queryByRole("button", { name: /Delete/ })).toBeNull();
  expect(backend.hosts).toHaveLength(1);

  await user.keyboard("10.0.0.2");
  await user.click(within(form).getByRole("button", { name: "Save host" }));
  await waitFor(() => expect(backend.hosts).toHaveLength(2));
  const copy = backend.hosts.find((h) => h.id !== web.id);
  expect(copy).toMatchObject({
    label: "web-1 copy",
    hostname: "10.0.0.2",
    port: 2222,
    username: "deploy",
    tags: ["nginx"],
    environment: "prod",
    notes: "rack 4",
    startupCommand: "cd /srv",
    env: { LANG: "C" },
    confirmMultilinePaste: false,
    icon: "router",
  });
  expect(backend.hosts.find((h) => h.id === web.id)).toEqual(web);
  // The colour is kept beside the vault, by id.
  await waitFor(() => expect(loadUiPrefs().hostColors[copy?.id ?? ""]).toBe("blue"));
});

it("can start from the form of the first host", async () => {
  const { user } = await start();
  await user.click(await screen.findByRole("button", { name: "Edit web-1" }));
  const first = await screen.findByRole("dialog", { name: "Edit host" });
  await user.click(within(first).getByRole("button", { name: "Duplicate" }));
  const form = await screen.findByRole("dialog", { name: "Add host" });
  expect(within(form).getByLabelText("Label")).toHaveValue("web-1 copy");
});

it("finds a name that is free", () => {
  expect(copyName("web", [])).toBe("web copy");
  expect(copyName("web", ["web copy", "web copy 2"])).toBe("web copy 3");
  expect(copyName("web copy", ["web copy"])).toBe("web copy 2");
});
