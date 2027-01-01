import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { MockBackend } from "./test/mockBackend";

const done = {
  older: false,
  sent: 3,
  received: 1,
  conflicts: 0,
  ignoredFiles: 0,
  damagedFiles: [],
  passwordChanged: false,
  recoveryChanged: false,
  notWritten: null,
};
beforeEach(() => localStorage.clear());

describe("folder sync", () => {
  async function openSync(syncFolderNow: BackendClient["syncFolderNow"]) {
    const backend = new MockBackend();
    await backend.createVault("Lab", "my-passphrase-123");
    const user = userEvent.setup();
    render(<App client={Object.assign(backend, { syncFolderNow })} />);
    await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
    return user;
  }

  it("remembers the folder and says what happened", async () => {
    const sync = vi
      .fn()
      .mockResolvedValue({ ...done, conflicts: 1, ignoredFiles: 2, damagedFiles: ["a.item"] });
    const user = await openSync(sync);
    await user.type(await screen.findByLabelText("Sync folder path"), "/home/me/Sync");
    await user.click(screen.getByRole("button", { name: "Sync now" }));
    expect(await screen.findByText(/Sent 3, received 1/)).toHaveTextContent(
      /1 changed on both.*2 files.*Damaged: a\.item/,
    );
    expect(sync).toHaveBeenCalledWith("/home/me/Sync", false, false);
    expect(localStorage.getItem("acorn.ui.v1")).toContain("/home/me/Sync");
  });

  it("stops at a folder that went back in time until the user decides", async () => {
    const sync = vi
      .fn()
      .mockResolvedValueOnce({ ...done, older: true, sent: 0, received: 0 })
      .mockResolvedValue(done);
    const user = await openSync(sync);
    await user.type(await screen.findByLabelText("Sync folder path"), "/s");
    await user.click(screen.getByRole("button", { name: "Sync now" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was synced");
    await user.click(screen.getByRole("button", { name: "Sync anyway" }));
    expect(await screen.findByText(/Sent 3/)).toBeInTheDocument();
    expect(sync.mock.calls.map((c) => c[1])).toEqual([false, true]);
  });
});

it("syncs by itself once it is switched on", async () => {
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  const sync = vi.fn().mockResolvedValue(done);
  const user = userEvent.setup();
  render(<App client={Object.assign(backend, { syncFolderNow: sync })} />);
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  const auto = await screen.findByRole("checkbox", { name: /Sync by itself/ });
  expect(auto).toBeDisabled();
  await user.type(screen.getByLabelText("Sync folder path"), "/s");
  await user.click(screen.getByRole("button", { name: "Sync now" }));
  await waitFor(() => expect(auto).toBeEnabled());
  expect(sync).toHaveBeenCalledTimes(1);
  await user.click(auto);
  await waitFor(() => expect(sync).toHaveBeenCalledTimes(2));
  expect(sync).toHaveBeenLastCalledWith("/s", false, false);
});

describe("a computer without a vault", () => {
  it("opens a vault from a sync folder and remembers the folder", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend();
    const join = vi
      .fn()
      .mockRejectedValueOnce(new Error("wrong password"))
      .mockImplementation(async () => ({
        ...(await backend.createVault("Work", "pw")).status,
        notWritten: "disk full",
      }));
    const client: BackendClient = Object.assign(backend, {
      syncFolderVaults: async () => [
        { id: "v1", name: "Home" },
        { id: "v2", name: "Work" },
      ],
      syncJoin: join,
    });
    const { container } = render(<App client={client} />);
    await user.click(await screen.findByRole("button", { name: /another computer/ }));
    await user.type(screen.getByLabelText("Sync folder"), "/home/me/Sync");
    await user.click(screen.getByRole("button", { name: "Find vault" }));
    await user.click(await screen.findByRole("combobox", { name: "Vault" }));
    await user.click(screen.getByRole("option", { name: "Work" }));
    expect((await axe.run(container)).violations).toEqual([]);
    await user.type(screen.getByLabelText(/Master password of “Work”/), "nope");
    await user.click(screen.getByRole("button", { name: "Open vault" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("wrong password");
    await user.type(screen.getByLabelText(/Master password of “Work”/), "right");
    await user.click(screen.getByRole("button", { name: "Open vault" }));
    await screen.findByRole("heading", { name: "Hosts" });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Your vault is open, but the sync folder could not be written: disk full.",
    );
    expect(join).toHaveBeenLastCalledWith("/home/me/Sync", "v2", "right");
    expect(localStorage.getItem("acorn.ui.v1")).toContain("/home/me/Sync");
    expect(localStorage.getItem("acorn.ui.v1")).not.toContain("right");
  });

  it("offers the vault of an older terminal version", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend();
    backend.status.oldVault = "/home/me/.local/share/acorn/vault.db";
    const openOldVault = vi.fn(async () => ({
      exists: true,
      unlocked: false,
      vaultId: "v",
      vaultName: "Old",
      keychainEnabled: false,
    }));
    render(<App client={Object.assign(backend, { openOldVault })} />);
    await user.click(await screen.findByRole("button", { name: "Use that vault" }));
    await waitFor(() => expect(screen.getByText("Unlock Old")).toBeInTheDocument());
  });
});
