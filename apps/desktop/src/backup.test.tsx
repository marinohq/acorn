import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { BackupPanel } from "./components/VaultView";
import { MockBackend } from "./test/mockBackend";

it("an export asks for the master password, and a mistake there keeps the rest", async () => {
  const user = userEvent.setup();
  const notify = vi.fn();
  const client = Object.assign(new MockBackend(), {
    exportBackup: vi.fn(async (master: string) => {
      if (master !== "right") throw new Error("Wrong master password.");
      return 3;
    }),
    importBackup: vi.fn(),
  });
  render(<BackupPanel client={client} notify={notify} onVaultChanged={vi.fn()} />);
  const field = (name: RegExp) => screen.getByLabelText(name) as HTMLInputElement;
  await user.type(field(/backup file/i), "/tmp/b.age");
  await user.type(field(/passphrase/), "for the file");
  await user.type(field(/same again/), "for a file");
  await user.type(field(/Master password/), "right{Enter}");
  expect(notify).toHaveBeenLastCalledWith("The backup passphrase is not the same twice.", "error");
  await user.clear(field(/same again/));
  await user.type(field(/same again/), "for the file");
  await user.clear(field(/Master password/));
  await user.click(screen.getByRole("button", { name: "Export backup" }));
  expect(client.exportBackup).not.toHaveBeenCalled();

  await user.type(field(/Master password/), "wrong{Enter}");
  await waitFor(() => expect(notify).toHaveBeenCalledWith("Wrong master password.", "error"));
  expect([field(/Master password/).value, field(/passphrase/).value]).toEqual(["", "for the file"]);

  await user.type(field(/Master password/), "right{Enter}");
  await waitFor(() => expect(field(/passphrase/).value).toBe(""));
  expect(client.exportBackup).toHaveBeenLastCalledWith("right", "for the file", "/tmp/b.age");

  // Restoring adds to the vault and gives nothing away.
  await user.click(screen.getByRole("radio", { name: "Restore" }));
  expect(screen.queryByLabelText(/Master password/)).toBeNull();
});
