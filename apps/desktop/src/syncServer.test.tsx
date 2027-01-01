import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { loadUiPrefs } from "./lib/settings";
import { isAddressOf } from "./lib/syncServer";
import { MockBackend } from "./test/mockBackend";
import type { HostInput } from "./types";

const done = {
  older: false,
  sent: 3,
  received: 0,
  conflicts: 0,
  ignoredFiles: 0,
  damagedFiles: [],
  passwordChanged: false,
  recoveryChanged: false,
  notWritten: null,
};
beforeEach(() => localStorage.clear());

const nasInput: HostInput = {
  label: "nas",
  hostname: "nas.local",
  port: 22,
  username: "me",
  groupId: null,
  environment: "dev",
  tags: [],
  credentialId: null,
  notes: null,
};

async function withNas() {
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  const nas = await backend.saveHost(nasInput);
  return { backend, nas };
}

it("syncs through one of the user's servers, by hand and then by itself", async () => {
  const { backend, nas } = await withNas();
  const sync = vi.fn().mockResolvedValue(done);
  const folder = vi.fn();
  const client = Object.assign(backend, { syncServerNow: sync, syncFolderNow: folder });
  const user = userEvent.setup();
  const { container } = render(<App client={client} />);
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  const now = await screen.findByRole("button", { name: "Sync now" });
  expect(now).toBeDisabled();
  await user.click(screen.getByRole("combobox", { name: "Server" }));
  await user.click(screen.getByRole("option", { name: /nas/ }));
  expect((await axe.run(container)).violations).toEqual([]);
  await user.click(now);
  expect(await screen.findByText(/Sent 3/)).toBeInTheDocument();
  expect(sync).toHaveBeenCalledWith(nas.id, "", false, false);

  const auto = screen.getByRole("checkbox", { name: /Sync by itself/ });
  await waitFor(() => expect(auto).toBeEnabled());
  await user.click(auto);
  await waitFor(() => expect(sync).toHaveBeenCalledTimes(2));
  expect(folder).not.toHaveBeenCalled();
  expect(loadUiPrefs().syncServer).toEqual({ hostId: nas.id, folder: "" });
});

