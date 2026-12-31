import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

it("offers key files and lists the lines an import skipped", async () => {
  const user = userEvent.setup();
  const backend = new MockBackend();
  backend.importOpenSshDefaults = async () => ({
    hostsImported: 1,
    knownHostsImported: 0,
    keyFiles: [{ path: "/home/ada/.ssh/id_db", hostCount: 2 }],
    warnings: ["/home/ada/.ssh/config:3: Ciphers is not supported"],
  });
  backend.importKeyFiles = async () => ({
    keysImported: 1,
    skipped: ["/home/ada/.ssh/id_old: has a passphrase; add it in Keychain"],
  });
  render(<App client={backend} />);
  await user.type(await screen.findByLabelText(/^Master password/), "supersecretpass");
  await user.type(screen.getByLabelText(/^Confirm/), "supersecretpass");
  await user.click(screen.getByRole("button", { name: /Create/ }));
  await user.click(await screen.findByRole("checkbox"));
  await user.click(screen.getByRole("button", { name: /Continue/ }));
  await user.click(await screen.findByRole("button", { name: /Import/ }));
  await user.click(await screen.findByText("1 entry was skipped"));
  expect(screen.getByText(/config:3: Ciphers is not supported/)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Add key to vault" }));
  expect(await screen.findByText("Added 1 key to your vault.")).toBeInTheDocument();
  expect(screen.getByText(/id_old: has a passphrase/)).toBeInTheDocument();
});
