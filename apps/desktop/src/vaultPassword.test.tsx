import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { expect, it, vi } from "vitest";
import { UnlockView } from "./components/UnlockView";
import { VaultPassword } from "./components/VaultPassword";
import { MockBackend } from "./test/mockBackend";

function setup(synced = false) {
  const client = Object.assign(new MockBackend(), {
    changeMasterPassword: vi.fn(async (current: string) => {
      if (current !== "old password") throw new Error("Wrong master password.");
    }),
    renewRecoveryKey: vi.fn(async (password: string) => {
      if (password !== "old password") throw new Error("Wrong master password.");
      return "NEW0-1111-2222";
    }),
  });
  const notify = vi.fn();
  const onChanged = vi.fn();
  render(<VaultPassword client={client} notify={notify} synced={synced} onChanged={onChanged} />);
  return { client, notify, onChanged, user: userEvent.setup() };
}
const field = (name: string) => screen.getByLabelText(name);

it("changes the master password, and says so when the current one is wrong", async () => {
  const { client, notify, onChanged, user } = setup();
  await user.click(screen.getByRole("button", { name: "Change master password" }));
  expect(field("Current password or recovery key")).toHaveFocus();
  expect((await axe.run(document.body)).violations).toHaveLength(0);

  await user.type(field("Current password or recovery key"), "wrong");
  await user.type(field("New master password"), "a much better one");
  await user.type(field("Confirm new master password"), "a much better 0ne");
  expect(screen.getByText("This isn't the same password.")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Change password" }));
  expect(client.changeMasterPassword).not.toHaveBeenCalled();

  await user.clear(field("Confirm new master password"));
  await user.type(field("Confirm new master password"), "a much better one");
  await user.click(screen.getByRole("button", { name: "Change password" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Wrong master password.");

  await user.type(field("Current password or recovery key"), "old password");
  await user.click(screen.getByRole("button", { name: "Change password" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(client.changeMasterPassword).toHaveBeenLastCalledWith("old password", "a much better one");
  expect(notify).toHaveBeenCalledWith("Master password changed", "success");
  expect(onChanged).toHaveBeenCalledOnce();
});

it("says what happens on other computers only when the vault is synced", async () => {
  const { user } = setup(true);
  await user.click(screen.getByRole("button", { name: "Change master password" }));
  expect(screen.getByText(/take this over at their next sync/)).toBeInTheDocument();
});

it("shows a new recovery key once, and stays until it is saved", async () => {
  const { user } = setup();
  await user.click(screen.getByRole("button", { name: "Make a new recovery key" }));
  await user.type(field("Master password"), "old password{Enter}");
  expect(await screen.findByTestId("recovery-key")).toHaveTextContent("NEW0-1111-2222");
  await user.keyboard("{Escape}");
  expect(screen.getByRole("dialog")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Done" })).toBeDisabled();
  await user.click(field("I have saved this recovery key in a safe place"));
  await user.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.queryByTestId("recovery-key")).toBeNull();
});

it("leads from a forgotten password to a new one", async () => {
  const client = Object.assign(new MockBackend(), {
    changeMasterPassword: vi.fn().mockRejectedValueOnce(new Error("vault is locked")),
  });
  const onUnlocked = vi.fn();
  const user = userEvent.setup();
  render(<UnlockView client={client} vaultName="Work" onUnlocked={onUnlocked} />);
  await user.click(screen.getByRole("button", { name: "Forgot your password?" }));
  await user.type(field("Recovery key"), " ABCD-1234 {Enter}");
  await screen.findByRole("heading", { name: "Choose a new master password" });
  expect(onUnlocked).not.toHaveBeenCalled();
  await user.type(field("New master password"), "a much better one");
  await user.type(field("Confirm new master password"), "a much better one{Enter}");
  expect(await screen.findByRole("alert")).toHaveTextContent("Vault is locked");
  await user.click(screen.getByRole("button", { name: "Set new password" }));
  await waitFor(() => expect(onUnlocked).toHaveBeenCalledOnce());
  expect(client.changeMasterPassword).toHaveBeenLastCalledWith("ABCD-1234", "a much better one");
});