it("opens a vault from a server only after its key was accepted", async () => {
  const user = userEvent.setup();
  const backend = new MockBackend();
  const look = vi.fn(async ({ trusted }: { trusted: string | null }) =>
    trusted === "SHA256:abc"
      ? { kind: "vaults" as const, vaults: [{ id: "v1", name: "Home" }] }
      : {
          kind: "unknownKey" as const,
          host: "nas.local",
          algorithm: "ssh-ed25519",
          fingerprint: "SHA256:abc",
        },
  );
  let nasId = "";
  const join = vi.fn(async () => {
    const { status } = await backend.createVault("Home", "my-passphrase-123");
    nasId = (await backend.saveHost(nasInput)).id;
    return status;
  });
  const client = Object.assign(backend, {
    syncServerVaults: look,
    syncServerJoin: join,
    syncServerNow: vi.fn().mockResolvedValue(done),
  }) as unknown as BackendClient;
  const { container } = render(<App client={client} />);
  await user.click(await screen.findByRole("button", { name: /another computer/ }));
  await user.type(screen.getByLabelText("Server"), "me@nas.local");
  await user.type(screen.getByLabelText("Password on the server"), "server-pw");
  await user.click(screen.getByRole("button", { name: "Find vault" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("SHA256:abc");
  expect(screen.queryByLabelText(/Master password/)).toBeNull();
  expect((await axe.run(container)).violations).toEqual([]);

  await user.click(screen.getByRole("button", { name: "The key is right, go on" }));
  await user.type(await screen.findByLabelText(/Master password of “Home”/), "right");
  await user.click(screen.getByRole("button", { name: "Open vault" }));
  await screen.findByRole("heading", { name: "Hosts" });
  const at = { address: "me@nas.local", password: "server-pw", folder: "", trusted: "SHA256:abc" };
  expect(join).toHaveBeenCalledWith(at, "v1", "right");
  await waitFor(() => expect(loadUiPrefs().syncServer).toEqual({ hostId: nasId, folder: "" }));
  expect(localStorage.getItem("acorn.ui.v1")).not.toMatch(/server-pw|right/);
});

it("asks again when the address changes after a yes", async () => {
  const user = userEvent.setup();
  const look = vi.fn(async () => ({
    kind: "unknownKey" as const,
    host: "a",
    algorithm: "ssh-ed25519",
    fingerprint: "SHA256:abc",
  }));
  const client = Object.assign(new MockBackend(), {
    syncServerVaults: look,
    syncServerJoin: vi.fn(),
  });
  render(<App client={client as unknown as BackendClient} />);
  await user.click(await screen.findByRole("button", { name: /another computer/ }));
  await user.type(screen.getByLabelText("Server"), "a");
  await user.click(screen.getByRole("button", { name: "Find vault" }));
  await screen.findByRole("button", { name: "The key is right, go on" });
  await user.type(screen.getByLabelText("Server"), "b");
  await user.click(screen.getByRole("button", { name: "Find vault" }));
  expect(look).toHaveBeenLastCalledWith(expect.objectContaining({ address: "ab", trusted: null }));
});

it("recognises a saved server by what was typed", () => {
  const host = { hostname: "nas.local", port: 22, username: "me" };
  expect(isAddressOf(host, "me@NAS.local")).toBe(true);
  expect(isAddressOf(host, "nas.local:22")).toBe(true);
  expect(isAddressOf(host, "you@nas.local")).toBe(false);
  expect(isAddressOf(host, "nas.local:2222")).toBe(false);
  expect(isAddressOf({ hostname: "fe80::1", port: 22, username: null }, "x@[fe80::1]")).toBe(true);
});

it("asks before another computer's deletions empty this vault", async () => {
  const { backend } = await withNas();
  const sync = vi
    .fn()
    .mockResolvedValueOnce({ ...done, sent: 0, older: true })
    .mockResolvedValueOnce({ ...done, sent: 0, wouldDelete: 21 })
    .mockResolvedValue(done);
  const user = userEvent.setup();
  render(<App client={Object.assign(backend, { syncServerNow: sync })} />);
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  await user.click(await screen.findByRole("combobox", { name: "Server" }));
  await user.click(screen.getByRole("option", { name: /nas/ }));
  await user.click(screen.getByRole("button", { name: "Sync now" }));
  await user.click(await screen.findByRole("button", { name: "Sync anyway" }));
  expect(await screen.findByText(/deleted 21 items/)).toBeInTheDocument();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /deleted 21 items.*Nothing was synced/,
  );
  await user.click(screen.getByRole("button", { name: "Delete them here too" }));
  expect(await screen.findByText(/Sent 3/)).toBeInTheDocument();
  // The yes to the older folder was none to the deletions.
  expect(sync.mock.calls.map((c) => c.slice(2))).toEqual([
    [false, false],
    [true, false],
    [true, true],
  ]);
});

it("doesn't start syncing by itself with a server that refused", async () => {
  const { backend } = await withNas();
  const syncServerNow = vi.fn().mockResolvedValue({ ...done, sent: 0, refused: "wrong password" });
  const user = userEvent.setup();
  render(<App client={Object.assign(backend, { syncServerNow })} />);
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  await user.click(await screen.findByRole("combobox", { name: "Server" }));
  await user.click(screen.getByRole("option", { name: /nas/ }));
  await user.click(screen.getByRole("button", { name: "Sync now" }));
  expect(await screen.findByText(/Couldn't sync: wrong password/)).toBeInTheDocument();
  expect(screen.queryByText("Sync finished")).toBeNull();
  expect(loadUiPrefs().syncServer ?? null).toBeNull();
});

it("sends a new master password to the server at once", async () => {
  const { backend } = await withNas();
  const sync = vi.fn().mockResolvedValue(done);
  const user = userEvent.setup();
  render(
    <App
      client={Object.assign(backend, {
        syncServerNow: sync,
        changeMasterPassword: vi.fn().mockResolvedValue(undefined),
      })}
    />,
  );
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  await user.click(await screen.findByRole("combobox", { name: "Server" }));
  await user.click(screen.getByRole("option", { name: /nas/ }));
  await user.click(screen.getByRole("button", { name: "Sync now" }));
  expect(await screen.findByText(/Sent 3/)).toBeInTheDocument();
  const before = sync.mock.calls.length;
  await user.click(screen.getByRole("button", { name: "Change master password" }));
  await user.type(screen.getByLabelText("Current password or recovery key"), "my-passphrase-123");
  await user.type(screen.getByLabelText("New master password"), "a much better one");
  await user.type(screen.getByLabelText("Confirm new master password"), "a much better one");
  await user.click(screen.getByRole("button", { name: "Change password" }));
  await waitFor(() => expect(sync.mock.calls.length).toBeGreaterThan(before));
});
